#!/usr/bin/env bash
# The unit-tests job's cargo commands, scoped to the crates a change affects.
#
# GE_AFFECTED_CRATES is "all" (or unset) for the full suite, or a
# space-separated list of package names from scripts/ci-affected.py. "all"
# runs exactly the commands the job ran before this script existed. A list
# runs the same commands narrowed to those packages; a command whose packages
# are all unaffected is not run. GE_DRY_RUN=1 prints the commands only.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

affected=${GE_AFFECTED_CRATES:-all}
if [[ "$affected" == none ]]; then
  echo "ci-unit-tests: no crate is affected; nothing to run"
  exit 0
fi

run() {
  echo "+ $*"
  if [[ -z "${GE_DRY_RUN:-}" ]]; then
    "$@"
  fi
}

has() {
  [[ "$affected" == all ]] || [[ " $affected " == *" $1 "* ]]
}

# GPU picture/reference integration tests in render, stress and debug take far
# too long on lavapipe; run only their unit tests in the first command.
# restir-ref's live estimator is the same loops in release below.
gpu_excluded=(genos-render genos-stress genos-debug genos-restir-ref)

# lifecycle_quit needs the built windowed binaries; the quit-gap job runs it.
skip=(--skip every_binary_answers_pings_while_it_quits)

if [[ "$affected" == all ]]; then
  gpu=()
  for name in "${gpu_excluded[@]}"; do
    gpu+=(--exclude "$name")
  done
  run cargo test --locked --workspace "${gpu[@]}" --no-fail-fast -- --test-threads=1 "${skip[@]}"
else
  packages=()
  for name in $affected; do
    case " ${gpu_excluded[*]} " in
      *" $name "*) ;;
      *) packages+=(-p "$name") ;;
    esac
  done
  if ((${#packages[@]})); then
    run cargo test --locked "${packages[@]}" --no-fail-fast -- --test-threads=1 "${skip[@]}"
  fi
fi

if has genos-restir-ref; then
  run cargo test --locked --release -p genos-restir-ref --no-fail-fast -- --test-threads=1
fi

libs=()
for name in genos-render genos-stress genos-debug; do
  if has "$name"; then libs+=(-p "$name"); fi
done
if ((${#libs[@]})); then
  run cargo test --locked "${libs[@]}" --lib --bins --no-fail-fast -- --test-threads=1
fi

# Whitelist. Most of these never open a device: CPU references, shader-source
# lints, and CPU-side packing checks. noise_gate does.
whitelist=()
if has genos-debug; then
  whitelist+=(-p genos-debug --test fog_froxel --test fog_integrate --test fog_reference --test fire_reference --test lighting_mcp)
fi
if has genos-render; then
  whitelist+=(-p genos-render --test gpu_budget --test shader_loops --test particle_resident --test instance_stride)
fi
if has genos-stress; then
  whitelist+=(-p genos-stress --test lighting_ref_check --test lighting_ref_generate --test noise_gate)
fi
if ((${#whitelist[@]})); then
  run cargo test --locked --no-fail-fast "${whitelist[@]}" -- --test-threads=1
fi

# Cone-cascade stability and specular gates for the default lighting path.
if has genos-render; then
  LP_NUM_THREADS=1 run cargo test --locked -p genos-render --test cone_stability --test cone_specular -- --test-threads=1
fi
