#!/usr/bin/env bash
# Cases for max-file-size.sh: under the ceiling, over it, a recorded size,
# growth past that size, a shrink, and --update moving a ceiling down only.
set -euo pipefail

script=$(cd "$(dirname "$0")/../.." && pwd)/scripts/max-file-size.sh
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
git init -q
git config user.email test@example.com
git config user.name test

why='files this large are re-read in pieces by agents dozens of times per run; split by responsibility'
compose_why='the compose SPIR-V ceiling only moves down'

write_source() {
  local limit="$1"
  cat > compose.rs <<EOF
fn picture() {
    assert!(LIGHTING_COMPOSE_SPV.len() < ${limit});
}
EOF
}

run() {
  set +e
  out=$("$script" "$@" 2>&1)
  status=$?
  set -e
}

pass() {
  run "$@"
  if [[ "$status" -ne 0 ]]; then
    echo "FAIL (expected pass, got $status): $*" >&2
    printf '%s\n' "$out" >&2
    exit 1
  fi
}

fail_size() {
  run "$@"
  if [[ "$status" -ne 1 ]]; then
    echo "FAIL (expected exit 1, got $status): $*" >&2
    printf '%s\n' "$out" >&2
    exit 1
  fi
  local count
  count=$(grep -cF "$why" <<<"$out" || true)
  if [[ "$count" -ne 1 ]]; then
    echo "FAIL (why line count $count, want 1): $*" >&2
    printf '%s\n' "$out" >&2
    exit 1
  fi
}

usage() {
  run "$@"
  if [[ "$status" -ne 2 ]]; then
    echo "FAIL (expected exit 2, got $status): $*" >&2
    printf '%s\n' "$out" >&2
    exit 1
  fi
}

head -c 50 /dev/zero > small.rs
head -c 200 /dev/zero > big.rs
head -c 200 /dev/zero > notes.md
write_source 100
printf 'big.rs 200\ncompose-spirv-ceiling 100\n' > size.txt
git add small.rs big.rs notes.md compose.rs size.txt
git commit -qm base

pass --max-bytes 100 --baseline size.txt --compose-source compose.rs
pass --max-bytes 200 --baseline size.txt --compose-source compose.rs

# over the ceiling, not listed
head -c 150 /dev/zero > other.rs
git add other.rs
fail_size --max-bytes 100 --baseline size.txt --compose-source compose.rs
git rm -q -f -- other.rs

# a markdown file is not a source file
head -c 400 /dev/zero > other.md
git add other.md
pass --max-bytes 100 --baseline size.txt --compose-source compose.rs
git rm -q -f -- other.md

# baselined file grows past its recorded size
head -c 201 /dev/zero > big.rs
fail_size --max-bytes 100 --baseline size.txt --compose-source compose.rs

# shrinking the file stays inside the recorded size
head -c 80 /dev/zero > big.rs
pass --max-bytes 100 --baseline size.txt --compose-source compose.rs

# --update lowers the recorded size and drops a file back under the limit
printf '# keep\nbig.rs 200\ncompose-spirv-ceiling 100\n' > size.txt
pass --max-bytes 100 --baseline size.txt --compose-source compose.rs --update
grep -q '^big.rs ' size.txt && {
  echo "FAIL (--update left big.rs after it shrank under the limit)" >&2
  cat size.txt >&2
  exit 1
}
grep -q '^compose-spirv-ceiling 100$' size.txt || {
  echo "FAIL (--update changed a ceiling that was already tight)" >&2
  cat size.txt >&2
  exit 1
}
grep -q '^# keep$' size.txt || {
  echo "FAIL (--update dropped a comment)" >&2
  exit 1
}

# --update lowers the compose ceiling and a still-over file
head -c 150 /dev/zero > big.rs
printf 'big.rs 200\ncompose-spirv-ceiling 100\n' > size.txt
write_source 90
pass --max-bytes 100 --baseline size.txt --compose-source compose.rs --update
grep -q '^big.rs 150$' size.txt || {
  echo "FAIL (--update did not lower big.rs to 150)" >&2
  cat size.txt >&2
  exit 1
}
grep -q '^compose-spirv-ceiling 90$' size.txt || {
  echo "FAIL (--update did not lower the compose ceiling to 90)" >&2
  cat size.txt >&2
  exit 1
}

# --update refuses to raise either ceiling
head -c 180 /dev/zero > big.rs
write_source 110
before=$(cat size.txt)
run --max-bytes 100 --baseline size.txt --compose-source compose.rs --update
if [[ "$status" -ne 1 ]]; then
  echo "FAIL (--update should refuse a raise, got $status)" >&2
  printf '%s\n' "$out" >&2
  exit 1
fi
grep -qF "$why" <<<"$out" || {
  echo "FAIL (--update raise missing the file-size why)" >&2
  printf '%s\n' "$out" >&2
  exit 1
}
grep -qF "$compose_why" <<<"$out" || {
  echo "FAIL (--update raise missing the compose why)" >&2
  printf '%s\n' "$out" >&2
  exit 1
}
after=$(cat size.txt)
if [[ "$before" != "$after" ]]; then
  echo "FAIL (--update wrote a higher ceiling)" >&2
  printf '%s\n' "$after" >&2
  exit 1
fi

# a higher code constant fails even when every file is inside its record
head -c 150 /dev/zero > big.rs
printf 'big.rs 200\ncompose-spirv-ceiling 100\n' > size.txt
write_source 101
run --max-bytes 100 --baseline size.txt --compose-source compose.rs
if [[ "$status" -ne 1 ]] || ! grep -qF "$compose_why" <<<"$out" || grep -qF "$why" <<<"$out"; then
  echo "FAIL (compose raise should fail without the file-size why, got $status)" >&2
  printf '%s\n' "$out" >&2
  exit 1
fi

# two files over the ceiling share one why line
write_source 100
head -c 250 /dev/zero > second.rs
git add second.rs
printf 'big.rs 200\ncompose-spirv-ceiling 100\n' > size.txt
fail_size --max-bytes 100 --baseline size.txt --compose-source compose.rs
git rm -q -f -- second.rs

# the argument wins over the environment mirror
head -c 150 /dev/zero > proof.rs
git add proof.rs
printf 'big.rs 200\ncompose-spirv-ceiling 100\n' > size.txt
GENOS_MAX_FILE_BYTES=1000000 fail_size --max-bytes 100 --baseline size.txt --compose-source compose.rs
GENOS_MAX_FILE_BYTES=1000000 pass --baseline size.txt --compose-source compose.rs
git rm -q -f -- proof.rs
write_source 100
bad_source="$tmp/high.rs"
printf 'fn picture() { assert!(LIGHTING_COMPOSE_SPV.len() < 1000); }\n' >"$bad_source"
GENOS_COMPOSE_CEILING_SOURCE="$bad_source" pass --compose-source compose.rs --max-bytes 100 --baseline size.txt
GENOS_COMPOSE_CEILING_SOURCE="$bad_source" run --max-bytes 100 --baseline size.txt
if [[ "$status" -ne 1 ]] || ! grep -qF "$compose_why" <<<"$out"; then
  echo "FAIL (env mirror should supply the compose source when the argument is omitted, got $status)" >&2
  printf '%s\n' "$out" >&2
  exit 1
fi

usage --max-bytes no --baseline size.txt --compose-source compose.rs
usage --baseline size.txt --compose-source missing.rs
usage --self-test --update

# an owner line above a dropped entry is removed; a header comment stays
head -c 40 /dev/zero > big.rs
printf '# header\n# owner: ada — grandfather big.rs\nbig.rs 200\ncompose-spirv-ceiling 100\n' > size.txt
write_source 100
pass --max-bytes 100 --baseline size.txt --compose-source compose.rs --update
grep -q '^# header$' size.txt || {
  echo "FAIL (--update dropped the header)" >&2
  exit 1
}
grep -q 'owner:' size.txt && {
  echo "FAIL (--update kept the owner line of a dropped entry)" >&2
  cat size.txt >&2
  exit 1
}

echo "max-file-size: ok"
