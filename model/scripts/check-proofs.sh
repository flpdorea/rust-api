#!/usr/bin/env bash
# Checks a built module and its submodules: which axioms they use, and that the
# kernel accepts every declaration again. Building alone does not prove the
# latter, because `debug.skipKernelTC` lets an unchecked proof through.
set -euo pipefail
cd "$(dirname "$0")/.."

lake env lean --run scripts/AxiomCheck.lean "$1"
lake env leanchecker "$1"
echo "kernel check passed: $1"
