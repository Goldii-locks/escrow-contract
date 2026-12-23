# Justfile for milestone-escrow contract
# Install `just` from https://github.com/casey/just or `cargo install just`.
# Run `just --list` to see all available recipes.

# Default: list available recipes with their descriptions
default:
    @just --list

# ---------------------------------------------------------------------------
# fmt – format all Rust source code
# ---------------------------------------------------------------------------

# Format the milestone-escrow and escrow-factory crates
fmt:
    cargo fmt --manifest-path contracts/milestone-escrow/Cargo.toml
    cargo fmt --manifest-path contracts/escrow-factory/Cargo.toml

# ---------------------------------------------------------------------------
# lint – run all static-analysis checks (fmt --check + clippy + rustdoc)
# ---------------------------------------------------------------------------

# Check formatting, clippy warnings and rustdoc for both crates
lint:
    cargo fmt --manifest-path contracts/milestone-escrow/Cargo.toml --check
    cargo clippy --manifest-path contracts/milestone-escrow/Cargo.toml --all-targets -- -D warnings
    RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --manifest-path contracts/milestone-escrow/Cargo.toml
    cargo fmt --manifest-path contracts/escrow-factory/Cargo.toml --check
    cargo clippy --manifest-path contracts/escrow-factory/Cargo.toml --all-targets -- -D warnings
    RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --manifest-path contracts/escrow-factory/Cargo.toml

# ---------------------------------------------------------------------------
# test – run the full test suite for both crates
# ---------------------------------------------------------------------------

# Run all tests (milestone-escrow and escrow-factory)
test:
    cargo test --manifest-path contracts/milestone-escrow/Cargo.toml
    cargo test --manifest-path contracts/escrow-factory/Cargo.toml

# ---------------------------------------------------------------------------
# snapshots – verify golden snapshots are unchanged after a test run
# ---------------------------------------------------------------------------

# Run tests and confirm no golden snapshot changed
snapshots:
    cargo test --manifest-path contracts/milestone-escrow/Cargo.toml
    git add -N contracts/milestone-escrow/golden_snapshots
    git diff --exit-code --stat -- contracts/milestone-escrow/golden_snapshots

# ---------------------------------------------------------------------------
# ci – run the same pre-wasm checks as the CI `test` job (ci.yml:48-64)
#
# Steps, in order:
#   1. check-orphan-snapshots.py    – no stale golden snapshots
#   2. check-orphan-test-modules.py – no unreferenced .rs test files
#   3. check-documented-functions.py – every public function is in markdown
#   4. check-toolchain-versions.py  – pinned versions consistent
#   5. fmt --check (milestone-escrow)
#   6. clippy -D warnings (milestone-escrow)
#   7. rustdoc -D warnings (milestone-escrow)
#   8. rustdoc -D warnings (escrow-factory)
#   9. cost_tests::main_entrypoint_cost_baselines
#  10. cargo test (milestone-escrow)
#  11. golden snapshots unchanged
#  12. fmt --check (escrow-factory)
#  13. clippy -D warnings (escrow-factory)
#  14. cargo test (escrow-factory)
# ---------------------------------------------------------------------------

# Run every pre-wasm check that CI runs before the WASM build steps
ci:
    python3 scripts/check-orphan-snapshots.py
    python3 scripts/check-orphan-test-modules.py
    python3 scripts/check-documented-functions.py
    python3 scripts/check-toolchain-versions.py
    cargo fmt --manifest-path contracts/milestone-escrow/Cargo.toml --check
    cargo clippy --manifest-path contracts/milestone-escrow/Cargo.toml --all-targets -- -D warnings
    RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --manifest-path contracts/milestone-escrow/Cargo.toml
    RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --manifest-path contracts/escrow-factory/Cargo.toml
    cargo test --manifest-path contracts/milestone-escrow/Cargo.toml cost_tests::main_entrypoint_cost_baselines -- --nocapture
    cargo test --manifest-path contracts/milestone-escrow/Cargo.toml
    git add -N contracts/milestone-escrow/golden_snapshots
    git diff --exit-code --stat -- contracts/milestone-escrow/golden_snapshots
    cargo fmt --manifest-path contracts/escrow-factory/Cargo.toml --check
    cargo clippy --manifest-path contracts/escrow-factory/Cargo.toml --all-targets -- -D warnings
    cargo test --manifest-path contracts/escrow-factory/Cargo.toml

# ---------------------------------------------------------------------------
# build – compile both contracts to WASM using stellar contract build
# ---------------------------------------------------------------------------

# Build optimised WASM for both contracts
build:
    stellar contract build --manifest-path contracts/milestone-escrow/Cargo.toml --optimize --out-dir dist/optimized
    stellar contract build --manifest-path contracts/escrow-factory/Cargo.toml --optimize --out-dir dist/optimized-factory

# ---------------------------------------------------------------------------
# deploy-testnet – build reproducibly and deploy the escrow to Stellar testnet
#
# Required environment variables (see scripts/deploy-testnet.sh for details):
#   SOURCE_ACCOUNT, ADMIN_ADDRESS, CLIENT_ADDRESS, FREELANCER_ADDRESS,
#   ARBITER_ADDRESS, TOKEN_ADDRESS, AUTO_RELEASE_SECONDS,
#   MILESTONE_AMOUNTS, MILESTONE_SPEC_HASHES
# Optional:
#   FUNDING_MODE (default Upfront), DISPUTE_TIMEOUT_SECONDS (default 2592000),
#   ARBITER_FEE_BPS (default 0)
# ---------------------------------------------------------------------------

# Build reproducibly and deploy the milestone escrow to Stellar testnet
deploy-testnet:
    bash scripts/deploy-testnet.sh
