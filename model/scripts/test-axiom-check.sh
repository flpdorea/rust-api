#!/usr/bin/env bash
# Shows that AxiomCheck.lean accepts a clean module and rejects bad ones.
set -euo pipefail
cd "$(dirname "$0")/.."

lake build Fixtures

check() { lake env lean --run scripts/AxiomCheck.lean "$1" 2>&1; }

rejects() {
  local output
  if output=$(check "$1"); then
    echo "FAIL: $1 was accepted"
    return 1
  fi
  if ! grep -q "depends on .*$2" <<<"$output"; then
    printf 'FAIL: %s failed for another reason:\n%s\n' "$1" "$output"
    return 1
  fi
  echo "ok: $1 is rejected"
}

accepts() {
  local output
  if ! output=$(check "$1"); then
    printf 'FAIL: %s was rejected:\n%s\n' "$1" "$output"
    return 1
  fi
  echo "ok: $1 is accepted"
}

pids=()
accepts Fixtures.Clean & pids+=($!)
rejects Fixtures.Sorry sorryAx & pids+=($!)
rejects Fixtures.ExtraAxiom Fixtures.ExtraAxiom.assumed & pids+=($!)
rejects Fixtures.NativeDecide native_decide & pids+=($!)
rejects Fixtures.Nested sorryAx & pids+=($!)

status=0
for pid in "${pids[@]}"; do wait "$pid" || status=1; done
exit "$status"
