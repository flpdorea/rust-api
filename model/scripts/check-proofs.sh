#!/usr/bin/env bash
# Checks a built module and its submodules: which axioms they use, and that the
# kernel accepts every declaration again. Building alone does not prove the
# latter, because `debug.skipKernelTC` lets an unchecked proof through.
# Optionally also checks that a theorem proves a statement.
# Usage: check-proofs.sh <module> [<theorem> <statement>]
# Needs `lake build axiom-check` first.
set -euo pipefail
cd "$(dirname "$0")/.."

lake env .lake/build/bin/axiom-check "$@"
lake env leanchecker "$1"
echo "kernel check passed: $1"
