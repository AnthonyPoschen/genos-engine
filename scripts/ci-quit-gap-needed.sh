#!/usr/bin/env bash
# Exit 0 if the quit-gap job should run. Exit 1 if it can be skipped. The
# 100 ms budget is unchanged; this script only decides whether to run the job.
#
# The job builds and quits genos-camera, genos-stress and genos-lighting and
# runs the genos-window lifecycle_quit test. Anything those four packages
# compile can change the quit path (the scene event loop, the input and mcp
# threads, the renderer teardown), so the skip list is the complement of
# their workspace dependency closure, read from the Cargo.toml files of the
# checked-out tree via cargo metadata. A path this script does not recognise runs the job.
set -euo pipefail

if [[ $# -ne 2 ]]; then
  echo "usage: ci-quit-gap-needed.sh BASE HEAD" >&2
  exit 2
fi

base=$1
head=$2

if ! git cat-file -e "${base}^{commit}" 2>/dev/null; then
  echo "ci-quit-gap-needed: cannot see ${base}; running quit-gap" >&2
  exit 0
fi
if ! git cat-file -e "${head}^{commit}" 2>/dev/null; then
  echo "ci-quit-gap-needed: cannot see ${head}; running quit-gap" >&2
  exit 0
fi

changed=$(git diff --name-only "$base" "$head")
if [[ -z "$changed" ]]; then
  echo "ci-quit-gap-needed: no changed files in ${base}..${head}; skip"
  exit 1
fi

# A failure of the classifier itself must run the job.
if verdict=$("$(dirname "$0")/ci-tools.sh" quit-gap <<<"$changed"); then
  :
else
  echo "ci-quit-gap-needed: classifier failed; running quit-gap" >&2
  exit 0
fi

if [[ "$verdict" == skip ]]; then
  echo "ci-quit-gap-needed: nothing in ${base}..${head} reaches the windowed binaries; skip"
  exit 1
fi
echo "ci-quit-gap-needed: ${verdict}"
exit 0
