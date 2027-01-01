#!/bin/sh
# RTX 4070 benchmark verdict. See docs/VERIFY.md.
# Arguments are passed through. GENOS_VERDICT_4070_REFERENCE and
# GENOS_VERDICT_OUT are mirrors of --reference and --out.
set -eu
root=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
exec cargo run --quiet --locked --manifest-path "$root/scripts/verdict/Cargo.toml" -- rtx4070 "$@"
