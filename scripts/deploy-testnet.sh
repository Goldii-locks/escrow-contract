#!/usr/bin/env bash
# Build, upload and deploy the milestone escrow on Stellar testnet. The escrow
# is initialised atomically by its constructor (issue #665), and the deployment
# is appended to deployments/testnet.json (issue #745).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

DRY_RUN=0

# Parse command-line options
while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run)
      DRY_RUN=1
      shift
      ;;
    --help)
      cat <<'EOF'
Deploy the milestone escrow contract to Stellar testnet.

Usage: deploy-testnet.sh [--dry-run] [--help]

Options:
  --dry-run   Resolve all configuration, print commands to be run, then exit
              without sending any transactions. Requires no funded account.
  --help      Show this message and exit.

Environment variables (all required unless noted):
  SOURCE_ACCOUNT              Stellar CLI key name paying for deployment
  ADMIN_ADDRESS               Escrow admin Stellar address
  CLIENT_ADDRESS              Client Stellar address
  FREELANCER_ADDRESS          Freelancer Stellar address
  ARBITER_ADDRESS             Arbiter Stellar address
  TOKEN_ADDRESS               Token contract ID
  AUTO_RELEASE_SECONDS        Positive integer auto-release window
  MILESTONE_AMOUNTS           JSON array of positive integer amounts
  MILESTONE_SPEC_HASHES       JSON array of 32-byte hex hashes
  FUNDING_MODE                (Optional, default: "Upfront") Funding mode
  DISPUTE_TIMEOUT_SECONDS     (Optional, default: 2592000) Dispute timeout in seconds
  ARBITER_FEE_BPS             (Optional, default: 0) Arbiter fee in basis points (0-1000)
EOF
      exit 0
      ;;
    *)
      printf 'Unknown option: %s\n' "$1" >&2
      exit 1
      ;;
  esac
done

fail() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }
for tool in docker git stellar python3; do
  command -v "$tool" >/dev/null 2>&1 || fail "required tool '$tool' not found on PATH"
done

: "${SOURCE_ACCOUNT:?Set SOURCE_ACCOUNT to the stellar-cli key name paying for deployment}"
: "${ADMIN_ADDRESS:?Set ADMIN_ADDRESS to the escrow admin Stellar address}"
: "${CLIENT_ADDRESS:?Set CLIENT_ADDRESS}"
: "${FREELANCER_ADDRESS:?Set FREELANCER_ADDRESS}"
: "${ARBITER_ADDRESS:?Set ARBITER_ADDRESS}"
: "${TOKEN_ADDRESS:?Set TOKEN_ADDRESS to the token contract ID}"
: "${AUTO_RELEASE_SECONDS:?Set AUTO_RELEASE_SECONDS to a positive integer}"
: "${MILESTONE_AMOUNTS:?Set MILESTONE_AMOUNTS to a JSON array of positive integer amounts}"
: "${MILESTONE_SPEC_HASHES:?Set MILESTONE_SPEC_HASHES to a JSON array of 32-byte hex hashes}"
FUNDING_MODE="${FUNDING_MODE:-Upfront}"                    # Upfront or PerMilestone
DISPUTE_TIMEOUT_SECONDS="${DISPUTE_TIMEOUT_SECONDS:-2592000}" # 30 days
ARBITER_FEE_BPS="${ARBITER_FEE_BPS:-0}"                     # 0-1000
SETTINGS="{\"funding_mode\":\"${FUNDING_MODE}\",\"dispute_timeout_seconds\":${DISPUTE_TIMEOUT_SECONDS},\"arbiter_fee_bps\":${ARBITER_FEE_BPS}}"

NETWORK=testnet
WASM="$ROOT_DIR/dist/milestone_escrow.wasm"
BUILD_INFO="$ROOT_DIR/dist/build-info.json"
DEPLOYMENTS="$ROOT_DIR/deployments/testnet.json"

if [[ $DRY_RUN -eq 1 ]]; then
  printf 'DRY RUN: Configuration resolved\n'
  printf '  Network: %s\n' "$NETWORK"
  printf '  Source account (key name): %s\n' "$SOURCE_ACCOUNT"
  printf '  WASM path: %s\n' "$WASM"
  if [[ -f "$WASM" ]]; then
    printf '  WASM sha256: %s\n' "$(sha256sum "$WASM" | awk '{print $1}')"
  fi
  printf '  Build info: %s\n' "$BUILD_INFO"
  printf '  Deployments file: %s\n' "$DEPLOYMENTS"
  printf '\nWould execute:\n'
  printf '  stellar contract upload --wasm "%s" --source "%s" --network "%s"\n' "$WASM" "$SOURCE_ACCOUNT" "$NETWORK"
  printf '  stellar contract deploy --wasm-hash <hash> --source "%s" --network "%s" -- \\\n' "$SOURCE_ACCOUNT" "$NETWORK"
  printf '    --admin "%s" \\\n' "$ADMIN_ADDRESS"
  printf '    --client "%s" \\\n' "$CLIENT_ADDRESS"
  printf '    --freelancer "%s" \\\n' "$FREELANCER_ADDRESS"
  printf '    --arbiter "%s" \\\n' "$ARBITER_ADDRESS"
  printf '    --token "%s" \\\n' "$TOKEN_ADDRESS"
  printf '    --auto_release_seconds "%s" \\\n' "$AUTO_RELEASE_SECONDS"
  printf '    --milestone_amounts %s \\\n' "$MILESTONE_AMOUNTS"
  printf '    --milestone_spec_hashes %s \\\n' "$MILESTONE_SPEC_HASHES"
  printf '    --settings %s\n' "$SETTINGS"
  exit 0
fi

printf 'Building reproducible WASM with the pinned Docker toolchain...\n'
scripts/build-reproducible.sh
[[ -s "$WASM" ]] || fail "reproducible build did not produce $WASM"
[[ -s "$BUILD_INFO" ]] || fail "reproducible build did not produce $BUILD_INFO"

printf 'Uploading WASM to %s...\n' "$NETWORK"
WASM_HASH="$(stellar contract upload --wasm "$WASM" --source "$SOURCE_ACCOUNT" --network "$NETWORK")"
[[ -n "$WASM_HASH" ]] || fail 'stellar contract upload returned an empty hash'
printf 'WASM hash: %s\n' "$WASM_HASH"

printf 'Deploying with constructor arguments...\n'
CONTRACT_ID="$(stellar contract deploy --wasm-hash "$WASM_HASH" --source "$SOURCE_ACCOUNT" --network "$NETWORK" -- \
  --admin "$ADMIN_ADDRESS" \
  --client "$CLIENT_ADDRESS" \
  --freelancer "$FREELANCER_ADDRESS" \
  --arbiter "$ARBITER_ADDRESS" \
  --token "$TOKEN_ADDRESS" \
  --auto_release_seconds "$AUTO_RELEASE_SECONDS" \
  --milestone_amounts "$MILESTONE_AMOUNTS" \
  --milestone_spec_hashes "$MILESTONE_SPEC_HASHES" \
  --settings "$SETTINGS")"
[[ -n "$CONTRACT_ID" ]] || fail 'stellar contract deploy returned an empty contract ID'
printf 'Contract ID: %s\n' "$CONTRACT_ID"

DEPLOY_DATE="$(date -u +%Y-%m-%d)"
python3 - "$DEPLOYMENTS" "$BUILD_INFO" "$DEPLOY_DATE" "$WASM_HASH" "$CONTRACT_ID" "$ADMIN_ADDRESS" <<'PY'
import json
import pathlib
import sys

deployments, build_info = (pathlib.Path(p) for p in sys.argv[1:3])
date, wasm_hash, contract_id, admin = (value.strip() for value in sys.argv[3:])
build = json.loads(build_info.read_text(encoding="utf-8"))
for key in ("source_commit", "wasm_sha256", "factory_sha256"):
    if not build.get(key):
        raise SystemExit(f"{build_info} is missing {key}; refusing to record an incomplete deployment")
if build["wasm_sha256"] != wasm_hash:
    raise SystemExit(
        f"uploaded wasm hash {wasm_hash} does not match build-info {build['wasm_sha256']}"
    )
if deployments.exists():
    previous = json.loads(deployments.read_text(encoding="utf-8"))
    # Preserve the repository's original single-record format as history.
    records = previous if isinstance(previous, list) else [previous]
else:
    records = []
records.append({
    "date": date,
    "network": "testnet",
    "wasm_hash": wasm_hash,
    "contract_id": contract_id,
    "admin": admin,
    "wasm_sha256": build["wasm_sha256"],
    "source_commit": build["source_commit"],
    "build": build,
})
deployments.write_text(json.dumps(records, indent=2) + "\n", encoding="utf-8")
PY

printf 'Deployment recorded in %s\n' "$DEPLOYMENTS"
