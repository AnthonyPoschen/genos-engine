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
cargo run -q -p genos-tools --bin lint-ci-summary -- --self-test
cargo run -q -p genos-tools --bin lint-ci-summary
cargo test -q -p genos-tools
scripts/ci-tools.sh test
cargo test -q -p genos-verdict
for gate in vk-validation-gate oracle_metrics fill_curve slant_mid_split; do
  cargo run -q -p genos-lighting-tools --bin "$gate" -- --self-test
done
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
