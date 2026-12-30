#!/usr/bin/env bash
# Plants each bug of this folder in a copy of the code, one at a time, and
# records which tests notice. Fails when a bug goes unnoticed by all of them.
#
# Usage: planted-bugs/run.sh [<name>...]
# Without names it tries every bug and writes planted-bugs/results.md.
# WORKERS sets how many bugs are tried at once (default 3).
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

export LEDGER_MODEL=$root/model/.lake/build/bin/ledger-model
export CARGO_TERM_COLOR=never CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
# Whether a bug is caught matters here, not the shortest sequence that shows it.
export PROPTEST_MAX_SHRINK_ITERS=20

levels=(core store server)
declare -A arguments=(
  [core]="-p ledger-core --test against_model rust_and_lean_agree"
  [store]="-p ledger-store --test store store_agrees_with_the_core"
  [server]="-p ledger-api --test against_model"
)

# test_code <worker folder> <cargo test arguments>...
# Cargo runs from the repository, which keeps the pinned toolchain.
test_code() {
  CARGO_TARGET_DIR=$1/target cargo test -q --locked --manifest-path "$1/code/Cargo.toml" "${@:2}"
}

build_tests() {
  test_code "$1" -p ledger-core -p ledger-store -p ledger-api \
    --test against_model --test store --no-run
}

# One table row for a bug, in $scratch/<bug>.row
try() {
  local folder=$1 bug=$2 level log row
  rm -rf "$folder/code"
  cp -r "$scratch/code" "$folder/code"
  patch -s -p1 -d "$folder/code" <"planted-bugs/$bug.patch"
  # A bug that does not compile would look like one that was caught.
  build_tests "$folder" >"$scratch/$bug.build" 2>&1 || {
    echo "$bug does not compile:" && tail -20 "$scratch/$bug.build"
    return 1
  }
  for level in "${levels[@]}"; do
    # shellcheck disable=SC2086 # the arguments are separate words
    test_code "$folder" ${arguments[$level]} >"$scratch/$bug.$level" 2>&1 &
  done
  wait
  row="| $(sed -n '1s/^Law: //p' "planted-bugs/$bug.patch")"
  row+=" | $(sed -n '2s/^Bug: //p' "planted-bugs/$bug.patch") |"
  for level in "${levels[@]}"; do
    log=$scratch/$bug.$level
    if grep -q 'test result: FAILED' "$log"; then
      row+=" caught |"
    elif grep -q 'test result: ok. [1-9]' "$log"; then
      row+=" - |"
    else
      echo "$bug: the $level tests did not run:" && tail -20 "$log"
      return 1
    fi
  done
  echo "$row" | tee "$scratch/$bug.row"
}

if [ $# -gt 0 ]; then
  bugs=("$@")
else
  mapfile -t bugs < <(basename -s .patch planted-bugs/*.patch)
fi

(cd model && lake build ledger-model)
mkdir -p "$scratch/code" "$scratch/worker-0"
git ls-files -z -- Cargo.toml Cargo.lock clippy.toml crates | xargs -0 cp --parents -t "$scratch/code"
cp -r "$scratch/code" "$scratch/worker-0/code"
build_tests "$scratch/worker-0"

workers=${WORKERS:-3}
for ((worker = 1; worker < workers; worker++)); do
  mkdir "$scratch/worker-$worker"
  cp -r "$scratch/worker-0/target" "$scratch/worker-$worker/target"
done
for ((worker = 0; worker < workers; worker++)); do
  (
    for ((i = worker; i < ${#bugs[@]}; i += workers)); do
      try "$scratch/worker-$worker" "${bugs[i]}" || touch "$scratch/broken"
    done
  ) &
done
wait
[ ! -e "$scratch/broken" ] || exit 1

if [ $# -eq 0 ]; then
  {
    cat planted-bugs/results-header.md
    for bug in "${bugs[@]}"; do cat "$scratch/$bug.row"; done
  } >planted-bugs/results.md
fi
mapfile -t missed < <(grep -L caught "$scratch"/*.row)
if [ ${#missed[@]} -gt 0 ]; then
  echo "not caught by any test:"
  cat "${missed[@]}"
  exit 1
fi
echo "every bug was caught"
