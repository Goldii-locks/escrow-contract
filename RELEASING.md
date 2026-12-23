# Releasing

This procedure covers the first and subsequent `v*` releases. Mainnet launch
gates are tracked separately in [MAINNET.md](MAINNET.md); this document does
not replace them. Creating and pushing a release tag is a maintainer action.

1. **Freeze the source.** Merge the intended release changes to `main`, stop
   release-affecting merges, and record the exact commit SHA.
2. **Build and verify the WASM.** Run
   `scripts/build-reproducible.sh <commit-sha>`. Keep
   `dist/build-info.json`, `dist/milestone_escrow.wasm.sha256`, and
   `dist/escrow_factory.wasm.sha256`. Compare both hashes with the
   `reproducible-wasm` job summary for the same commit; do not release if they
   differ.
3. **Record the build.** Update [CHANGELOG.md](CHANGELOG.md) with the source
   commit and escrow WASM SHA-256. Update the relevant
   [`deployments/*.json`](deployments/) records with the released WASM hash,
   source commit, and build information where applicable. Verify that the
   deployment records refer to the same bytes and commit.
4. **Create and push the tag.** After the release commit containing those
   records is on `main`, create and push `vX.Y.Z` at that commit. The
   `typescript-bindings` and `publish-bindings` jobs use the tag version for
   both `@goldii-locks/milestone-escrow-bindings` and
   `@goldii-locks/escrow-factory-bindings`.
5. **Verify CI publication.** Confirm the tag workflow's
   `typescript-bindings`, `publish-bindings`, and `reproducible-wasm` jobs are
   green. Confirm the summary's escrow and factory hashes match the
   corresponding `deployments` records.
6. **Verify the packages.** Confirm both
   `@goldii-locks/milestone-escrow-bindings@X.Y.Z` and
   `@goldii-locks/escrow-factory-bindings@X.Y.Z` are visible in GitHub
   Packages. Install them from a clean consumer checkout using the GitHub
   Packages configuration in [docs/typescript-bindings.md](docs/typescript-bindings.md),
   then verify the generated clients include the escrow and factory methods
   expected by that release.

Record the tag, commit, two WASM hashes, workflow run, package versions, and
verification evidence in the release record. Do not rebuild or substitute
WASM after the hashes have been reviewed.
