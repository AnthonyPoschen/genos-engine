#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C

usage() {
    cat <<'HELP'
Usage: profile-error.sh DOCUMENT REFERENCE [--part NAME]... [--limit MM]
Measure the front (+Z) outline against a registered side profile.
  DOCUMENT    Native mesh JSON in metres.
  REFERENCE   JSON object mapping absolute Y in mm to target Z in mm.
  --part NAME Include only faces within the union of these parts.
  --limit MM  Exit 1 if the mean absolute error exceeds MM.
  -h, --help  Show this text.
Print JSON with input modification times in ns, mean absolute error
(mae_mm) and actual minus target at each height (signed_mm).
Missing heights or invalid inputs exit 2.
HELP
}

fail() { echo "profile-error: $*" >&2; exit 2; }
parts=()
files=()
limit=
while (($#)); do
    case "$1" in
        -h|--help) usage; exit 0 ;;
        --part) [[ -n ${2:-} ]] || fail 'expected part name'; parts+=("$2"); shift ;;
        --limit)
            limit=$(jq -en --arg value "${2:-}" '$value | tonumber | select(isfinite and (isnan|not))') ||
                fail 'expected finite limit in mm'
            shift ;;
        -*) fail "unknown argument $1" ;;
        *) files+=("$1") ;;
    esac
    shift
done
((${#files[@]} == 2)) || { usage >&2; exit 2; }
doc=${files[0]}
ref=${files[1]}
doc_time=$(date -r "$doc" +%s%N) || exit 2
ref_time=$(date -r "$ref" +%s%N) || exit 2
inputs=$(jq -nc --arg d "$doc" --arg r "$ref" --argjson dt "$doc_time" --argjson rt "$ref_time" \
    '{($d):$dt, ($r):$rt}')

# Keep one row per vertex and face. Only complete faces contribute edges.
result=$(jq -er --slurpfile ref "$ref" '
    def number: tonumber | if isfinite and (isnan|not) then . else error("expected finite number") end;
    if ($ref|length) != 1 or ($ref[0]|type) != "object" or ($ref[0]|length) == 0
    then error("expected nonempty profile object") else .mesh end
    | $ARGS.positional as $parts
    | ($parts - [.parts[].name]) as $unknown
    | if ($unknown|length) > 0 then error("unknown parts: \($unknown)") else . end
    | (($ref[0] | to_entries[] | ["target", (.key|number), (.value|number)]),
       (.parts[] | select(.name as $name | $parts|index($name)) | .vertices[] | ["include", .]),
       (.vertices[] | ["v", .[0], (.[2]|number), (.[3]|number)]),
       (.faces[] | ["f", .[1][]])) | @tsv
' --args "${parts[@]}" < "$doc" | awk -v filter="${#parts[@]}" '
    function edge(i,j,   h,z) {
        if (y[i] > y[j]) { edge(j,i); return }
        for (h in target) {
            if (h+0 < y[i] || h+0 > y[j]) continue
            if (y[i] == y[j]) z = depth[i] > depth[j] ? depth[i] : depth[j]
            else z = depth[i] + (depth[j]-depth[i])*(h-y[i])/(y[j]-y[i])
            if (!(h in front) || z > front[h]) front[h] = z
        }
    }
    $1=="target" { target[$2]=$3 }
    $1=="include" { include[$2]=1 }
    $1=="v" && (!filter || $2 in include) { y[$2]=$3*1000; depth[$2]=$4*1000 }
    $1=="f" {
        for (i=2; i<=NF; i++) if (!($i in y)) next
        for (i=2; i<=NF; i++) edge($i, $(i==NF ? 2 : i+1))
    }
    END {
        for (h in target) {
            if (!(h in front)) { missing=missing " " h; continue }
            delta=front[h]-target[h]
            total += delta < 0 ? -delta : delta
            printf "%s %.17g\n", h, delta
        }
        if (!length(target)) exit 2
        if (length(missing)) {
            print "no surface at Y mm" missing > "/dev/stderr"
            exit 2
        }
        printf "mean %.17g\n", total/length(target)
    }
') || exit 2

report=$(jq -Rn --argjson inputs "$inputs" '
    [inputs | split(" ")] as $rows
    | {inputs:$inputs, mae_mm:($rows[-1][1]|tonumber),
       signed_mm:($rows[:-1]|map({key:.[0],value:(.[1]|tonumber)})|from_entries)}
' <<< "$result") || exit 2
jq -c . <<< "$report"
if [[ -n $limit ]]; then
    jq -e --argjson limit "$limit" '.mae_mm <= $limit' <<< "$report" >/dev/null
fi
