# Milestone Escrow: State Machine Specification

This document is the reference for every state transition in
`contracts/milestone-escrow/src/lib.rs`: which milestone and escrow-level states
exist, which entry point moves between them, who must sign, what tokens move and
which event is published.

PRs that add, remove or change a transition must update this file (see
`CONTRIBUTING.md`).

## Actors

| Actor | Set by | Notes |
|---|---|---|
| Admin | `__constructor`, `transfer_admin`, `execute_admin_transfer` | Platform operator. Controls overrides, pauses, fees, yield, whitelist and upgrades. |
| Client | `__constructor` | Funds the job and approves milestones. |
| Freelancer | `__constructor` | Delivers milestones and receives payouts. |
| Arbiter | `__constructor` | Resolves disputed milestones. |
| Multisig signer | `multisig_approval_init` | Approves proposal IDs (used by `execute_admin_transfer`). |
| Anyone | n/a | May call read-only and calculation endpoints, and `execute_admin_transfer` once it is approved. |

## Milestone states

`MilestoneStatus` has seven values:

| Status | Meaning |
|---|---|
| `Pending` | Created by `__constructor`; not yet delivered. |
| `Delivered` | Freelancer marked it delivered; the auto-release window is running. |
| `PartiallyReleased` | Client released part of the amount with `approve_partial`. |
| `Disputed` | Frozen for arbitration. |
| `Released` | Fully paid to the freelancer. Terminal. |
| `Refunded` | Remaining amount returned to the client. Terminal. |
| `Split` | Remaining amount divided between client and freelancer by an arbitration or streaming split. |

### Normal workflow

```mermaid
stateDiagram-v2
    [*] --> Pending: __constructor
    Pending --> Delivered: mark_delivered, mark_delivered_with_hash
    Delivered --> Released: approve_milestone, claim_auto_release, approve_partial (full)
    Delivered --> PartiallyReleased: approve_partial
    PartiallyReleased --> PartiallyReleased: approve_partial
    PartiallyReleased --> Released: approve_partial (rest)
    Delivered --> Disputed: raise_dispute
    PartiallyReleased --> Disputed: raise_dispute
    Disputed --> Released: resolve_dispute (release), split with no client share
    Disputed --> Refunded: resolve_dispute (refund), split with no freelancer share
    Disputed --> Delivered: escalate_dispute (restore previous status)
    Disputed --> PartiallyReleased: escalate_dispute (restore previous status)
    Disputed --> Split: apply_dispute_arbitration_split, admin_override_streaming_release
    Released --> [*]
    Refunded --> [*]
```

### Admin override transitions

```mermaid
stateDiagram-v2
    state "Any status except Released or Refunded" as Open
    Open --> Released: admin_override_release, multisig_admin_override_release, admin_override_tax_release, admin_override_cancel_release
    Open --> Refunded: admin_override_refund, multisig_admin_override_refund, admin_override_tax_refund, admin_override_cancel_refund
    Open --> Released: admin_override_tax_split_refund (freelancer share > 0)
    Open --> Refunded: admin_override_tax_split_refund (freelancer share = 0)
```

## Escrow-level states

These are independent flags stored in instance storage, not mutually exclusive
states.

```mermaid
stateDiagram-v2
    state "Unfunded" as Unfunded
    state "Funded" as Funded
    [*] --> Unfunded: __constructor
    Unfunded --> Funded: fund

    state "Accepted" as Accepted
    Funded --> Accepted: accept_job and accept_arbiter
    Funded --> Refunded: withdraw_unaccepted (window passed)

    state "Party paused (Ep)" as EP
    Funded --> EP: emergency_pause
    EP --> Funded: emergency_unpause_parties, emergency_unpause

    state "Admin paused (Paused)" as AP
    Funded --> AP: admin_pause_escrow, emergency_pause_admin_override (deprecated)
    AP --> Funded: admin_resume_escrow, emergency_unpause

    state "Cancel locked (CancelLock)" as CL
    Funded --> CL: cancel_escrow (second party)
    CL --> Funded: admin_override_cancel_release, admin_override_cancel_refund

    state "Multisig locked (MultisigLocked)" as ML
    Funded --> ML: multisig_lock
    ML --> Funded: multisig_admin_override_release, multisig_admin_override_refund
```

| Flag | Key | Set by | Cleared by | Checked by |
|---|---|---|---|---|
| Funded | `JobMeta.funded`, `DataKey::FundedAt`, `DataKey::FundedCount` | `fund`, or the last `fund_milestone` (when `FundedCount` reaches `milestone_count`) | never | most settlement entry points (`NotFunded`) |
| Acceptance | `DataKey::Acceptance` (bit 1 freelancer, bit 2 arbiter) | `accept_job`, `accept_arbiter` | never | `mark_delivered`, `raise_dispute`, `resolve_dispute`, `apply_dispute_arbitration_split` (`NotAccepted`), `withdraw_unaccepted` |
| Party pause | `DataKey::Ep` (with `DataKey::EpParty`) | `emergency_pause` | `emergency_unpause_parties`, `emergency_unpause` | `is_paused` |
| Admin pause | `DataKey::Paused` | `admin_pause_escrow`, `emergency_pause_admin_override` (deprecated alias) | `admin_resume_escrow`, `emergency_unpause` | `is_paused` |
| Cancel approval | `DataKey::CancelApproval` (`CancelApprovalRecord`: `mask` + `approved_at`) | `cancel_escrow` (first party) | `revoke_cancel_approval`, `cancel_escrow` (second party), expiry after `CANCEL_APPROVAL_TTL_SECONDS` | `cancel_escrow`, `revoke_cancel_approval` |
| Cancel lock | `DataKey::CancelLock` | `cancel_escrow` (second party) | `admin_override_cancel_release`, `admin_override_cancel_refund` | `ensure_not_paused` |
| Pause clock | `DataKey::PausedAt`, `DataKey::PausedSeconds` | the first active pause (`admin_pause_escrow`, `emergency_pause`, `emergency_pause_admin_override`, `cancel_escrow` lock) | the last pause ending (`admin_resume_escrow`, `emergency_unpause`, `emergency_unpause_parties`, cancel-lock settlement) | deadline calculations |
| Window baseline | `DataKey::WindowPauseBaseline(i)` | `set_milestone_due_dates`, `mark_delivered`, `raise_dispute` | `request_revision`, a cleared due date | `reclaim_overdue`, review/auto-release, dispute escalation |
| Multisig lock | `DataKey::MultisigLocked` | `multisig_lock` | `multisig_admin_override_release`, `multisig_admin_override_refund` | the multisig override and split endpoints |
| Tax record | `DataKey::TaxWithholdingLock(i)` | `tax_withholding_deductions` | `admin_override_tax_release`, `admin_override_tax_refund`, `admin_override_tax_split_refund` | the tax override endpoints |
| Owed balance | `DataKey::Owed(address)`, `DataKey::TotalOwed` | any payout whose transfer fails | `withdraw`, `withdraw_to` | `withdraw`, `withdraw_to`, settlement balance caps |

There are two pauses: the admin pause (`Paused`) and the party pause (`Ep`).
Every entry point reads pause state through one helper, `is_paused`, which is
true while either is set. `assert_not_paused` rejects with `Paused` while
`is_paused` holds; `ensure_not_paused` does the same and also rejects with
`EscrowLocked` while `CancelLock` is set. The emergency refund endpoints
require `is_paused` instead (`NotPaused` otherwise).

### Paused time does not consume response windows (#972)

Because the guards above prevent the parties from acting, wall-clock time
spent paused cannot count against them. `PausedAt` records when the first
blocking state opens; `PausedSeconds` banks each completed interval when the
last one closes. Overlapping admin, party and cancel-lock pauses share a
single interval, so the same seconds are never counted twice. On migration an
already-paused escrow anchors `PausedAt` at the migration ledger, since its
original pause time is unknowable.

Each time-limited window snapshots the cumulative pause clock when it opens
in `WindowPauseBaseline(i)`:

- the overdue window starts when the milestone's due date is set;
- the client review / auto-release window starts at `mark_delivered`;
- the dispute escalation window starts at `raise_dispute`.

A deadline is then `window_start + configured_seconds + (current_paused_seconds -
window_baseline)`. Pauses that ended before the window opened are excluded,
and a pause still in progress contributes the seconds elapsed so far. The same
adjustment is used by `reclaim_overdue`, `claim_auto_release` /
`trigger_auto_release`, `request_revision`, `raise_dispute`,
`escalate_dispute`, and `time_until_auto_release`. The admin cancel overrides
deliberately keep the nominal dispute timeout: their own cancel lock would
otherwise freeze the clock and deadlock the only endpoint that can settle a
locked dispute. A request revision clears the baseline; the next delivery (or
dispute) captures a fresh one. An incident pause therefore never decides which
party gets paid.

## Payouts

Every payout from the contract to the client or freelancer goes through
`pay_or_credit`: the tokens are pushed to the recipient, and if that transfer
fails (for example a classic asset whose recipient has no trustline) the amount
is credited to `DataKey::Owed(recipient)` instead, so the settlement still
completes. The persistent credit is extended to `TTL_EXTEND_TO` when written
and emits `credited` with the recipient as an indexed topic and
`{ amount, total_owed }` as data. Successful direct transfers emit no
`credited` event. The recipient claims credited amounts with `withdraw`. In
the tables below `→ freelancer` and `→ client` mean a payout made this way.

## State-changing entry points

Columns: required signer(s), guards checked before the transition, allowed
source milestone status, resulting status, token movement and published event
topic.

### Setup and funding

| Entry point | Signer(s) | Guards | Source status | Target status | Token movement | Event |
|---|---|---|---|---|---|---|
| `__constructor` | deployer | not initialized; valid addresses; non-empty positive amounts; `0 < auto_release_seconds <= MAX_AUTO_RELEASE_SECONDS` (10 years) | none | every milestone `Pending` | none | `init` |
| `fund` | client | `ensure_not_paused`; not funded | n/a | job `funded = true` | client → contract, total amount | `fund` |
| `fund_milestones` | client | `ensure_migrated`; `ensure_not_paused`; `PerMilestone` funding mode; non-empty list of at most `MAX_BATCH_APPROVALS` distinct in-range indices; every listed milestone unfunded with a positive amount | n/a | job `funded = true` once every milestone is funded | client → contract, the summed amount of the listed milestones (received amount checked) | `msfund` (one per listed milestone) |
| `add_whitelisted_token` | admin | not funded; whitelist not full | n/a | n/a | none | `wtok` |
| `remove_whitelisted_token` | admin | not funded; token present; not the last token | n/a | n/a | none | `wldel` |
| `accept_job` | freelancer | not already accepted by the freelancer | n/a | sets freelancer acceptance | none | `acceptjob` |
| `accept_arbiter` | arbiter | not already accepted by the arbiter | n/a | sets arbiter acceptance | none | `acceptarb` |
| `withdraw_unaccepted` | client | `ensure_not_paused`; funded; not accepted by both; `ACCEPTANCE_WINDOW_SECONDS` (7 days) passed since funding | every milestone except `Released`, `Refunded` | `Refunded` | → client, sum of remaining | `unaccref` |

### Party changes

Both need the client's and the freelancer's signatures. Neither checks
acceptance or funding, so they work before and after either; the recorded
acceptance flags are left as they are.

| Entry point | Signer(s) | Guards | Source status | Target status | Token movement | Event |
|---|---|---|---|---|---|---|
| `replace_arbiter` | client and freelancer | `ensure_migrated`; `ensure_not_paused`; valid address; new arbiter is not the client, the freelancer or the current arbiter; no milestone `Disputed` | any, but no milestone may be `Disputed` | unchanged; `JobMeta.arbiter` replaced | none | `arbchg` |
| `rotate_freelancer` | client and current freelancer | valid address; not the current freelancer; not the client, the arbiter or the admin | any | unchanged; `JobMeta.freelancer` replaced, and later payouts go to the new address; `Owed` credits stay withdrawable by the old one | none | `freerot` |

### Milestone workflow

| Entry point | Signer(s) | Guards | Source status | Target status | Token movement | Event |
|---|---|---|---|---|---|---|
| `mark_delivered` | freelancer | `ensure_not_paused`; funded; accepted by both; legacy path that records an all-zero deliverable hash — prefer `mark_delivered_with_hash` | `Pending` | `Delivered` | none | `deliver` |
| `mark_delivered_with_hash` | freelancer | same guards as `mark_delivered`; additionally takes a 32-byte `deliverable` hash of the delivered artifact, stored on the milestone and echoed in the `deliver` event | `Pending` | `Delivered` | none | `deliver` |
| `extend_milestone_deadline` | client | `assert_not_paused`; `extra_seconds > 0` | `Delivered`, `PartiallyReleased` | unchanged | none | `extend` |
| `approve_partial` | client | `ensure_not_paused`; funded; `0 < amount <= remaining` | `Delivered`, `PartiallyReleased` | `PartiallyReleased`, or `Released` when fully paid | → freelancer, `amount` | `approve` |
| `approve_milestone` | client | `ensure_not_paused`; funded | `Delivered` | `Released` | → freelancer, remaining | `approve` |
| `approve_milestones` | client | `ensure_not_paused`; valid `client` address; funded; 1 to `MAX_BATCH_APPROVALS` (10) distinct, in-range indices (`InvalidMilestone`); every listed milestone funded, in a source status, with remaining > 0 (`InvalidAmount`); all-or-nothing | `Delivered`, `PartiallyReleased` | `Released` | → freelancer, summed remaining of all listed milestones in one transfer | `approve` (one per milestone, in the given order) |
| `claim_auto_release` | freelancer | `ensure_not_paused`; auto-release deadline passed | `Delivered` | `Released` | → freelancer, remaining | `claim` |
| `withdraw` | recipient | owed balance > 0 | n/a | n/a | contract → caller, owed balance | `withdraw` |
| `withdraw_to` | recipient | owed balance > 0; `recipient` not zero or the contract | n/a | n/a | contract → `recipient`, caller's owed balance | `withdraw` |

### Milestone amendments

Each needs both the client's and the freelancer's signatures (both addresses
must match the job), and keeps `total_amount == Σ milestone.amounts`.

| Entry point | Signer(s) | Guards | Source status | Target status | Token movement | Event |
|---|---|---|---|---|---|---|
| `add_milestone` | client and freelancer | `ensure_not_paused`; job funded; `amount > 0`; fewer than `MAX_MILESTONES` milestones; new total fits `i128` | n/a (appends) | new milestone `Pending`, funded | client → contract, `amount` | `ms_add` |
| `reduce_milestone` | client and freelancer | `ensure_not_paused`; job funded; valid index; `0 < new_amount <` current amount; available balance covers the refund | `Pending` | unchanged; amount lowered | contract → client (or credited to `Owed`), the difference | `ms_reduce` |
| `increase_milestone` | client and freelancer | `ensure_migrated`; `ensure_not_paused`; valid index; milestone funded, or unfunded under `PerMilestone` funding; `new_amount >` current amount; new total fits `i128` | `Pending` | unchanged; amount raised | funded milestone: client → contract, the difference (received amount checked); unfunded: none, `fund_milestone` collects it later | `ms_incr` |

### Disputes

| Entry point | Signer(s) | Guards | Source status | Target status | Token movement | Event |
|---|---|---|---|---|---|---|
| `raise_dispute` | client or freelancer | `ensure_not_paused`; funded; accepted by both; milestone amount > 0 (`InvalidAmount`); a `Delivered` milestone's auto-release deadline has not passed (`ReviewWindowClosed`) | `Delivered`, `PartiallyReleased` | `Disputed` | none | `dispute` |
| `submit_evidence` | client or freelancer | `ensure_not_paused`; funded; milestone `Disputed`; fewer than `MAX_DISPUTE_EVIDENCE_ENTRIES` hashes recorded | `Disputed` | `Disputed` | none | `evidence` |
| `escalate_dispute` | client or freelancer | `ensure_not_paused`; funded; milestone `Disputed`; `DisputeInfo` present; pause-adjusted dispute timeout elapsed (`DisputeTimeoutNotReached` otherwise) | `Disputed` | Restores `DisputeInfo.previous_status` (`Delivered` or `PartiallyReleased`) | none | `dispescal` |
| `resolve_dispute` | arbiter | `ensure_not_paused`; funded; accepted by both | `Disputed` | `Released` (release) or `Refunded` (refund) | arbiter fee first, then → freelancer or → client, remaining; rejects with `InsufficientBalance` if balance < remaining | `resolve` |
| `apply_dispute_arbitration_split` | arbiter | `ensure_not_paused`; funded; accepted by both | `Disputed` | `Refunded`, `Split` or `Released` depending on the shares | arbiter fee first, then → client and → freelancer by `client_refund_bps`; rejects with `InsufficientBalance` if balance < remaining | `resolve`, `arbsplit` |

`raise_dispute` takes a 32-byte `reason_hash` and persists a `DisputeInfo`
record holding the ledger timestamp (`disputed_at`), the status to restore on
escalation, the `reason_hash`, the caller as `raised_by` (#997), and an evidence
list that starts empty (#712). `migrate` (schema 3 to 4) adds `raised_by` to
disputes that were already open, using the job's client as a placeholder because
the raiser was not stored; the `dispute` event's `caller` is authoritative for
those.
Either party can append up to `MAX_DISPUTE_EVIDENCE_ENTRIES` (10) hashes with
`submit_evidence` while the milestone is `Disputed`; each submission emits
`evidence` and is readable through `get_dispute_info`. Resolving, escalating or
admin-overriding a dispute deletes the record, so the evidence trail never
outlives the dispute it belongs to.

Both closing entry points — `resolve_dispute` and
`apply_dispute_arbitration_split` — additionally take a 32-byte
`decision_hash`: a commitment to the arbiter's written decision (#1015). The
document itself stays off-chain (escrow-backend storage, keyed by the hash);
the contract accepts any 32 bytes without validation, exactly like
`reason_hash`, and echoes the value verbatim in the `resolve` event (and, for
a split, in `arbsplit` too). Because resolution deletes the `DisputeInfo`
record, the emitted event — not storage — is where the commitment survives.

### Cancellation

| Entry point | Signer(s) | Guards | Source status | Target status | Token movement | Event |
|---|---|---|---|---|---|---|
| `cancel_escrow` | client or freelancer | `assert_not_paused`; not cancel locked; funded; positive balance; caller has not already approved an unexpired round | n/a | records (or refreshes) a first approval with `approved_at`; second approval inside the TTL sets `CancelLock` | none | `cxlappr` (mask + `approved_at`), or `cancel` when locked |
| `revoke_cancel_approval` | client or freelancer | not cancel locked; caller has approved | n/a | clears caller's approval | none | `cancelrev` |
| `admin_override_cancel_release` | admin | `CancelLock` set; funded | every milestone except `Released`, `Refunded` | `Released`; clears `CancelLock`; resets `YieldAccrued` | → freelancer, sum of remaining | `adcovls` |
| `admin_override_cancel_refund` | admin | `CancelLock` set; funded | every milestone except `Released`, `Refunded` | `Refunded`; clears `CancelLock` and `YieldAccrued` | → client, sum of remaining | `adcovrf` |

Cancellation is a two-party handshake: one party approves, the `CancelLock` only
fires when the other party approves too. A single-party approval is valid for
`CANCEL_APPROVAL_TTL_SECONDS` (7 days) from `approved_at`. Once that age is
reached the approval is treated as absent (#713): the next `cancel_escrow` call
records a fresh first approval under the caller's bit, restarts `approved_at` at
the current ledger timestamp, and does **not** set the lock. The stale bit is
overwritten, so the original approver must opt in again. `cxlappr` carries
`approved_at` so indexers can compute the same deadline off-chain.

### Admin overrides

| Entry point | Signer(s) | Guards | Source status | Target status | Token movement | Event |
|---|---|---|---|---|---|---|
| `admin_override_release` | admin | funded | any except `Released`, `Refunded` | `Released`; resets `YieldAccrued` | → freelancer, remaining | `admovrls` |
| `admin_override_refund` | admin | `assert_not_paused`; funded | any except `Released`, `Refunded` | `Refunded`; resets `YieldAccrued` | → client, remaining | `admovrf` |
| `admin_override_streaming_release` | admin | funded | `Disputed` | `Refunded`, `Split` or `Released` depending on the shares | → client and → freelancer by elapsed time; rejects with `InsufficientBalance` if balance < remaining | `admstrm` |
| `multisig_admin_override_release` | admin | `MultisigLocked` set; funded | any except `Released`, `Refunded` | `Released`; clears `MultisigLocked` | → freelancer, remaining | `msadmrel` |
| `multisig_admin_override_refund` | admin | `MultisigLocked` set; funded | any except `Released`, `Refunded` | `Refunded`; clears `MultisigLocked` | → client, remaining | `msadmref` |
| `admin_override_tax_release` | admin | funded; tax record present | any except `Released`, `Refunded` | `Released`; removes tax record | → freelancer, net amount | `adtxrls` |
| `admin_override_tax_refund` | admin | funded; tax record present | any except `Released`, `Refunded` | `Refunded`; removes tax record | → client, gross amount | `adtxrfd` |
| `admin_override_tax_split_refund` | admin | funded; tax record present | any except `Released`, `Refunded` | `Released`, or `Refunded` when the freelancer share is zero; removes tax record | → client and → freelancer, net of tax | `adtwsplt` |
| `tax_withholding_deductions` | client and freelancer | funded; `tax_rate_bps <= 10_000` | `Pending`, `Delivered`, `PartiallyReleased` | unchanged; writes tax record | none | `taxwith` |

### Pauses and locks

| Entry point | Signer(s) | Guards | Effect | Token movement | Event |
|---|---|---|---|---|---|
| `emergency_pause` | client and freelancer | not already paused | sets `Ep` and `EpParty` | none | `empause` |
| `emergency_unpause_parties` | client and freelancer | party pause set | clears `Ep` and `EpParty` | none | `emunpausp` |
| `emergency_unpause` | admin | paused | clears `Ep`, `EpParty` and `Paused` | none | `emunpause` |
| `emergency_pause_admin_override` | admin | not already paused | deprecated alias: sets `Paused` | none | `emoverrid` |
| `admin_pause_escrow` | admin | none (no-op when already paused) | sets `Paused` | none | `pause` |
| `admin_resume_escrow` | admin | paused | clears `Paused` | none | `resume` |
| `multisig_lock` | admin | not already locked | sets `MultisigLocked` | none | `mslock` |

### Admin, fees, yield and upgrades

| Entry point | Signer(s) | Guards | Effect | Event |
|---|---|---|---|---|
| `transfer_admin` | current admin | no pending admin transfer | replaces admin | `admin` |
| `propose_admin_transfer` | admin | no pending admin transfer | stores pending transfer | `adminprp` |
| `execute_admin_transfer` | anyone | pending transfer; its proposal reached the multisig threshold | replaces admin; clears pending transfer | `adminexc` |
| `cancel_admin_transfer_proposal` | admin | pending transfer | clears pending transfer | `admincxl` |
| `set_admin_role` | admin | valid `new_address` | assigns the `AdminRole` (`Upgrader`, `Operator`, `FeeManager`, `Resolver`) to `new_address`; passing the admin's own address clears the delegate so the admin holds the role again | `rolechg` |
| `multisig_approval_init` | admin | not already initialised; valid signer set and threshold | stores signer set and threshold | `msiginit` |
| `multisig_approve` | registered signer | signer registered; proposal exists; proposal `Pending` | sets the signer's bit for the proposal (idempotent per signer) | `msigappr` |
| `propose_multisig_config` | admin | multisig initialised; valid new signer set and threshold; no pending config change | stores pending signer set and threshold; opens a proposal and returns its id | `msigcfgp` |
| `execute_multisig_config` | anyone | pending config change; its proposal reached the current multisig threshold | replaces signer set and threshold; clears pending change; resets approvals on a pending admin transfer | `msigcfg` |
| `cancel_multisig_config_proposal` | admin | pending config change | clears pending change; marks its proposal cancelled | `msigcfgx` |
| `set_platform_fee_allocation` | admin | allocation not locked; valid shares | stores allocation | `pf_set` |
| `propose_treasury_update` | `FeeManager` role holder (the admin while unassigned) | valid recipient; timestamp addition does not overflow | stores or replaces a pending recipient effective after `TREASURY_UPDATE_DELAY_SECONDS` (7 days) | `treas_prp` |
| `apply_treasury_update` | `FeeManager` role holder (the admin while unassigned) | pending update exists; its effective timestamp has arrived | sets the treasury and clears the pending update | `treasury` |
| `get_treasury` | none (read-only) | contract initialised | returns the applied treasury, or the admin while none has been applied | none |
| `get_pending_treasury` | none (read-only) | none | returns the pending treasury change and its effective time, if any | none |
| `set_tax_recipient` | `FeeManager` role holder (the admin while unassigned) | valid recipient address | stores tax recipient | `taxrcpt` |
| `lock_platform_fee_allocation` | admin | allocation initialised | locks allocation | `pf_lock` |
| `pf_alloc_admin_override` | admin | allocation locked; valid shares | stores allocation, unlocked | `pf_ovr` |
| `set_escrow_interest_yield` | admin | yield state not locked; shares sum to 10 000 | stores yield shares | `yldset` |
| `set_interest_yield_consent` | admin, client and freelancer | yield state not locked; shares sum to 10 000 | stores yield shares | `yldcons` |
| `lock_escrow_interest_yield` | admin | yield state unlocked | locks yield state | `yldlock` |
| `unlock_escrow_interest_yield` | admin | yield state locked | unlocks yield state | `yldunlock` |
| `admin_set_yield_rate` | admin | `assert_not_paused`; not emergency paused; `rate_bps <= 10_000` | stores yield rate | `yldrate` |
| `admin_accrue_yield` | admin | valid milestone; positive amount | adds to `YieldAccrued` | `yldacc` |
| `cancel_treasury_update` | `FeeManager` role holder (the admin while unassigned) | pending treasury update | clears pending treasury update | `treascxl` |
| `sweep_excess` | client or admin | `ensure_migrated`; `ensure_not_paused`; caller is the client or admin (`Unauthorized`); excess > 0 (`NothingToSweep`). Excess is the whole balance for any other token; for the escrow token it is the balance minus outstanding obligations (unreleased remainder of every funded non-terminal milestone, accrued yield and owed `withdraw` credits), and a balance below those obligations fails with `InsufficientBalance` | contract → client, the excess | `sweep` |
| `upgrade` | `Upgrader` role holder (the admin while unassigned) | `Upgrader` role (the delegate if set, otherwise the stored admin); runs even while paused/cancel-locked (#973) | installs new contract code and increments the stored version counter | `upgrade` |
| `migrate` | `Upgrader` delegate or admin | `Upgrader` role only; `ensure_not_migrated` (`AlreadyMigrated` when storage is already at `SCHEMA_VERSION`) | rewrites stored entries stepwise (v1→2→3→4→5→6 as needed) and records `SCHEMA_VERSION` | `migrate` |

Upgrade procedure: call `upgrade` to install the new WASM, then call `migrate` before any other state-changing entry point. Once the installed code's `SCHEMA_VERSION` is ahead of stored storage, state-changing calls fail with `MigrationRequired` until `migrate` completes.

### Calculation endpoints

These return a computed split, but move no tokens and change no milestone or
escrow state. The entries that still publish an event are `cancel_escrow_split_refund`,
`cancel_escrow_claim_refund`, `admin_tax_withholding_deductions`,
`emergency_pause_claim_refund`, `emergency_pause_allocation`,
`payment_streaming_milestones`, `payment_streaming_consent`,
`milestone_time_extensions`, and `time_extensions_consent`.
All other rows publish nothing — the events listed in SPEC were removed in #676.

| Entry point | Signer(s) | Guards | Event |
|---|---|---|---|
| `split_refund_net_distribution` | none | not paused | none |
| `calculate_platform_fee_split` | none | allocation initialised | none |
| `escrow_interest_yield` | none | valid inputs | none |
| `interest_yield_split_refund` | none | not paused; yield state unlocked | none |
| `tax_withholding_split_refund` | none | valid inputs | none |
| `cancel_escrow_split_refund` | none | `ensure_not_paused`; `assert_not_paused` | `cxlspref` |
| `cancel_escrow_claim_refund` | admin | `CancelLock` set | `cxlspref` |
| `multisig_split_refund` | admin | `MultisigLocked` set | none |
| `compute_ratio_allocation` | none (read-only calculation) | `total_amount` > 0; non-empty `ratios` with no negative entry and a positive sum; at most `MAX_MULTISIG_RATIO_COUNT` entries | none |
| `admin_tax_withholding_deductions` | admin | funded | `taxwh` |
| `emergency_pause_split_refund` | client, freelancer or admin | emergency paused | none |
| `emergency_pause_claim_refund` | admin | emergency paused | `epclaim` |
| `emergency_pause_allocation` | client, freelancer or admin | emergency paused | `epalloc` |
| `payment_streaming_milestones` | contract, client and freelancer | not paused | `p_stream` |
| `payment_streaming_consent` | client and freelancer | not paused | `p_strcns` |
| `milestone_time_extensions` | contract, client and freelancer | none | `m_ext` |
| `time_extensions_consent` | client and freelancer | not paused | `m_extcns` |

## Invariants

1. **Conservation.** For every milestone, the amount paid to the freelancer plus
   the amount refunded to the client must not exceed `amount`, and the contract
   must only pay out what it received in `fund`. Owed balances stay inside the
   contract and are excluded from the available balance used by settlement
   caps, so they are always backed.
2. **Terminal states are final.** No entry point accepts `Released` or
   `Refunded` as a source status.
3. **Delivery precedes approval.** `approve_milestone` and `claim_auto_release`
   require `Delivered`; `approve_partial` requires `Delivered` or
   `PartiallyReleased`.
4. **Parties consent before work starts.** Delivery and dispute endpoints
   require that both the freelancer (`accept_job`) and the arbiter
   (`accept_arbiter`) accepted the job; otherwise the client can reclaim the
   escrow with `withdraw_unaccepted` once the acceptance window has passed.
5. **Disputes are resolved only by the arbiter or the admin.** A `Disputed`
   milestone is moved only by `resolve_dispute`, `apply_dispute_arbitration_split`
   (arbiter) or the admin override endpoints.
6. **Who can move funds while paused.**
   - While emergency paused (`Ep`) or cancel locked, every endpoint guarded by
     `ensure_not_paused` is rejected: `fund`, `mark_delivered`,
     `approve_partial`, `approve_milestone`, `claim_auto_release`,
     `raise_dispute`, `submit_evidence`, `resolve_dispute`,
     `apply_dispute_arbitration_split` and
     `upgrade`. The admin override endpoints do not check `Ep`, so only the
     admin can move funds.
   - While admin paused (`Paused`), `admin_override_refund` and
     `extend_milestone_deadline` are rejected.
   - `withdraw` is not gated by any pause, so owed balances can always be
     claimed.
7. **Stale cancel intent never locks.** A single-party cancel approval expires
   `CANCEL_APPROVAL_TTL_SECONDS` after it was recorded. `cancel_escrow` treats an
   expired approval as absent, so the lock can only ever be completed by two
   approvals made within the same 7-day window.

## Read-only endpoints

These neither change state nor publish events: `get_job`, `get_reputation`,
`version`, `is_token_whitelisted`, `get_whitelisted_tokens`,
`time_until_auto_release`, `dispute_arbitration_split`, `is_emergency_paused`,
`get_platform_fee_allocation`, `is_multisig_approved`,
`get_pending_admin_transfer`, `is_escrow_interest_yield_locked`,
`get_escrow_interest_yield`, `get_yield_info`, `is_multisig_locked`,
`get_dispute_info`, `get_acceptance`, `get_acceptance_deadline`,
`get_dispute_timeout` (#971), `get_escrow_state`, `get_milestone_due_at`,
`get_pending_multisig_config`. `get_acceptance` returns
`(freelancer, arbiter)`; `get_acceptance_deadline` is `None` until funding
writes `FundedAt`.

Single-value getters, also read-only:

- `get_arbiter_fee_bps() -> u32`: arbiter fee in basis points; `0` when none was set. No errors.
- `get_funding_mode() -> Result<FundingMode, Error>`: `Upfront` when no mode is stored. `NotInitialized`.
- `get_milestone(index) -> Result<Milestone, Error>`: one milestone, with `funded` computed for it. `NotInitialized`, `InvalidMilestone`.
- `get_milestone_spec_hash(index) -> Result<BytesN<32>, Error>`: the milestone's committed description hash. `NotInitialized`, `InvalidMilestone`.
- `get_revision_count(milestone_index) -> Result<u32, Error>`: revisions requested so far; `0` when none. `NotInitialized`, `InvalidMilestone`.
- `get_admin_role(role) -> Result<Address, Error>`: the role's assignee, or the root admin when unassigned. `NotInitialized`.
- `get_owed(address) -> Result<i128, Error>`: amount credited to `address` and not yet withdrawn; `0` when none. No writes, TTL extensions or events. `NotInitialized`.
- `get_tax_recipient() -> Option<Address>`: `None` when no tax recipient is configured. No errors.
- `schema_version() -> u32`: storage layout version; `1` on deployments that predate the marker. No errors.
- `get_escrow_state() -> Result<EscrowState, Error>`: one-call snapshot of the job, admin, pause and cancel state, milestone timing, fee allocation, funding mode, acceptance and version. Takes no parameters. `NotInitialized`.
- `get_milestone_due_at(index) -> Result<u64, Error>`: delivery deadline of milestone `index`, or `0` when none is set. `NotInitialized`, `InvalidMilestone`.
- `get_pending_multisig_config() -> Option<PendingMultiSigConfig>`: pending signer set, threshold and proposal ID, or `None`. Takes no parameters. No errors.
