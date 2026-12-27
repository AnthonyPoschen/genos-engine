#!/usr/bin/env bash
# The classifier must start even when the workspace manifest is broken.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
build=$(mktemp -d)
trap 'rm -rf "$build"' EXIT
rustc --edition=2021 --crate-name genos_json --crate-type lib "$root/crates/json/src/lib.rs" --out-dir "$build"
compile() {
  CI_ROOT="$root" rustc --edition=2021 -D warnings --extern genos_json="$build/libgenos_json.rlib" \
    "$root/scripts/ci-tools/main.rs" "$@"
}
compile -o "$build/ci-tools"
if [[ ${1:-} == baseline-growth && ${2:-} == --self-test ]]; then
  set -- test growth::
elif [[ ${1:-} == test ]]; then
  set -- test --skip growth:: "${@:2}"
fi
if [[ ${1:-} == test ]]; then
  shift
  CI_BIN="$build/ci-tools" compile --test -o "$build/tests"
  "$build/tests" "$@"
else
  "$build/ci-tools" "$@"
fi
