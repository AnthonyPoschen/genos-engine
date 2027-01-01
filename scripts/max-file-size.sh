#!/usr/bin/env bash
# Fail when a tracked Rust or shader source is over its byte ceiling.
#
# Tracked .rs, .glsl, .comp, .vert, and .frag files may be at most
# --max-bytes (default 102400, 100 KiB). A baseline entry
# "<path> <bytes>" may list a file over that limit only up to the
# recorded size. A baselined file that grows past its recorded size
# fails. Shrinking is allowed. --update rewrites the baseline downward:
# it lowers a recorded size to the file's current size, and it drops an
# entry that is back at or under the limit. It never raises a number and
# it never adds a path.
#
# compose-spirv-ceiling is not a file. It is the picture-compose SPIR-V
# ceiling, the N in `LIGHTING_COMPOSE_SPV.len() < N` in the compose
# source (default crates/render/src/lighting_gpu.rs). The code constant
# may be at or under the recorded ceiling. A higher constant fails.
# --update lowers that ceiling to the constant. It does not raise it.
#
# Raising a recorded number is a baseline-growth change. The growth gate
# (scripts/ci-tools.sh baseline-growth) allows it only when the pull request
# has the label baseline-growth-approved, the line above the entry is
# `# owner: <who> — <why>`, and the commit that raises it touches only
# baseline files.
#
# Byte counts are the working-tree files. This does not read the index
# blob or the blob at HEAD.
#
# Usage:
#   max-file-size.sh [--max-bytes N] [--baseline FILE] [--compose-source FILE]
#                    [--update] [--self-test]
#
# --max-bytes wins over GENOS_MAX_FILE_BYTES. --baseline wins over
# GENOS_MAX_FILE_BASELINE. --compose-source wins over
# GENOS_COMPOSE_CEILING_SOURCE. Each variable applies only when its
# argument was omitted.
set -euo pipefail

usage() {
  sed -n '2,35p' "$0" | sed 's/^# \{0,1\}//'
}

why='files this large are re-read in pieces by agents dozens of times per run; split by responsibility'
compose_why='the compose SPIR-V ceiling only moves down; raising it is a baseline-growth change (a commit that touches only baseline files, an owner line, and the label baseline-growth-approved)'
ceiling_key='compose-spirv-ceiling'
default_max=102400
default_baseline='lint/max-file-size.txt'
default_source='crates/render/src/lighting_gpu.rs'

max_bytes=''
baseline=''
compose_source=''
do_update=0
self_test=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --max-bytes)
      max_bytes="${2:-}"
      shift 2
      ;;
    --baseline)
      baseline="${2:-}"
      shift 2
      ;;
    --compose-source)
      compose_source="${2:-}"
      shift 2
      ;;
    --update)
      do_update=1
      shift
      ;;
    --self-test)
      self_test=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "unknown option: $1" >&2
      exit 2
      ;;
  esac
done

if [[ "$self_test" -eq 1 ]]; then
  if [[ "$do_update" -eq 1 || -n "$max_bytes" || -n "$baseline" || -n "$compose_source" ]]; then
    echo "--self-test takes no other arguments" >&2
    exit 2
  fi
  root=$(cd "$(dirname "$0")/.." && pwd)
  exec bash "$root/scripts/tests/test_max_file_size.sh"
fi

if [[ -z "$max_bytes" ]]; then
  max_bytes="${GENOS_MAX_FILE_BYTES:-$default_max}"
fi
if [[ -z "$baseline" ]]; then
  baseline="${GENOS_MAX_FILE_BASELINE:-$default_baseline}"
fi
if [[ -z "$compose_source" ]]; then
  compose_source="${GENOS_COMPOSE_CEILING_SOURCE:-$default_source}"
fi

if [[ ! "$max_bytes" =~ ^[0-9]+$ ]]; then
  echo "pass --max-bytes N (a non-negative integer)" >&2
  exit 2
fi

if ! git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  echo "run inside a git work tree (only tracked files are checked)" >&2
  exit 2
fi

root=$(git rev-parse --show-toplevel)
cd "$root"

if [[ "$baseline" != /* ]]; then
  baseline="$root/$baseline"
fi
if [[ "$compose_source" != /* ]]; then
  compose_source="$root/$compose_source"
fi

if [[ ! -f "$baseline" ]]; then
  echo "missing file: $baseline" >&2
  exit 2
fi
if [[ ! -f "$compose_source" ]]; then
  echo "missing file: $compose_source" >&2
  exit 2
fi

# Print path<TAB>bytes for each entry. Exit 2 on a bad or duplicate line.
parse_baseline() {
  awk '
    {
      raw = $0
      sub(/\r$/, "", raw)
      if (raw ~ /^[[:space:]]*$/ || raw ~ /^[[:space:]]*#/) {
        next
      }
      line = raw
      gsub(/^[[:space:]]+|[[:space:]]+$/, "", line)
      if (!match(line, /[[:space:]]+[0-9]+$/)) {
        print "bad baseline entry: " line > "/dev/stderr"
        exit 2
      }
      bytes = substr(line, RSTART)
      gsub(/^[[:space:]]+/, "", bytes)
      path = substr(line, 1, RSTART - 1)
      gsub(/[[:space:]]+$/, "", path)
      sub(/^\.\//, "", path)
      if (path == "") {
        print "bad baseline entry: " line > "/dev/stderr"
        exit 2
      }
      if (seen[path]++) {
        print "duplicate baseline entry: " path > "/dev/stderr"
        exit 2
      }
      print path "\t" bytes
    }
  ' "$1"
}

declare -A recorded=()
parsed=$(parse_baseline "$baseline") || exit $?
while IFS=$'\t' read -r path bytes; do
  [[ -z "${path:-}" ]] && continue
  recorded["$path"]=$bytes
done <<<"$parsed"

if [[ -z "${recorded[$ceiling_key]+x}" ]]; then
  echo "missing $ceiling_key in $baseline" >&2
  exit 2
fi

compose_constant() {
  local text found count number
  text=$(tr '\n' ' ' <"$compose_source")
  mapfile -t found < <(grep -oE 'LIGHTING_COMPOSE_SPV\.len\(\)[[:space:]]*<[[:space:]]*[0-9][0-9_]*' <<<"$text" || true)
  count=${#found[@]}
  if [[ "$count" -ne 1 ]]; then
    echo "compose ceiling: expected one LIGHTING_COMPOSE_SPV.len() < N in $compose_source, found $count" >&2
    return 2
  fi
  number=$(printf '%s' "${found[0]}" | grep -oE '[0-9][0-9_]*$' | tr -d '_')
  if [[ ! "$number" =~ ^[0-9]+$ ]]; then
    echo "compose ceiling: could not read the constant" >&2
    return 2
  fi
  printf '%s\n' "$number"
}

constant=$(compose_constant) || exit $?

declare -A current=()
while IFS= read -r -d '' file; do
  [[ -f "$root/$file" ]] || continue
  bytes=$(wc -c <"$root/$file" | tr -d '[:space:]')
  current["$file"]=$bytes
done < <(git ls-files -z -- '*.rs' '*.glsl' '*.comp' '*.vert' '*.frag')

size_failed=0
compose_failed=0

for file in "${!current[@]}"; do
  bytes=${current[$file]}
  if [[ -n "${recorded[$file]+x}" ]]; then
    if [[ "$bytes" -gt "${recorded[$file]}" ]]; then
      echo "$file: $bytes bytes > recorded ${recorded[$file]}" >&2
      size_failed=1
    fi
  elif [[ "$bytes" -gt "$max_bytes" ]]; then
    echo "$file: $bytes bytes > max $max_bytes (not in baseline)" >&2
    size_failed=1
  fi
done

if [[ "$constant" -gt "${recorded[$ceiling_key]}" ]]; then
  echo "$ceiling_key: code constant $constant > recorded ${recorded[$ceiling_key]}" >&2
  compose_failed=1
fi

if [[ "$do_update" -eq 1 ]]; then
  if [[ "$size_failed" -eq 1 || "$compose_failed" -eq 1 ]]; then
    echo "--update does not raise a ceiling. Fix the file or lower the code constant." >&2
    if [[ "$size_failed" -eq 1 ]]; then
      echo "$why" >&2
    fi
    if [[ "$compose_failed" -eq 1 ]]; then
      echo "$compose_why" >&2
    fi
    exit 1
  fi
  sizes=$(mktemp)
  tmp=$(mktemp)
  : >"$sizes"
  for file in "${!current[@]}"; do
    printf '%s\t%s\n' "$file" "${current[$file]}"
  done >>"$sizes"
  # An empty sizes file would make awk treat the baseline as the size table.
  if [[ ! -s "$sizes" ]]; then
    printf '-\t0\n' >"$sizes"
  fi
  # Sizes file is first, so NR==FNR loads it. A dropped entry takes its
  # owner line with it. Every other comment stays.
  if ! awk -v ceiling="$ceiling_key" -v max_bytes="$max_bytes" -v constant="$constant" '
    function is_owner(line) {
      gsub(/\r$/, "", line)
      gsub(/^[[:space:]]+|[[:space:]]+$/, "", line)
      return line ~ /^#[[:space:]]*owner:/
    }
    function flush(buf, n,    i) {
      for (i = 1; i <= n; i++) {
        print buf[i]
      }
    }
    NR == FNR {
      current[$1] = $2
      next
    }
    {
      raw = $0
      sub(/\r$/, "", raw)
      if (raw ~ /^[[:space:]]*$/ || raw ~ /^[[:space:]]*#/) {
        hold_n++
        hold[hold_n] = raw
        next
      }
      line = raw
      gsub(/^[[:space:]]+|[[:space:]]+$/, "", line)
      if (!match(line, /[[:space:]]+[0-9]+$/)) {
        print "bad baseline entry: " line > "/dev/stderr"
        exit 2
      }
      bytes = substr(line, RSTART)
      gsub(/^[[:space:]]+/, "", bytes)
      path = substr(line, 1, RSTART - 1)
      gsub(/[[:space:]]+$/, "", path)
      sub(/^\.\//, "", path)
      drop = 0
      new_bytes = bytes
      if (path == ceiling) {
        if (constant + 0 < bytes + 0) {
          new_bytes = constant
        }
      } else if (!(path in current)) {
        drop = 1
      } else if (current[path] + 0 <= max_bytes + 0) {
        drop = 1
      } else if (current[path] + 0 < bytes + 0) {
        new_bytes = current[path]
      }
      if (drop) {
        kept_n = 0
        for (i = 1; i <= hold_n; i++) {
          if (i == hold_n && is_owner(hold[i])) {
            continue
          }
          kept_n++
          kept[kept_n] = hold[i]
        }
        if (hold_n > 0 && is_owner(hold[hold_n]) && kept_n > 0 && kept[kept_n] ~ /^[[:space:]]*$/) {
          kept_n--
        }
        flush(kept, kept_n)
      } else {
        flush(hold, hold_n)
        if (new_bytes != bytes) {
          print path " " new_bytes
        } else {
          print raw
        }
      }
      hold_n = 0
    }
    END { flush(hold, hold_n) }
  ' "$sizes" "$baseline" >"$tmp"; then
    rm -f "$sizes" "$tmp"
    exit 2
  fi
  if ! cmp -s "$baseline" "$tmp"; then
    mv "$tmp" "$baseline"
    echo "max-file-size: baseline lowered"
  else
    rm -f "$tmp"
    echo "max-file-size: baseline already tight"
  fi
  rm -f "$sizes"
  exit 0
fi

if [[ "$size_failed" -eq 1 ]]; then
  echo "$why" >&2
fi
if [[ "$compose_failed" -eq 1 ]]; then
  echo "$compose_why" >&2
fi
if [[ "$size_failed" -eq 1 || "$compose_failed" -eq 1 ]]; then
  exit 1
fi

echo "max-file-size: ${#current[@]} files within ceiling, $ceiling_key $constant <= ${recorded[$ceiling_key]}"
exit 0
