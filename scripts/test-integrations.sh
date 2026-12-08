#!/usr/bin/env bash
# Exercise every dependency-free local integration against the same Rust CLI.
set -euo pipefail
if [[ $# != 1 ]]; then
  printf '%s\n' 'Usage: bash scripts/test-integrations.sh <path-to-BranchState-binary>' >&2
  exit 2
fi
binary_dir="$(cd -- "$(dirname -- "$1")" && pwd -P)"
binary="$binary_dir/$(basename -- "$1")"
if [[ ! -f "$binary" || ! -x "$binary" ]]; then
  printf '%s\n' 'Build the BranchState CLI before running integration tests.' >&2
  exit 2
fi
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
cd "$root"
export BRANCHSTATE_TEST_BINARY="$binary"
export BRANCHSTATE_TEST_CLI="$binary"
export BRANCHSTATE_BIN="$binary"

node --test packages/github-action/test/run.test.cjs
npm --prefix packages/javascript-sdk test
npm --prefix packages/mcp-server test
npm --prefix packages/vscode-extension test
PYTHONPATH="$root/python/branchstate/src${PYTHONPATH:+:$PYTHONPATH}" \
  python3 -m unittest discover -s python/branchstate/tests
python3 examples/messaging-branches/run.py "$binary"
