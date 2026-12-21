# Pause and unpause runbook

This runbook covers every pause path in the milestone escrow contract and the
cancel lock. Use it during an incident to pick the right call for who paused
the escrow and who is allowed to lift it.

## Decision table

| Who paused it | Flags set | Who can lift it | Lift calls |
|---|---|---|---|
| Client and freelancer together (`emergency_pause`) | `Ep = true`, `EpParty = true` | Both parties together, or the admin | `emergency_unpause_parties` (parties) or `emergency_unpause` (admin) |
| Admin (`admin_pause_escrow`) | `Paused = true` | Admin only | `admin_resume_escrow` or `emergency_unpause` |
| Admin (`emergency_pause_admin_override`) | `Paused = true` | Admin only | `admin_resume_escrow` or `emergency_unpause` |
| Both parties approved cancellation (`cancel_escrow` twice) | `CancelLock = true` | Settled by `cancel_release` / `cancel_refund`, or admin override | `cancel_release` / `cancel_refund` (parties/admin as allowed) |

Rules that match the code:

- `emergency_unpause_parties` can only clear a pause where `EpParty = true`. It
  cannot clear an admin pause (`Paused = true` with `EpParty = false`); that
  call returns `Unauthorized`.
- `emergency_unpause` (admin) clears every pause flag: `Ep`, `EpParty` and
  `Paused`.
- `admin_resume_escrow` clears only `Paused`.
- A party unpause can never clear an admin pause.
- `upgrade` and `migrate` stay callable while paused.

## What each pause blocks and allows

- `Ep` / `Paused` (via `ensure_not_paused` / `assert_not_paused`): blocks all
  user-facing settlement paths, including fund, deliver, approve, refund,
  dispute and cancel initiation.
- `CancelLock`: blocks the same user-facing paths through `ensure_not_paused`
  until the cancellation is settled.
- Allowed while paused: read calls (`is_emergency_paused`, `get_escrow_state`,
  getters), `upgrade`, `migrate`, and the pause/unpause calls listed above.

## Commands

Replace `CONTRACT_ID`, `NETWORK` (e.g. `testnet`), `ADMIN`, `CLIENT`,
`FREELANCER` and `CALLER` with real values. Use a Stellar identity that holds
the required role.

Admin pause:

```
stellar contract invoke --id CONTRACT_ID --source ADMIN --network NETWORK -- admin_pause_escrow --admin ADMIN
```

Admin resume:

```
stellar contract invoke --id CONTRACT_ID --source ADMIN --network NETWORK -- admin_resume_escrow --admin ADMIN
```

Emergency pause by both parties:

```
stellar contract invoke --id CONTRACT_ID --source CLIENT --network NETWORK -- emergency_pause --client CLIENT --freelancer FREELANCER
```

Emergency unpause by admin (clears any pause):

```
stellar contract invoke --id CONTRACT_ID --source ADMIN --network NETWORK -- emergency_unpause --admin ADMIN
```

Emergency unpause by both parties (only clears a party pause):

```
stellar contract invoke --id CONTRACT_ID --source CLIENT --network NETWORK -- emergency_unpause_parties --client CLIENT --freelancer FREELANCER
```

Admin pause override (deprecated alias, prefer `admin_pause_escrow`):

```
stellar contract invoke --id CONTRACT_ID --source ADMIN --network NETWORK -- emergency_pause_admin_override --admin ADMIN
```

Initiate cancellation (first party):

```
stellar contract invoke --id CONTRACT_ID --source CALLER --network NETWORK -- cancel_escrow --caller CALLER
```

The second party repeats the same `cancel_escrow` call with their own caller
address; once both have approved, `CancelLock` becomes active.

## Confirming state

Emergency pause flag (covers `Ep` and `Paused`):

```
stellar contract invoke --id CONTRACT_ID --source ADMIN --network NETWORK -- is_emergency_paused
```

Full state, including both pause flags and the cancel lock:

```
stellar contract invoke --id CONTRACT_ID --source ADMIN --network NETWORK -- get_escrow_state
```

Read `paused.emergency`, `paused.admin` and `cancel.locked` from the result.