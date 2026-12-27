#!/usr/bin/env bash
# Workspace lint: clippy, the lossy-cast ceiling, cargo-deny, source rules,
# shader constants, the file-size ceiling, and the env-mirror registry.
# The manifest is virtual, so clippy needs --workspace. `-- -D warnings`
# matches the workspace rust lint `warnings = "deny"`.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

if [[ -d "${HOME}/.local/bin" ]]; then
  export PATH="${HOME}/.local/bin:${PATH}"
fi

cargo run -q -p genos-tools --bin lint-env-mirrors -- --self-test
scripts/ci-tools.sh baseline-growth --self-test
bash scripts/max-file-size.sh --self-test
bash scripts/max-file-size.sh
cargo test -q -p genos-tools
scripts/ci-tools.sh test
python3 scripts/verdict/tests/test_4070.py
python3 scripts/vk-validation-gate.py --self-test
if python3 -c "import numpy, PIL" 2>/dev/null; then python3 scripts/lighting/oracle_metrics.py --self-test; python3 scripts/lighting/fill_curve.py --self-test; else echo "oracle_metrics self-test skipped (needs numpy and pillow)"; fi
python3 scripts/lighting/slant_mid_split.py --self-test
cargo run -q -p genos-tools --bin lint-source --
cargo run -q -p genos-tools --bin lint-shader-constants --
cargo run -q -p genos-tools --bin lint-shader-hashes --
cargo run -q -p genos-tools --bin lint-clippy-fixture --

cargo deny check
cargo run -q -p genos-tools --bin lint-clippy --
cargo run -q -p genos-tools --bin check-terms -- --self-test
cargo run -q -p genos-tools --bin check-terms --
# Asset references (ADR 0047): a missing, ambiguous or wrong-kind reference,
# a duplicated key, or a skeleton mismatch fails the lint.
cargo run -q -p genos-assets --bin genos-assets -- check
