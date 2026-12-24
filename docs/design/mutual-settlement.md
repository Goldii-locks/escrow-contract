# Design: mutual settlement of a delivered milestone (#1205)

**Status:** Proposed. Records the decisions asked for in #1205; implementation
is a follow-up issue.

## Problem

When a delivered milestone is only partly acceptable, the parties can:

- approve it in full;
- approve part with `approve_partial` (the milestone becomes
  `PartiallyReleased`, and the rest still has to be approved or disputed);
- dispute it and wait for the arbiter.

They cannot agree "pay 70 %, refund 30 %" without the arbiter.
`reduce_milestone` refunds the difference, but only for `Pending` milestones,
because a `Delivered` milestone has work behind it.

## Proposed entry point

```rust
pub fn settle_milestone(
    env: Env,
    client: Address,
    freelancer: Address,
    milestone_index: u32,
    freelancer_amount: i128,
) -> Result<(), Error>
```

- **Authorization:** `client.require_auth()` and `freelancer.require_auth()`
  in one transaction, matching `reduce_milestone` and `replace_arbiter`. Both
  addresses must equal the stored parties (`Unauthorized` otherwise).
- **Guards:** the same ones as `approve_partial`:
  - `ensure_migrated` and `ensure_not_paused`;
  - the cancel lock;
  - `require_escrow_has_funding` and `require_milestone_is_funded`;
  - `InvalidMilestone` when the index is out of range.
- **Allowed source status:** only `Delivered` and `PartiallyReleased`.
  - `Pending` is refused: use `reduce_milestone`.
  - `Disputed` is refused (`DisputePending`): the arbiter already holds the
    milestone. The parties can still settle by letting the arbiter apply the
    agreed ratio with `apply_dispute_arbitration_split`.
  - Terminal statuses are refused.
- **Amount:** let `remaining = amount - released_amount`.
  `0 <= freelancer_amount <= remaining`; anything else is `InvalidAmount`.
- **Balance check:** `available_balance >= remaining` (`InsufficientBalance`),
  as in the dispute paths, so neither leg is capped.

## Decision 1: reuse existing statuses, add no new variant

The contract already has a terminal status that means "the remaining balance
was divided between the parties": `Split`. SPEC.md describes it as "settled by
an arbiter-directed split". With this change, the description becomes
"settled by a split (arbiter-directed or mutual)".

The final status follows the rule `apply_dispute_arbitration_split` uses:

| Outcome | Status | Reputation |
|---|---|---|
| `freelancer_amount == remaining` | `Released` | both parties +1 (same as a full approval) |
| `freelancer_amount == 0` | `Refunded` | unchanged |
| otherwise | `Split` | unchanged (same as an arbitration split) |

Consequences:

- `MilestoneStatus` is unchanged, so:
  - the stored `#[contracttype]` enum and the wire format are unchanged;
  - there is no `SCHEMA_VERSION` bump;
  - after a rollback, an older WASM can still decode every milestone.
- The other components already handle these statuses:
  - `is_terminal_status` and `outstanding_escrow_obligations` already treat
    `Split` as terminal;
  - the backend and frontend already handle all three statuses, because the
    existing approve and dispute paths produce them;
  - the golden snapshots of existing flows do not change.
- Indexers tell a mutual split from an arbiter split by the event, not the
  status (see Decision 4).

A new `Settled` variant was considered and rejected. It would give a
distinct status label, but it would:

- change a stored enum;
- break rollback decoding of any milestone that reached it;
- require updating `migrate_tests.rs` and `upgrade_wasm_tests.rs`, the
  backend's `TERMINAL_JOB_EVENT_TYPES`, the frontend labels and the golden
  snapshots.

The event gives the same information without any of that.

## Decision 2: fees

| Fee | Applies? | Why |
|---|---|---|
| Platform (treasury) fee | **Yes**, on `freelancer_amount` only, through `pay_freelancer_with_fee` | Every freelancer payout path charges it: `approve_partial`, `approve_milestone`, `resolve_dispute` and the arbitration split. If settlement skipped it, a 99 %/1 % settlement would become a fee bypass. |
| Arbiter fee | **No** | The arbiter fee pays for arbitration (`arbiter_fee_for` runs only in the dispute paths). A mutual settlement involves no arbiter. |
| Client fee share | Unchanged | The refund leg goes to the client through `pay_or_credit`, as in `reduce_milestone` and the dispute refund. |

The treasury fee is computed with the same rounding as
`calculate_platform_fee_split` (`treasury_fee_for`). The settlement therefore
charges exactly what `approve_partial(freelancer_amount)` would, and the client
receives `remaining - freelancer_amount` with no deduction.

## Decision 3: conservation argument

Write `R = remaining = amount - released_amount` at the time of the call and
`f = freelancer_amount`. The call:

1. pays `f` gross through `pay_freelancer_with_fee`: `f - fee` goes to the
   freelancer and `fee` to the treasury;
2. pays `R - f` to the client;
3. sets `released_amount += f` and stores the terminal status.

Tokens leaving the escrow: `(f - fee) + fee + (R - f) = R`. The milestone's
whole outstanding balance leaves the escrow and nothing more. Because the
status is terminal, `outstanding_escrow_obligations` stops counting the
milestone, and its obligation falls by exactly `R`. Therefore
`balance(escrow) - outstanding_obligations` is unchanged by the call.

`total_amount == Σ milestone.amount` holds trivially, because neither side
changes. That differs from `reduce_milestone`, which lowers both. A settled
milestone keeps its `amount`. Its refunded part is `amount - released_amount`,
which is how the `Split` and `Refunded` paths already record it, so the
per-milestone tracker in `conservation_proptests.rs` can model settlement as
"release `f`, refund `R - f`".

With `pay_or_credit`, a payout to a blocked recipient becomes a credit in
`TotalOwed` instead of a transfer. The sum above still holds, because the
credit stays in the escrow and is counted by `available_balance`'s
`TotalOwed` deduction, as in every other payout path.

To extend the property tests, add an operation to the `Operation` enum in
`conservation_proptests.rs`:

```rust
Settle { milestone_idx: u32, freelancer_bps: u32, wrong_caller: bool }
```

`execute_operation` derives `f = remaining * freelancer_bps / 10_000`. The
success branch then asserts:

- `delta_freelancer + delta_admin(treasury) == f`;
- `delta_client == R - f`;
- the escrow balance falls by `R`;
- the terminal status matches the table in Decision 1.

On failure, the existing assertion that balances are unchanged covers the
operation.

## Decision 4: event

The topic is `settle` (one `symbol_short!`), with the client as the second
topic, matching `approve`:

```rust
pub struct MilestoneSettledEvent {
    pub milestone_index: u32,
    pub freelancer_amount: i128, // gross, before the treasury fee
    pub client_refund: i128,
    pub status: MilestoneStatus, // Released, Refunded or Split
}
```

The fee leg is already published as `pf_charge` by `pay_freelancer_with_fee`.
Add the topic to EVENTS.md, which `event_docs_sync_tests` enforces.

## Other questions from the issue

- **Does a pending dispute block settlement?** Yes, with `DisputePending`;
  see the guards above. This keeps a single party (the arbiter) in charge of a
  frozen milestone.
- **Time extensions:** call `clear_time_ext`, as every terminal transition
  does.
- **Cost:** settlement makes the same writes as an arbitration split: one
  milestone write, plus two reputation writes on the `Released` outcome. Give
  the new entry point its own budget row in `cost_tests.rs`.

## Implementation checklist (follow-up issue)

- [ ] `settle_milestone` with the guards and outcomes above.
- [ ] `MilestoneSettledEvent` and its EVENTS.md row.
- [ ] The SPEC.md status table (`Split` wording), the transition table and a
      README function row.
- [ ] Unit tests for each outcome, each guard, auth from both parties and the
      fee amounts. Assert that the fee equals what `approve_partial` would
      charge.
- [ ] A `Settle` operation in `conservation_proptests.rs`.
- [ ] A `cost_tests.rs` budget row.
- [ ] Frontend and backend: no status changes. Add the `settle` event to the
      indexer.
