# Escrow upgrade and migration runbook

`upgrade` replaces the contract code immediately; it has no delay. If the new
code expects a newer storage schema, state-changing calls return
`MigrationRequired` until `migrate` completes. Only the `Upgrader` role may
call either method. Upgrade and migration are allowed while paused.

Use the reviewed commit and network throughout. Replace `CONTRACT_ID`,
`UPGRADER`, and `NETWORK` (`testnet` or `mainnet`) with the deployed escrow,
the identity holding the `Upgrader` role, and the intended network. Keep the
contract paused during an incident or whenever settlement should be stopped.

## Ordered procedure

1. **Build reproducibly.**

   ```sh
   scripts/build-reproducible.sh <commit-sha>
   ```

   Use `dist/milestone_escrow.wasm`. Compare the first field in
   `dist/milestone_escrow.wasm.sha256` with the escrow hash in the
   `reproducible-wasm` CI job summary for the same commit. Stop if they differ.

2. **Upload the exact reviewed artifact.**

   ```sh
   stellar contract upload --wasm dist/milestone_escrow.wasm --source UPGRADER --network NETWORK
   ```

   Save the returned WASM hash as `NEW_WASM_HASH` and confirm it is the hash
   from the reproducible build.

3. **Install the code.**

   ```sh
   stellar contract invoke --id CONTRACT_ID --source UPGRADER --network NETWORK -- upgrade --admin UPGRADER --new_wasm_hash NEW_WASM_HASH
   ```

   The installed code changes in this call. Verify the current executable hash
   with:

   ```sh
   stellar contract info --id CONTRACT_ID --network NETWORK
   ```

   Confirm its WASM hash equals `NEW_WASM_HASH`. Also read the contract's
   reported code and storage versions:

   ```sh
   stellar contract invoke --id CONTRACT_ID --source UPGRADER --network NETWORK -- version
   stellar contract invoke --id CONTRACT_ID --source UPGRADER --network NETWORK -- schema_version
   ```

   `version` identifies the installed contract code. Before migration,
   `schema_version` may still report the old schema.

4. **Migrate storage.**

   ```sh
   stellar contract invoke --id CONTRACT_ID --source UPGRADER --network NETWORK -- migrate --admin UPGRADER
   ```

   The call returns the target schema version. Verify it afterward:

   ```sh
   stellar contract invoke --id CONTRACT_ID --source UPGRADER --network NETWORK -- schema_version
   ```

   It must match the new code's `SCHEMA_VERSION`. Read `version` again and
   confirm it matches the intended release. Exercise read-only state checks
   and, once approved, a representative write. If a write returns
   `MigrationRequired`, stop and investigate rather than resume operations.
   `AlreadyMigrated` means the storage is already at the code's schema version;
   do not treat it as a migration failure.

5. **Record and resume.** Record the source commit, verified local and
   on-chain WASM hashes, code version, schema version, transaction hashes, and
   operator. Resume settlement only after the checks pass and the incident
   owner approves.

## Rollback

To restore the previous code, rebuild its recorded source commit with
`scripts/build-reproducible.sh <previous-commit>` (or use the preserved,
previously verified artifact). Verify the returned upload hash against the
recorded previous hash, then call `upgrade` again with that hash:

```sh
stellar contract upload --wasm dist/milestone_escrow.wasm --source UPGRADER --network NETWORK
stellar contract invoke --id CONTRACT_ID --source UPGRADER --network NETWORK -- upgrade --admin UPGRADER --new_wasm_hash PREVIOUS_WASM_HASH
```

Verify the executable hash with `stellar contract info` and check `version`
and `schema_version` as above. This rolls back code only. `migrate` is
forward-only: it does not restore the old storage layout or undo data already
rewritten. Do not assume the previous code can read migrated storage; a
rollback after migration may require a separately designed and tested
forward-compatible fix or a new migration. Rehearse this exact path on a
scratch testnet escrow before relying on it.

## Evidence and limits

The relevant behavior is covered by
[`upgrade_wasm_tests.rs`](../../contracts/milestone-escrow/src/tests/upgrade_wasm_tests.rs)
and the upgrade-then-migrate behavior by
[`migrate_tests.rs`](../../contracts/milestone-escrow/src/tests/migrate_tests.rs).
`upgrade_wasm_tests.rs` checks code replacement, version bumping, state
preservation, and incompatible layouts; `migrate_tests.rs` checks the
`MigrationRequired` guard and migration effects.

These are contract test-host tests, not an end-to-end operational rehearsal.
The test suite does not establish that a real network upload, identity
configuration, RPC, and rollback procedure will succeed. Rehearse the full
ordered procedure on testnet with
`contracts/milestone-escrow/testdata/escrow_v2.wasm` and record each command's
output before using it on mainnet.
