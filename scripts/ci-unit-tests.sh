#!/usr/bin/env bash
# The unit-tests job's commands, scoped to the crates a change affects and
# split into shards that run on separate runners.
#
# GE_AFFECTED_CRATES is "all" (or unset) for the full suite, or a
# space-separated list of package names from scripts/ci-tools.sh affected.
# GE_SHARD is "<index>/<total>" (default 1/1). Every test the suite selects
# runs in exactly one shard: cargo-nextest's hash partition splits the
# selected set, so a new test lands in a shard with no list to update. Only
# the filter below excludes a test. Doctests (nextest does not run them) run
# in shard 1. GE_DRY_RUN=1 prints the commands only.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

# House runners have 80Gi on /runner-work. Print the volume and the target
# size so a missing object under target/ is visible as a full disk.
report_disk() {
  echo "ci-unit-tests: disk"
  df -h . || true
  if [[ -d target ]]; then
    du -sh target || true
  fi
}
if [[ -z "${GE_DRY_RUN:-}" ]]; then
  trap report_disk EXIT
  report_disk
fi

affected=${GE_AFFECTED_CRATES:-all}
shard=${GE_SHARD:-1/1}
if ! [[ "$shard" =~ ^([1-9][0-9]*)/([1-9][0-9]*)$ ]] || ((BASH_REMATCH[1] > BASH_REMATCH[2])); then
  echo "ci-unit-tests: GE_SHARD must be <index>/<total> with 1 <= index <= total, not '$shard'" >&2
  exit 2
fi
index=${BASH_REMATCH[1]}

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

# --test-threads 1 keeps one lavapipe device alive at a time (16 GiB house
# pods). A shard with no selected test passes.
nextest=(cargo nextest run --locked --profile ci --partition "hash:$shard" --no-tests=pass)

# GPU picture/reference integration tests in render, stress and debug take far
# too long on lavapipe. Those crates run their unit tests and the whitelist
# below. restir-ref runs in release (the live estimator is too slow in debug).
# noise_gate has its own required job. The fog tests that live in
# crates/debug/tests build and run as genos-fog-ref targets.
gpu='package(=genos-render) | package(=genos-stress) | package(=genos-debug) | package(=genos-restir-ref)'
# Whitelist. Most of these never open a device: CPU references, shader-source
# lints, and CPU-side packing checks.
allowed='((package(=genos-render) | package(=genos-stress) | package(=genos-debug)) & (kind(lib) | kind(bin)))'
allowed+=' | (package(=genos-debug) & (binary(=fire_reference) | binary(=lighting_mcp)))'
allowed+=' | (package(=genos-render) & (binary(=gpu_budget) | binary(=shader_loops) | binary(=particle_resident) | binary(=instance_stride)))'
allowed+=' | (package(=genos-stress) & (binary(=lighting_ref_check) | binary(=lighting_ref_generate)))'
# lifecycle_quit needs the built windowed binaries; the quit-gap job runs it.
# The cone gates run below with LP_NUM_THREADS=1.
filter="((not ($gpu)) | $allowed) & (not test(every_binary_answers_pings_while_it_quits))"

gpu_excluded=(genos-render genos-stress genos-debug genos-restir-ref)
packages=()
doc_packages=()
if [[ "$affected" == all ]]; then
  packages=(--workspace)
  doc_packages=(--workspace)
  for name in "${gpu_excluded[@]}"; do
    doc_packages+=(--exclude "$name")
  done
else
  # cargo test --doc fails on a package list that has no library at all.
  libs=$(scripts/ci-tools.sh libraries | paste -sd " " -)
  for name in $affected; do
    packages+=(-p "$name")
    case " ${gpu_excluded[*]} " in
      *" $name "*) ;;
      *) if [[ " $libs " == *" $name "* ]]; then doc_packages+=(-p "$name"); fi ;;
    esac
  done
fi

run "${nextest[@]}" "${packages[@]}" -E "$filter"

if has genos-restir-ref; then
  run "${nextest[@]}" --cargo-profile release -p genos-restir-ref
fi

# Cone-cascade stability and specular gates for the default lighting path.
if has genos-render; then
  LP_NUM_THREADS=1 run "${nextest[@]}" -p genos-render -E 'binary(=cone_stability) | binary(=cone_specular)'
fi

if ((index == 1)) && ((${#doc_packages[@]})); then
  run cargo test --locked --doc "${doc_packages[@]}" --no-fail-fast -- --test-threads=1
fi
