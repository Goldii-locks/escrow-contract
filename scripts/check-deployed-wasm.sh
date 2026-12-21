#!/usr/bin/env bash
# Verify that the code installed at each deployed contract address still
# matches the wasm_sha256 recorded in deployments/*.json (issue #1193).
#
# For every deployments/*.json the deployed WASM is fetched with
# `stellar contract fetch`, hashed with sha256, and compared against the
# recorded wasm_sha256. A mismatch fails with a diagnostic naming the file,
# the expected hash and the fetched hash.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

fail() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }
command -v stellar >/dev/null 2>&1 || fail "required tool 'stellar' not found on PATH"
command -v python3 >/dev/null 2>&1 || fail "required tool 'python3' not found on PATH"

shopt -s nullglob
files=(deployments/*.json)
[[ ${#files[@]} -gt 0 ]] || fail "no deployments/*.json files found"

tmp_dir="$(mktemp -d)"
trap 'rm -rf "$tmp_dir"' EXIT

status=0
for file in "${files[@]}"; do
  # Read network, contract_id and wasm_sha256 from the deployment record.
  read -r network contract_id expected < <(python3 - "$file" <<'PY'
import json
import pathlib
import sys

path = pathlib.Path(sys.argv[1])
record = json.loads(path.read_text(encoding="utf-8"))
# deploy-factory-testnet.sh appends to a list; the latest entry is the live one.
if isinstance(record, list):
    if not record:
        raise SystemExit(f"{path} is an empty list")
    record = record[-1]
network = record.get("network") or "testnet"
contract_id = record.get("contract_id")
expected = record.get("wasm_sha256")
if not contract_id or not expected:
    raise SystemExit(f"{path} is missing contract_id or wasm_sha256")
print(network, contract_id, expected)
PY
) || { printf 'ERROR: %s: could not read deployment record\n' "$file" >&2; status=1; continue; }

  wasm="$tmp_dir/$(basename "$file" .json).wasm"
  if ! stellar contract fetch --id "$contract_id" --network "$network" --out "$wasm" >/dev/null 2>&1; then
    printf 'ERROR: %s: failed to fetch deployed wasm for %s on %s\n' \
      "$file" "$contract_id" "$network" >&2
    status=1
    continue
  fi

  fetched="$(sha256sum "$wasm" | awk '{print $1}')"
  if [[ "$fetched" != "$expected" ]]; then
    printf 'ERROR: %s: deployed wasm hash mismatch for %s on %s\n' \
      "$file" "$contract_id" "$network" >&2
    printf '  expected wasm_sha256: %s\n' "$expected" >&2
    printf '  fetched  wasm_sha256: %s\n' "$fetched" >&2
    status=1
  else
    printf 'OK: %s: %s matches wasm_sha256 %s\n' "$file" "$contract_id" "$expected"
  fi
done

exit "$status"
