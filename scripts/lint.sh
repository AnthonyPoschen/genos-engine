#!/usr/bin/env bash
# Workspace lint: clippy, the lossy-cast ceiling, cargo-deny, semgrep,
# shader constants, the file-size ceiling, and the env-mirror registry.
# The manifest is virtual, so clippy needs --workspace. `-- -D warnings`
# matches the workspace rust lint `warnings = "deny"`.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

if [[ -d "${HOME}/.local/bin" ]]; then
  export PATH="${HOME}/.local/bin:${PATH}"
fi

python3 scripts/lint-env-mirrors.py --self-test
python3 scripts/lint-baseline-growth.py --self-test
bash scripts/max-file-size.sh --self-test
bash scripts/max-file-size.sh
python3 scripts/tests/test_git_hooks.py
python3 scripts/tests/test_quit_gap_needed.py
python3 scripts/tests/test_ci_affected.py
python3 scripts/lint-ci-summary.py --self-test
python3 scripts/lint-ci-summary.py
python3 scripts/tests/test_ci_rerun_unacquired.py
python3 scripts/verdict/tests/test_4070.py
python3 scripts/vk-validation-gate.py --self-test
if python3 -c "import numpy, PIL" 2>/dev/null; then python3 scripts/lighting/oracle_metrics.py --self-test; python3 scripts/lighting/fill_curve.py --self-test; else echo "oracle_metrics self-test skipped (needs numpy and pillow)"; fi
python3 scripts/lighting/slant_mid_split.py --self-test
python3 scripts/lint-semgrep.py
python3 scripts/lint-shader-constants.py
python3 scripts/lint-shader-hashes.py
python3 scripts/lint-clippy-fixture.py

cargo deny check
python3 scripts/lint-clippy.py
python3 scripts/check-terms.py --self-test
python3 scripts/check-terms.py
# Asset references (ADR 0047): a missing, ambiguous or wrong-kind reference,
# a duplicated key, or a skeleton mismatch fails the lint.
cargo run -q -p genos-assets --bin genos-assets -- check
