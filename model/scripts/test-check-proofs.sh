#!/usr/bin/env bash
# Shows that check-proofs.sh accepts a clean module and rejects bad ones.
set -euo pipefail
cd "$(dirname "$0")/.."

lake build Fixtures

check() { bash scripts/check-proofs.sh "$1" 2>&1; }

rejects() {
  local output
  if output=$(check "$1"); then
    echo "FAIL: $1 was accepted"
    return 1
  fi
  if ! grep -q "$2" <<<"$output"; then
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
rejects Fixtures.Sorry "depends on .*sorryAx" & pids+=($!)
rejects Fixtures.ExtraAxiom "depends on .*Fixtures.ExtraAxiom.assumed" & pids+=($!)
rejects Fixtures.NativeDecide "depends on .*native_decide" & pids+=($!)
rejects Fixtures.Nested "depends on .*sorryAx" & pids+=($!)
rejects Fixtures.SkipKernel "leanchecker found a problem in Fixtures.SkipKernel" & pids+=($!)
rejects Fixtures.ExitOnLoad "depends on .*Fixtures.ExitOnLoad.assumed" & pids+=($!)

status=0
for pid in "${pids[@]}"; do wait "$pid" || status=1; done
exit "$status"
