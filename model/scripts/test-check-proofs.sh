#!/usr/bin/env bash
# Shows that check-proofs.sh accepts a clean module and rejects bad ones.
set -euo pipefail
cd "$(dirname "$0")/.."

lake build Fixtures axiom-check

check() { bash scripts/check-proofs.sh "$@" 2>&1; }

# rejects <module> <expected message> [<theorem> <statement>]
rejects() {
  local output
  if output=$(check "$1" "${@:3}"); then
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
rejects Fixtures.ImplementedBy "identity runs Fixtures.ImplementedBy.other" & pids+=($!)
rejects Fixtures.Extern "use @\[extern\]" & pids+=($!)
rejects Fixtures.Clean "there is no theorem" Fixtures.Clean.missing Fixtures.Clean.Claim & pids+=($!)
rejects Fixtures.Clean "does not prove" Fixtures.Clean.excludedMiddle Fixtures.Clean.Claim & pids+=($!)

status=0
for pid in "${pids[@]}"; do wait "$pid" || status=1; done
exit "$status"
