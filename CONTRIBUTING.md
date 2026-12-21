# Contributing to Milestone Escrow Contract

Thank you for your interest in contributing! This document outlines the process for making contributions.

## Getting Started

1. Fork the repository on GitHub
2. Clone your forked repo locally
3. Install [just](https://github.com/casey/just): `cargo install just`
4. Verify your setup passes all the same checks CI runs: `just ci`

## Making Changes

1. Create a new branch for your feature/fix: `git checkout -b my-feature`
2. Make your changes to the codebase
3. Write tests for new functionality (if applicable)
4. Run `just ci` — this executes every pre-wasm check CI performs, in the same order
5. If your change adds, removes or alters a state transition, its required signers, its token movements or its event, update [`contracts/milestone-escrow/SPEC.md`](contracts/milestone-escrow/SPEC.md) in the same PR

See `just --list` for all available recipes (`fmt`, `lint`, `test`, `ci`,
`build`, `snapshots`, `deploy-testnet`).

## Code Style

Follow Rust's standard code style and use `just fmt` before committing:
```bash
just fmt
```

## Test coverage

Run coverage locally with `cargo llvm-cov --manifest-path contracts/milestone-escrow/Cargo.toml --lcov --output-path lcov.info` (install once with `cargo install cargo-llvm-cov` and `rustup component add llvm-tools-preview`).

## End-to-end tests

Unit tests run against the Soroban test host (`cargo test`). For a full
integration check, `scripts/e2e.sh` builds the contract, deploys it to a
throwaway local Stellar network (Docker required) and exercises the funded →
delivered → dispute → refund lifecycle:

```bash
bash scripts/e2e.sh
```

It requires `cargo`, `docker`, and the `stellar` CLI. The same script runs
nightly (and on demand) via the `E2E` GitHub Actions workflow.

## Documentation requirements

Three references are checked in CI and must stay in sync with the contract:

- `SPEC.md` describes milestone states and dispute semantics.
- `EVENTS.md` lists every emitted event topic; the `event_docs_sync_tests`
  module fails if a `symbol_short!` topic is added without a matching row.
- `CHANGELOG.md` records released versions, deployed WASM hashes, and user-visible
  ABI changes. Any PR that adds, removes, or alters user-visible ABI or contract
  behavior must update `CHANGELOG.md` in the same PR.

For release steps, see [`RELEASING.md`](RELEASING.md). For an on-chain code
upgrade and storage migration, see
[`docs/runbooks/upgrade.md`](docs/runbooks/upgrade.md).

## Submitting Changes

1. Commit your changes with a clear, descriptive message: `git commit -m "feat: add XYZ functionality"`
2. Push your branch to your fork: `git push origin my-feature`
3. Open a pull request (PR) on the main repository
4. Your PR will be reviewed and merged after approval

## Reporting Issues

If you find a bug or have a feature request, please open an issue on GitHub with clear details:
- Steps to reproduce the problem (if bug)
- Expected behavior
- Actual behavior
- System information (Rust version, OS, etc.)

## Code of Conduct

We expect all contributors to be respectful and inclusive in their interactions.


## Toolchain Bumps

The pinned Rust and `stellar-cli` versions are checked by `scripts/check-toolchain-versions.py` in CI. Any toolchain bump must update all of:
- `rust-toolchain.toml`
- `.github/workflows/ci.yml`
- `.github/workflows/e2e.yml`
- `build/reproducible.Dockerfile` (including image digest / `STELLAR_CLI_SHA256`)
- `README.md`
