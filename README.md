# Milestone Escrow Contract

A Soroban smart contract on Stellar that enables trustless milestone-based escrow between a client, freelancer, and arbiter.

## Overview

This contract allows a client to fund a job broken into milestones. Funds are locked in the contract and released per milestone only when the client approves delivery. Disputes can be raised by either party and resolved by a designated arbiter.

## Trust Model

The escrow's protection depends on **four distinct roles** assigned at deploy time via `__constructor`:

- **Admin** — the platform operator. Holds admin-only endpoints (whitelist management, pause/resume, admin overrides, upgrades). The admin is expected to be a neutral platform address, not the client or freelancer.
- **Client** — funds the job and approves milestone releases.
- **Freelancer** — delivers milestones and receives payouts.
- **Arbiter** — a neutral third party that resolves disputes via `resolve_dispute` and `apply_dispute_arbitration_split`.

`__constructor` enforces party distinctness: it rejects any collision among `admin`, `client`, `freelancer`, and `arbiter` with `Error::InvalidParties`. This prevents the client from resolving their own disputes (arbiter == client), the freelancer from ruling in their own favour (arbiter == freelancer), or the client from holding every admin override (admin == client). The frontend must pass four genuinely distinct addresses — it must not reuse the connected wallet as both admin and client.

### Administrative Roles

The admin's powers are split into narrower roles (issue #761), so day-to-day
keys need not hold upgrade or fund-moving rights. The root admin assigns each
role with `set_admin_role`; until then the root admin holds it. Assigning the
root admin's own address restores the default. `get_admin_role` returns the
current holder, and [`AUTH.md`](contracts/milestone-escrow/AUTH.md) lists the
role each function requires.

| Role | Permissions |
|---|---|
| `Upgrader` | `upgrade`, `migrate`. Use a cold key. |
| `Operator` | Pause and resume, including the emergency pause controls. |
| `FeeManager` | Fees, yield, tax settings and the token whitelist. |
| `Resolver` | Admin overrides of stuck payouts, and multisig lock and setup. A cancel override (`admin_override_cancel_release` / `_refund`) is refused with `DisputeTimeoutNotReached` while any milestone's dispute is younger than the dispute timeout. |
| root admin | Assigns roles, admin transfer (`transfer_admin`, `propose_admin_transfer`), signer-set changes (`propose_multisig_config`) and `sweep_excess`. |

## Arbiter Fee

The constructor's `settings.arbiter_fee_bps` sets an arbiter fee (basis points, max 1,000 = 10 %). When an escrow has a fee, `resolve_dispute` and `apply_dispute_arbitration_split` first pay that share of the disputed milestone's remaining balance to the arbiter, then pay or split the rest between client and freelancer. The fee is fixed at construction; `0` means no fee, and milestones that never go to dispute never pay one (#738).

### What the admin can do

- Pause and resume the escrow (`admin_pause_escrow`, `admin_resume_escrow`).
- Override-release or override-refund a milestone **only when** the milestone is `Disputed` (arbiter unreachable or timed out) **or** the two-party cancel lock is active. Overriding a `Pending`, `Delivered`, or `PartiallyReleased` milestone that has no open dispute is rejected with `InvalidStatus`.
- Override a streaming-release split on a `Disputed` milestone (`admin_override_streaming_release`).
- Manage token whitelists and upgrades.

### What the admin cannot do

- Release or refund a milestone that has not been disputed and has no cancel lock active — the arbiter's role is preserved for normal settlement.
- Act as a unilateral custodian: admin overrides require a genuine deadlock (dispute or cancel) before they fire.

## Contract Functions

The contract exposes **94 public functions** grouped by category below.

### Core Escrow (Initialization & Funding)

| Function | Caller | Description |
|---|---|---|
| `__constructor` | Deployer | Atomically initializes the job with milestone amounts, spec hashes and `settings` (`EscrowSettings`: funding mode, dispute timeout, arbiter fee) |
| `get_arbiter_fee_bps` | Anyone | Read the arbiter fee (0 when none) |
| `fund` | Client | Deposit total amount into contract (Upfront mode) |
| `fund_milestone` | Client | Deposit one milestone (PerMilestone mode) |
| `get_funding_mode` | Anyone | View the current funding mode |
| `accept_job` | Freelancer | Freelancer accepts the job |
| `accept_arbiter` | Arbiter | Arbiter accepts the job |
| `withdraw_unaccepted` | Client | Reclaim funds if job not accepted within 7 days |
| `add_milestone` | Client + Freelancer | Append a new Pending milestone to a funded job; the client deposits its amount in the same call (capped at `MAX_MILESTONES` = 50) |
| `reduce_milestone` | Client + Freelancer | Lower a Pending milestone's amount and refund the difference to the client |
| `increase_milestone` | Client + Freelancer | Raise a Pending milestone's amount; the client deposits the difference if the milestone is funded |
| `rotate_freelancer` | Client + Freelancer | Move the freelancer role and future payouts to a new address |
| `replace_arbiter` | Client + Freelancer | Appoint a new arbiter when the sitting one is unavailable; refused while a dispute is open |
| `get_job` | Anyone | View current job state |
| `get_milestone` | Anyone | View one milestone without loading the whole job |
| `get_milestone_due_at` | Anyone | Get milestone delivery deadline (`index` parameter; `0` when none). Errors: `NotInitialized`, `InvalidMilestone` |
| `get_escrow_state` | Anyone | One-call snapshot of job, admin, pause/cancel state, milestone timing, fee allocation, funding mode, acceptance and version (no parameters). Error: `NotInitialized` |
| `milestone_count` | Anyone | Number of milestones |
| `version` | Anyone | Get contract version |

### Milestone Lifecycle

| Function | Caller | Description |
|---|---|---|
| `mark_delivered` | Freelancer | Mark a milestone as delivered (legacy path; records an all-zero deliverable hash) |
| `mark_delivered_with_hash` | Freelancer | Mark a milestone as delivered and store a 32-byte `deliverable` hash (`freelancer`, `milestone_index`, `deliverable` parameters); same errors as `mark_delivered` |
| `request_revision` | Client | Return a delivered milestone to Pending (max 3 revisions) |
| `get_revision_count` | Anyone | Get revision count for a milestone |
| `extend_milestone_deadline` | Client | Extend auto-release deadline for a delivered milestone |
| `claim_auto_release` | Freelancer | Auto-release a delivered milestone after deadline |
| `trigger_auto_release` | Anyone | Same release as `claim_auto_release`, callable by anyone; pays the freelancer |
| `time_until_auto_release` | Anyone | Time remaining until auto-release |
| `approve_partial` | Client | Partially release funds for a milestone |
| `approve_milestone` | Client | Release funds for a delivered milestone |
| `approve_milestones` | Client | Approve up to 10 milestones in one call |
| `withdraw` | Freelancer/Client | Withdraw released funds or refunds |

### Disputes & Arbitration

| Function | Caller | Description |
|---|---|---|
| `raise_dispute` | Client or Freelancer | Freeze a milestone for arbitration, committing a 32-byte `reason_hash` |
| `submit_evidence` | Client or Freelancer | Anchor an evidence hash on an open dispute (max 10 per dispute) |
| `get_dispute_info` | Anyone | Read who raised the dispute, the reason hash, timestamps and evidence trail |
| `escalate_dispute` | Client or Freelancer | After timeout, restore milestone to pre-dispute status |
| `resolve_dispute` | Arbiter | Release to freelancer or refund to client, after any arbiter fee, committing a 32-byte `decision_hash` of the written decision |
| `dispute_arbitration_split` | Arbiter | Propose a split between client/freelancer |
| `apply_dispute_arbitration_split` | Arbiter | Apply the proposed arbitration split, committing a 32-byte `decision_hash` of the written decision |

### Cancellation

| Function | Caller | Description |
|---|---|---|
| `cancel_escrow` | Client or Freelancer | Initiate escrow cancellation |
| `revoke_cancel_approval` | Client or Freelancer | Revoke cancellation approval |
| `admin_override_cancel_release` | Admin | Admin override: release to freelancer |
| `admin_override_cancel_refund` | Admin | Admin override: refund to client |

### Emergency Pause

There are two pauses: the **admin pause** (`admin_pause_escrow` /
`admin_resume_escrow`, flag `Paused`) and the **party pause**
(`emergency_pause` / `emergency_unpause_parties`, flag `Ep`). Either one blocks
every pause-guarded endpoint, and `is_emergency_paused` reports `true` while
either is set. `emergency_unpause` lets the admin lift both.

| Function | Caller | Description |
|---|---|---|
| `emergency_pause` | Client & Freelancer | Jointly pause the contract |
| `emergency_unpause` | Admin | Admin lifts any pause (party or admin) |
| `emergency_unpause_parties` | Client & Freelancer | Jointly lift a party-initiated pause |
| `emergency_pause_admin_override` | Admin | Deprecated alias of `admin_pause_escrow` |
| `is_emergency_paused` | Anyone | Check if contract is paused |
| `emergency_pause_split_refund` | Admin/Client/Freelancer | Compute split while paused (read-only) |
| `emergency_pause_claim_refund` | Admin | Settle emergency refund (claim) |
| `emergency_pause_allocation` | Admin/Client/Freelancer | Allocate frozen balance to parties |

### Admin & Upgrades

| Function | Caller | Description |
|---|---|---|
| `transfer_admin` | Admin | Transfer admin role |
| `set_admin_role` | Admin | Assign an administrative role (Upgrader, Operator, FeeManager, Resolver) |
| `get_admin_role` | Anyone | Current holder of a role |
| `add_whitelisted_token` | Admin | Add token to whitelist |
| `remove_whitelisted_token` | Admin | Remove token from whitelist |
| `is_token_whitelisted` | Anyone | Check if token is whitelisted |
| `get_whitelisted_tokens` | Anyone | List all whitelisted tokens |
| `upgrade` | Admin | Upgrade contract WASM |
| `migrate` | Admin | Bring storage up to `SCHEMA_VERSION` after an upgrade |
| `admin_pause_escrow` | Admin | Admin pause (blocks user endpoints) |
| `admin_resume_escrow` | Admin | Admin resume |
| `propose_admin_transfer` | Admin | Propose multisig admin transfer |
| `execute_admin_transfer` | Multisig | Execute proposed admin transfer |
| `cancel_admin_transfer_proposal` | Admin | Cancel pending admin transfer |
| `get_pending_admin_transfer` | Anyone | View pending admin transfer |

### Platform Fees

| Function | Caller | Description |
|---|---|---|
| `set_platform_fee_allocation` | Admin | Set fee split (client/freelancer/treasury) |
| `propose_treasury_update` | FeeManager | Propose a treasury recipient change; it becomes effective after seven days. Errors: `NotInitialized`, `MigrationRequired`, `Unauthorized`, `InvalidAddress`, `ArithmeticOverflow`. Emits no event. |
| `apply_treasury_update` | FeeManager | Apply a pending treasury change after seven days. Errors: `NotInitialized`, `MigrationRequired`, `Unauthorized`, `NoPendingTreasuryUpdate`, `InvalidStatus`. Emits `treasury`. |
| `lock_platform_fee_allocation` | Admin | Lock fee allocation |
| `pf_alloc_admin_override` | Admin | Admin override for fee allocation |
| `get_platform_fee_allocation` | Anyone | View current fee allocation |
| `calculate_platform_fee_split` | Anyone | Calculate fee split for an amount |
| `propose_treasury_update` | Fee manager | Propose a new fee treasury; applies after a seven-day delay |
| `apply_treasury_update` | Fee manager | Apply the pending treasury once the delay has passed |
| `get_treasury` | Anyone | Current fee treasury (the admin until one is applied) |
| `get_pending_treasury` | Anyone | Pending treasury change and its `effective_at`, if any |

### Payment Streaming

| Function | Caller | Description |
|---|---|---|
| `payment_streaming_milestones` | Admin | Configure streaming for milestones |
| `payment_streaming_consent` | Client/Freelancer | Consent to streaming config |

### Time Extensions

| Function | Caller | Description |
|---|---|---|
| `milestone_time_extensions` | Admin | Configure time extensions |
| `time_extensions_consent` | Client/Freelancer | Consent to time extensions |

### Multisig

| Function | Caller | Description |
|---|---|---|
| `multisig_approval_init` | Admin | Initialize multisig signers & threshold |
| `get_pending_multisig_config` | Anyone | View the pending signer set, threshold and proposal ID, or none (no parameters, no errors) |
| `multisig_approve` | Signer | Approve a multisig proposal |
| `is_multisig_approved` | Anyone | Check if proposal is approved |
| `multisig_lock` | Admin | Lock multisig (require admin intervention) |
| `is_multisig_locked` | Anyone | Check if multisig is locked |
| `multisig_admin_override_release` | Admin | Override locked multisig: release |
| `multisig_admin_override_refund` | Admin | Override locked multisig: refund |
| `multisig_split_refund` | Signers | Split refund via multisig |

### Interest Yield

| Function | Caller | Description |
|---|---|---|
| `escrow_interest_yield` | Anyone | Estimate interest yield |
| `set_escrow_interest_yield` | Client/Freelancer | Configure yield share |
| `set_interest_yield_consent` | Client/Freelancer | Consent to yield config |
| `lock_escrow_interest_yield` | Admin | Lock yield config |
| `unlock_escrow_interest_yield` | Admin | Unlock yield config |
| `is_escrow_interest_yield_locked` | Anyone | Check if yield is locked |
| `interest_yield_split_refund` | Admin | Split refund with yield |
| `get_escrow_interest_yield` | Anyone | View yield state |
| `admin_set_yield_rate` | Admin | Set annual yield rate (bps) |
| `admin_accrue_yield` | Admin | Accrue yield to admin |

### Tax Withholding

| Function | Caller | Description |
|---|---|---|
| `tax_withholding_deductions` | Client + Freelancer | Record a tax withholding for a milestone (needs a tax recipient when tax > 0) |
| `set_tax_recipient` | Admin | Set the address that receives withheld tax |
| `get_tax_recipient` | Anyone | Read the tax recipient |
| `tax_withholding_split_refund` | Admin | Split refund with tax |
| `admin_override_tax_release` | Admin | Override tax: release |
| `admin_override_tax_refund` | Admin | Override tax: refund |
| `admin_override_tax_split_refund` | Admin | Override tax: split refund |
| `get_yield_info` | Anyone | View yield rate, accrued, paused |
| `admin_tax_withholding_deductions` | Admin | Admin compute tax withholding |

### Utilities

| Function | Caller | Description |
|---|---|---|
| `sweep_excess` | Client or Admin | Recover surplus tokens |
| `get_milestone_spec_hash` | Anyone | Get spec hash for milestone |
| `get_reputation` | Anyone | Get address reputation |
| `get_owed` | Anyone | Get amount credited to an address and still withdrawable |
| `compute_ratio_allocation` | Anyone | Compute ratio allocation (largest remainder) |

Events carry party addresses as extra topics for `getEvents` filtering; see
[EVENTS.md](EVENTS.md#indexed-topics).

### Which events represent state changes

Only endpoints that actually change ledger state publish events. Pure
calculation endpoints are side-effect free: they return their result and emit
nothing. This covers `escrow_interest_yield`, `split_refund_net_distribution`,
`calculate_platform_fee_split`, `dispute_arbitration_split`, and the
`*_split_refund` calculators (`interest_yield_split_refund`,
`tax_withholding_split_refund`, `multisig_split_refund`,
`emergency_pause_split_refund`, `cancel_escrow_split_refund`). Use
`simulateTransaction` to preview them. Consequently, any event emitted by an
escrow contract ID reflects a real state change or an explicit administrative
action — never a caller-supplied calculation.

Treasury recipient changes are proposed and applied by the `FeeManager` role
(the root admin while no delegate is assigned). `propose_treasury_update`
starts a seven-day delay (`TREASURY_UPDATE_DELAY_SECONDS`); applying earlier
returns `InvalidStatus`. A successful application emits `treasury` with the
new recipient in its event data. See the full event schema in
[EVENTS.md](EVENTS.md#credited).

| Event | Topics after the name | Data |
|---|---|---|
| `credited` | Recipient address | `{ amount, total_owed }` |

`credited` is emitted once when a payout transfer fails and the amount is
recorded as a withdrawable credit. A successful direct transfer emits no
`credited` event.

## Contract Errors

| Code | Error | Meaning |
|---|---|---|
| 1 | `AlreadyInitialized` | `initialize` was called more than once |
| 2 | `NotInitialized` | A call required the contract to be initialized but it was not |
| 3 | `AlreadyFunded` | `fund` was called after the escrow was already funded |
| 4 | `NotFunded` | An operation that requires the escrow to be funded was attempted while it was not |
| 5 | `Unauthorized` | Caller is not authorized to perform this action |
| 6 | `InvalidMilestone` | Milestone index is out of bounds or refers to an invalid milestone |
| 7 | `InvalidStatus` | Operation is not allowed for the current milestone status |
| 8 | `TokenNotWhitelisted` | The provided token address is not whitelisted by the admin |
| 9 | `TokenAlreadyWhitelisted` | Attempted to whitelist a token that is already whitelisted |
| 10 | `InvalidAmount` | Amount is zero, negative, or otherwise invalid for this operation |
| 11 | `DeadlineNotPassed` | Required deadline/timeout has not yet passed |
| 12 | `InvalidAddress` | Provided address is invalid |
| 13 | `Paused` | Contract is paused and this operation is not allowed while paused |
| 14 | `InvalidRatio` | Ratio sum is incorrect (must sum to BPS_SCALE) or values are out of range |
| 15 | `InvalidExtension` | Milestone time extension is invalid (e.g |
| 16 | `EscrowLocked` | Escrow is locked (e.g |
| 17 | `MultiSigNoSigners` | Multisig setup requires at least one signer |
| 18 | `MultiSigTooManySigners` | Multisig setup exceeds the maximum allowed number of signers |
| 19 | `MultiSigInvalidThreshold` | Multisig threshold is invalid (must be > 0 and <= number of signers) |
| 20 | `MultiSigDuplicateSigner` | Multisig setup contains duplicate signers |
| 21 | `AdminTransferPending` | A new `propose_admin_transfer` was attempted while one was already pending execution or cancellation |
| 22 | `NoPendingAdminTransfer` | `execute_admin_transfer` / `cancel_admin_transfer_proposal` was called with no proposal currently pending |
| 23 | `MultiSigThresholdNotMet` | `execute_admin_transfer` was called before the proposal's multisig approval threshold was reached |
| 24 | `DisputeAlreadyRaised` | Retained for error-code stability — no longer emitted (calling `raise_dispute` on an already `Disputed` milestone returns `InvalidStatus`) |
| 25 | `MultiSigEmptyBalance` | Retained for error-code stability — no longer emitted |
| 26 | `TaxWithholdingInProgress` | Retained for error-code stability — no longer emitted |
| 27 | `PlatformFeeAllocationInProgress` | Retained for error-code stability — no longer emitted |
| 28 | `EmergencyPauseInProgress` | Retained for error-code stability — no longer emitted |
| 29 | `AlreadyPaused` | `emergency_pause` was called while the contract is already paused |
| 30 | `NotPaused` | `emergency_unpause`, or a pause-gated endpoint such as `emergency_pause_claim_refund`, was called while the contract is not paused |
| 31 | `InvalidAllocationWeights` | A weight vector passed to `emergency_pause_allocation` was empty, exceeded the party cap, contained a negative weight, or summed to zero |
| 32 | `EmptyBalance` | An emergency refund / pause-gated endpoint was called while the contract holds zero token balance, so there is nothing to settle |
| 33 | `TimeExtInProgress` | Retained for error-code stability — no longer emitted |
| 34 | `PaymentStreamingInProgress` | Retained for error-code stability — no longer emitted |
| 35 | `FeeTooHigh` | A platform-fee allocation exceeded its per-party cap: treasury above `MAX_TREASURY_FEE_BPS` or client above `MAX_CLIENT_FEE_BPS` |
| 36 | `ArithmeticOverflow` | A checked `i128` operation inside a ratio/allocation computation would have overflowed or underflowed |
| 37 | `InsufficientBalance` | A settlement asked to distribute more than the contract currently holds in the escrowed token |
| 38 | `InvalidDisputeTimeout` | The dispute timeout is outside `MIN_DISPUTE_TIMEOUT_SECONDS` (1 day) to `MAX_DISPUTE_TIMEOUT_SECONDS` (180 days) |
| 39 | `DisputeTimeoutNotReached` | The configured dispute timeout has not elapsed yet |
| 40 | `InvalidFundingMode` | `fund` was called on a PerMilestone escrow, or `fund_milestone` was called on an Upfront escrow |
| 41 | `MaxRevisions` | `request_revision` was called after `MAX_REVISIONS` revisions |
| 42 | `NothingToSweep` | `sweep_excess` found no recoverable surplus |
| 43 | `NotAccepted` | A delivery or dispute endpoint was called before both the freelancer (`accept_job`) and the arbiter (`accept_arbiter`) accepted the job |
| 44 | `InvalidParties` | `initialize` was called with overlapping party addresses |
| 45 | `TooManyMilestones` | `add_milestone` was called on a job that already carries `MAX_MILESTONES` milestones |
| 46 | `EvidenceLimitReached` | `submit_evidence` was called after `MAX_DISPUTE_EVIDENCE_ENTRIES` hashes had already been recorded for the milestone's current dispute |
| 47 | `InvalidDuration` | `auto_release_seconds` is zero or above `MAX_AUTO_RELEASE_SECONDS` |
| 48 | `WhitelistFull` | The whitelist already contains `MAX_WHITELIST_SIZE` (50) entries |
| 49 | `WhitelistMinimum` | Removing a token would leave the whitelist empty (at least one token must remain) |
| 50 | `TooManyParties` | A ratio vector exceeds the maximum allowed number of parties (255) |
| 51 | `MigrationRequired` | Storage predates this code (after `upgrade`, before `migrate`); the admin must call `migrate` first |
| 52 | `AlreadyMigrated` | `migrate` was called on storage already at `SCHEMA_VERSION` |
| 53 | `MultiSigConfigPending` | `propose_multisig_config` was called while another signer-set change is pending |
| 54 | `NoPendingMultiSigConfig` | `execute_multisig_config` / `cancel_multisig_config_proposal` found no pending signer-set change |
| 55 | `DisputePending` | `replace_arbiter` was called while a milestone is `Disputed` |
| 56 | `ReviewWindowClosed` | `raise_dispute` or `request_revision` was called on a `Delivered` milestone after its auto-release deadline |
| 57 | `InvalidDeadline` | `set_milestone_due_dates` got a non-zero due date at or before the current ledger timestamp |
| 58 | `NoPendingTreasuryUpdate` | `cancel_treasury_update` / `apply_treasury_update` was called with no pending treasury change |
| 59 | `TreasuryUpdateNotReady` | `apply_treasury_update` was called before the proposal's `effective_at` (seven days after `propose_treasury_update`) |

## Milestone States

Pending → Delivered → Released

↓

Disputed → Released (arbiter favors freelancer)

→ Refunded (arbiter favors client)

The full state machine, including every entry point, its required signers and the escrow-level locks, is specified in [`contracts/milestone-escrow/SPEC.md`](contracts/milestone-escrow/SPEC.md).

## Security

Roles, trust assumptions, admin powers and known risks are described in [`THREAT_MODEL.md`](THREAT_MODEL.md).

## Releases and upgrades

Maintainers should follow [`RELEASING.md`](RELEASING.md) to tag a release and
publish both TypeScript binding packages. For an on-chain escrow code upgrade,
storage migration, and rollback limitations, use the
[upgrade runbook](docs/runbooks/upgrade.md).

## Prerequisites

- https://rustup.rs/ (the toolchain is pinned to 1.96.0 by `rust-toolchain.toml`)
- https://developers.stellar.org/docs/smart-contracts/getting-started/setup (stellar-cli 30.0.1)
- wasm32 target: `rustup target add wasm32v1-none`
- Docker, for reproducible builds

## Build

For development, from the repository root:

```bash
stellar contract build --manifest-path contracts/milestone-escrow/Cargo.toml
```

Anything that will be deployed must come from the reproducible build instead:

```bash
scripts/build-reproducible.sh
```

It compiles a clean export of `HEAD` (or of the commit given as an argument)
inside a pinned container (`build/reproducible.Dockerfile`: Rust 1.96.0 by image
digest, stellar-cli 30.0.1 by release checksum, linux/amd64) and writes both
`dist/milestone_escrow.wasm` and `dist/escrow_factory.wasm`, a `.sha256` file
for each, and `dist/build-info.json`. That file records `source_commit`,
`wasm_sha256`, `factory_wasm`, `factory_sha256` and the pinned tool versions;
older readers can keep using the original `wasm`/`wasm_sha256` keys. The same
commit gives the same hashes on any machine. CI runs the same script on every
commit and publishes both hashes in the job summary and both wasm files as
artifacts.

`scripts/build-reproducible.sh --check-testdata` additionally rebuilds the
committed upgrade-test fixture `contracts/milestone-escrow/testdata/escrow_v2.wasm`
from the commit that last updated that fixture and `cmp`s it against the
committed binary. CI runs this check so the fixture stays reproducible without
being silently invalidated by unrelated escrow changes.

### TypeScript bindings

CI also generates typed TypeScript bindings from the built wasm on every main
build (artifact `milestone-escrow-bindings-ts-<sha>`) and publishes them as the
versioned GitHub Package `@goldii-locks/milestone-escrow-bindings` on `v*`
tags, so clients stop hand-encoding ScVals. See
[docs/typescript-bindings.md](docs/typescript-bindings.md).

The `test` job also builds the optimized wasm for **both** contracts, prints
each size and SHA-256, uploads each as an artifact, and fails when it is larger
than its budget. `WASM_BUDGET_BYTES` (escrow) is a measured size plus 5%;
`FACTORY_WASM_BUDGET_BYTES` is 64 KiB, a generous half of the 131,072-byte
network code cap for a contract with no escrow state machine. Both are set in
`.github/workflows/ci.yml`. If a change legitimately needs more room, raise the
relevant budget in the same PR and say why.

## Test

From the repository root:

```bash
cargo test -p milestone-escrow
```

Test files live under `contracts/milestone-escrow/src/tests`. Soroban's
per-test `test_snapshots/` are gitignored; three golden end-to-end snapshots
(fund → deliver → approve, dispute → resolve, cancel → override) are committed
in `contracts/milestone-escrow/golden_snapshots` and CI fails when a run
changes them. After an intended change, rerun
`cargo test golden_snapshot_tests` and commit the updated files.

## Project Status

The contract implementation is complete. Mainnet release gates are tracked in
[MAINNET.md](MAINNET.md). The admin authorization decision and migration plan
are in [ADMIN_MULTISIG_DECISION.md](ADMIN_MULTISIG_DECISION.md). A full
history of behavioural changes is in [CHANGELOG.md](CHANGELOG.md).

## Escrow factory

`contracts/escrow-factory` deploys one escrow per job (issue #666). It is
deployed with `--admin <platform-admin> --wasm_hash <escrow-wasm-hash>`
constructor arguments. Like the escrow, its release wasm is built and hashed by
`scripts/build-reproducible.sh` (issue #941). `FundingMode` and `EscrowSettings`
live in the shared `contracts/escrow-types` crate and are re-exported by both
contracts, so the factory cannot drift from the escrow constructor ABI.

The admin controls which tokens new escrows may use. `allow_token` first proves
the address is a real token contract with a read-only `decimals()` call, so a
pasted account address or a mistyped contract id fails with `InvalidToken` at
the point of the mistake (#1084). `disallow_token` removes a token again;
removing an absent token is a no-op. Token allow/deny changes emit `tokallow`
(the token is in the `TokenAllowedEvent` data, not a topic) and `disallowd`
(the token is the second topic). Existing escrows keep their own token and are
unaffected. The allow-list holds at most `MAX_ALLOWED_TOKENS` (50) tokens, the
same cap as the escrow's whitelist: allowing a 51st token fails with
`TooManyTokens` (error 1009), while re-allowing a token already on the list
still succeeds and emits nothing.

To change the escrow build the factory deploys, the admin calls
`propose_wasm_hash(admin, hash, wasm)`, which uploads and verifies the bytecode
and records a pending change. After `WASM_HASH_DELAY` (seven days), the next
`create_escrow` applies the pending hash and uses it for that deployment.
`cancel_wasm_hash_proposal` withdraws a pending change before it applies, and
`get_pending_wasm_hash` exposes it. Factory error codes start at 1001, as
listed under "Factory error codes" below. See [CHANGELOG.md](CHANGELOG.md) for
behavioural history.

For incident response, `pause` blocks new `create_escrow` calls with
`Error::Paused`; `unpause` re-enables them and `is_paused` reports the current
flag. Only the admin can toggle the switch, and existing escrows keep running.
Changes emit `paused` and `unpaused` events.

`create_escrow(client, freelancer, arbiter, token, auto_release_seconds,
milestone_amounts, milestone_spec_hashes, settings, salt)` needs only the
client's signature. It deploys the escrow with the platform admin as its
admin and emits `created` (topics: `created`, client, freelancer, arbiter) with the
new escrow's address, registry index, token, total amount, milestone count,
auto-release window, settings and the escrow WASM hash. See "Escrow factory
events" in [EVENTS.md](EVENTS.md#escrow-factory-events).
The deployment salt is `sha256(client.to_xdr() || salt)`, so the same `salt`
used by different clients yields different escrow addresses and cannot be
front-run; frontends should call the read-only `escrow_address(client, salt)`
to predict the address.

### Escrow registry

The factory records every escrow it deploys (#934), so a frontend can list a
client's jobs without an indexer (public RPCs keep only about a week of
events, so `created` events cannot be backfilled):

- `escrow_count()` — total number of escrows deployed.
- `escrow_at(index)` — address of the escrow at `index` (`0..escrow_count()`),
  `EscrowNotFound` (1008) outside that range.
- `client_escrows(client)` — the client's most recent escrows, newest last,
  capped at 10 entries; the by-index registry is the authoritative list.
- `freelancer_escrows(freelancer)` — the freelancer's most recent escrows,
  newest last, capped at 10 entries. Allows a freelancer to list their jobs
  without scanning the registry. Note: a client can spam this list (since they
  choose the freelancer address), but the cap prevents unbounded storage growth.
- `arbiter_escrows(arbiter)` — the arbiter's most recent escrows, newest last,
  capped at 10 entries. Allows an arbiter to list their disputes without
  scanning the registry. Note: a client can spam this list (since they choose
  the arbiter address), but the cap prevents unbounded storage growth.

Each creation writes one registry entry and extends its TTL; the `created`
event carries the escrow's index, so an indexer that sees a gap between
consecutive events knows a creation reverted mid-transaction.

### Factory reads

Read-only getters for frontends and deploy scripts. None needs a signature.

- `get_admin() -> Address` — the platform admin, which is also the admin of
  every escrow the factory deploys. `NotInitialized` (1001) if the constructor
  has not run.
- `get_wasm_hash() -> BytesN<32>` — the escrow WASM hash stored as active.
  A proposal from `propose_wasm_hash` is promoted to active by the first
  `create_escrow` after `WASM_HASH_DELAY` has passed, so until then this still
  returns the previous hash; `get_pending_wasm_hash` shows the proposal.
  `NotInitialized` (1001) if the constructor has not run.
- `get_allowed_tokens() -> Vec<Address>` — the token contracts new escrows may
  use, as managed by `allow_token` and `disallow_token`. `NotInitialized`
  (1001) if the constructor has not run.
- `is_token_allowed(token) -> bool` — check whether a specific token is allowed
  without fetching the entire allow-list. Returns `true` if the token is on the
  allow-list, `false` otherwise (including when the factory is not initialized).
  Reuses the same membership test that `create_escrow` performs internally.


### Factory error codes

The factory's error codes start at 1001 (#1082), while the escrow's stay
below 1000, so a bare `Error(Contract, #)` identifies which contract failed.
The factory's codes:

| Code | Error | Meaning |
|---|---|---|
| 1001 | `NotInitialized` | A required constructor value is missing |
| 1002 | `AlreadyInitialized` | Reserved; the constructor is the only initialiser |
| 1003 | `Unauthorized` | Caller is not the platform admin |
| 1004 | `TokenNotAllowed` | Token is not on the factory allowlist |
| 1005 | `InvalidAmount` | Milestone amounts empty or total overflows |
| 1006 | `InvalidDisputeTimeout` | `dispute_timeout_seconds` outside 1-180 days |
| 1007 | `InvalidToken` | `allow_token` address is not a token contract |
| 1008 | `EscrowNotFound` | `escrow_at` index outside `0..escrow_count()` |
| 1009 | `TooManyTokens` | `allow_token` would grow the allow-list past `MAX_ALLOWED_TOKENS` (50) |
| 1010 | `ArithmeticOverflow` | An arithmetic operation overflowed |
| 1011 | `NoPendingWasmHash` | `cancel_wasm_hash_proposal` or `get_pending_wasm_hash` found no pending proposal |
| 1012 | `InvalidWasmHash` | `propose_wasm_hash` hash does not match the uploaded bytecode |
| 1013 | `Paused` | `create_escrow` was called while the factory is paused |


## Deploy (Testnet)

### Escrow factory (what the app uses)

The app creates one escrow contract per job through `escrow-factory`'s
`create_escrow`. `scripts/deploy-factory-testnet.sh` builds both the escrow and
factory wasms reproducibly, uploads the escrow wasm, deploys the factory from
`dist/escrow_factory.wasm` with the platform admin and that escrow wasm hash,
allows each token for new escrows, and appends the deployment to
`deployments/testnet-factory.json`. The record includes `contract_id`,
`wasm_sha256` (the factory wasm), `factory_sha256`, `source_commit`, the full
`build` object from `dist/build-info.json` and `allowed_tokens`, so the factory
is verifiable in the same way as the escrow:

```bash
export SOURCE_ACCOUNT=testnet-deployer    # pays for the deployment
export ADMIN_ADDRESS=G...                 # platform admin; admin of every escrow
export ADMIN_SOURCE=platform-admin        # stellar-cli key for ADMIN_ADDRESS
export ALLOWED_TOKENS=C...,C...           # token contracts new escrows may use
scripts/deploy-factory-testnet.sh
```

Then set the factory ID as the `FACTORY_CONTRACT_ID` repository variable in
escrow-frontend and as `FACTORY_CONTRACT_ID` in escrow-backend's
`backend.env`, and redeploy both. The script stops before uploading if the
escrow wasm is over the network's 131,072-byte contract size limit.

### A single escrow

`scripts/deploy-testnet.sh` builds the reproducible wasm, uploads it, deploys
with constructor arguments from environment variables, and appends
`{date, network, wasm_hash, contract_id, admin, wasm_sha256, source_commit,
build}` to `deployments/testnet.json` (issues #745 and #942). The last three
fields come from `dist/build-info.json`, so a later reader can tie the
installed code back to a reviewed commit:

```bash
export SOURCE_ACCOUNT=testnet-deployer
export ADMIN_ADDRESS=G...
export CLIENT_ADDRESS=G...
export FREELANCER_ADDRESS=G...
export ARBITER_ADDRESS=G...
export TOKEN_ADDRESS=C...
export AUTO_RELEASE_SECONDS=2592000
export MILESTONE_AMOUNTS='["10000000"]'
export MILESTONE_SPEC_HASHES='["0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"]'
# Optional: FUNDING_MODE (Upfront), DISPUTE_TIMEOUT_SECONDS (2592000), ARBITER_FEE_BPS (0)
scripts/deploy-testnet.sh
```

The equivalent manual deploy:

```bash
scripts/build-reproducible.sh
stellar contract deploy \
  --wasm dist/milestone_escrow.wasm \
  --network testnet \
  --source <your-account> \
  -- \
  --admin <admin-address> \
  --client <client-address> \
  --freelancer <freelancer-address> \
  --arbiter <arbiter-address> \
  --token <token-address> \
  --auto_release_seconds 604800 \
  --milestone_amounts '["1000000"]' \
  --milestone_spec_hashes '["0000000000000000000000000000000000000000000000000000000000000000"]' \
  --settings '{"funding_mode":"Upfront","dispute_timeout_seconds":2592000,"arbiter_fee_bps":0}'
```

The script records `source_commit` and `wasm_sha256` from
`dist/build-info.json` with the deployment; for a manual deploy, record them
yourself along with the hash in `CHANGELOG.md`. No deployment was performed as
part of issue #942 — a maintainer with funded testnet keys must run one of
these scripts before any new record exists.

### Upgrading a deployment: upgrade, then migrate

Upgrading is always two admin calls, in this order:

1. `upgrade(admin, new_wasm_hash)` installs the new code.
2. `migrate(admin)` rewrites stored entries into the layout the new code
   expects and records it.

The contract stores the layout version it was written with
(`schema_version()`), and the code declares the version it expects
(`SCHEMA_VERSION`). Between the two calls they differ, and every
state-changing endpoint returns `MigrationRequired` (error 51), so nothing
can write an entry in the old shape or act on one misread. Getters, `upgrade`
itself and the pause/unpause controls keep working, so an incident in that
window can still be contained. Once `migrate` succeeds (it emits `migrate`
with a `MigratedEvent`) normal operation resumes. Calling `migrate` again
returns `AlreadyMigrated` (error 52). Deployments created before the marker
existed are treated as schema 1.

Schema 2 adds `spec_hash` to every stored `Milestone` (#767; old milestones
get a zero hash) and moves the whitelist, multisig, yield and fee
configuration out of instance storage (#772). Schema 3 added
`Milestone::deliverable`. Schema 4 adds `DisputeInfo::raised_by` (#997); open
disputes are stamped with the job's client because their raiser was never
stored. A release that changes a stored type must bump `SCHEMA_VERSION` and add
the step to `migrate`.

## Verifying the deployed contract

Both the escrow and the factory are verifiable this way:

1. Read the installed wasm hash:

   ```bash
   stellar contract fetch --id <contract-id> --network testnet --out-file deployed.wasm
   sha256sum deployed.wasm
   ```

   (`stellar contract info` and the explorer show the same hash.)
2. Look up `source_commit` for that contract in `deployments/<network>.json`
   (`testnet.json` for the escrow, `testnet-factory.json` for the factory).
3. Rebuild that commit and compare the matching hash:

   ```bash
   scripts/build-reproducible.sh <source_commit>
   cat dist/milestone_escrow.wasm.sha256   # escrow deployments
   cat dist/escrow_factory.wasm.sha256     # factory deployments
   ```

The two hashes must be identical. If they differ, the deployed code is not the
reviewed source at that commit. The current testnet escrow record predates
reproducible builds, so it has no `source_commit` to rebuild; it must be
upgraded or redeployed from a reproducible build before it can be verified.

## License

MIT

## Deployed Contract

| Network | Contract | Contract ID | wasm sha256 | source_commit / build |
|---|---|---|---|---|
| Testnet | milestone escrow | `CARZQMYKDGA4TTIE2XBDJ42EX27VYLLJGGG4WGUIXXWIVHPDTX3UCLJA` | `67d0eb543aaa9ca99c1b23ba18a3f4713c899eba574bbef96540f2540b8b2f0e` | unknown (`null`) — predates reproducible builds |
| Testnet | escrow factory | not yet published | unknown | unknown until a maintainer redeploys |

Deployment records are in [`deployments/`](deployments/). The current escrow
record predates reproducible builds (#773): `source_commit` and `build` are
`null` and cannot be reconstructed from the installed hash. There is no factory
record yet, so its `contract_id`, `wasm_sha256`, `source_commit`, `build` and
`allowed_tokens` are all unknown until a maintainer with funded testnet keys
runs `scripts/deploy-factory-testnet.sh` and commits the resulting
`deployments/testnet-factory.json`. Do not infer any of these fields from CI
artifacts — they only describe wasm that has not been deployed.

Explorer: `https://stellar.expert/explorer/testnet/contract/CARZQMYKDGA4TTIE2XBDJ42EX27VYLLJGGG4WGUIXXWIVHPDTX3UCLJA`
 
## Companion Repositories

- Frontend: [escrow-frontend](https://github.com/Goldii-locks/escrow-frontend) — Next.js and Tailwind web client.
- Backend: [escrow-backend](https://github.com/Goldii-locks/escrow-backend) — Express and TypeScript event indexer and transaction service.
