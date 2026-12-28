#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C

usage() {
    cat <<'HELP'
Usage: profile-error.sh DOCUMENT REFERENCE [--view side|front] [--part NAME]... [--limit MM]
Measure a registered side profile or both borders of a front outline.
  DOCUMENT    Native mesh JSON in metres.
  REFERENCE   JSON object mapping absolute Y to target coordinates, all in mm.
  --view      side (default) expects maximum Z. front expects [min X,max X].
  --part NAME Include only faces within the union of these parts.
  --limit MM  Exit 1 if the mean absolute error exceeds MM.
  -h, --help  Show this text.
Print JSON with input modification times in ns, mean absolute error
(mae_mm) and actual minus target at each height (signed_mm). Front
errors keep the reference order and each border counts equally.
Missing heights or invalid inputs exit 2.
HELP
}

fail() { echo "profile-error: $*" >&2; exit 2; }
parts=()
files=()
limit=
view=side
while (($#)); do
    case "$1" in
        -h|--help) usage; exit 0 ;;
        --view)
            view=${2:-}
            [[ $view == side || $view == front ]] || fail 'expected side or front'
            shift ;;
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
result=$(jq -er --arg view "$view" --slurpfile ref "$ref" '
    def number: tonumber | if isfinite and (isnan|not) then . else error("expected finite number") end;
    def target:
        if $view=="side" then number
        elif type=="array" and length==2 then
            map(number) | if .[0]<=.[1] then .[] else error("reversed front borders") end
        else error("expected [min X,max X]") end;
    if ($ref|length) != 1 or ($ref[0]|type) != "object" or ($ref[0]|length) == 0
    then error("expected nonempty profile object") else .mesh end
    | $ARGS.positional as $parts
    | ($parts - [.parts[].name]) as $unknown
    | if ($unknown|length) > 0 then error("unknown parts: \($unknown)") else . end
    | (if $view=="front" then 1 else 3 end) as $axis
    | (($ref[0] | to_entries[] | ["target", (.key|number), (.value|target)]),
       (.parts[] | select(.name as $name | $parts|index($name)) | .vertices[] | ["include", .]),
       (.vertices[] | ["v", .[0], (.[2]|number), (.[$axis]|number)]),
       (.faces[] | ["f", .[1][]])) | @tsv
' --args "${parts[@]}" < "$doc" | awk -v filter="${#parts[@]}" '
    function edge(i,j,   h,lo,hi) {
        if (y[i] > y[j]) { edge(j,i); return }
        for (h in target) {
            if (h+0 < y[i] || h+0 > y[j]) continue
            if (y[i] == y[j]) {
                lo = depth[i] < depth[j] ? depth[i] : depth[j]
                hi = depth[i] > depth[j] ? depth[i] : depth[j]
            } else lo = hi = depth[i] + (depth[j]-depth[i])*(h-y[i])/(y[j]-y[i])
            if (!(h in maximum) || hi > maximum[h]) maximum[h] = hi
            if (both && (!(h in minimum) || lo < minimum[h])) minimum[h] = lo
        }
    }
    $1=="target" { target[$2]=$NF; both=(NF==4); if (both) low[$2]=$3 }
    $1=="include" { include[$2]=1 }
    $1=="v" && (!filter || $2 in include) { y[$2]=$3*1000; depth[$2]=$4*1000 }
    $1=="f" {
        for (i=2; i<=NF; i++) if (!($i in y)) next
        for (i=2; i<=NF; i++) edge($i, $(i==NF ? 2 : i+1))
    }
    END {
        for (h in target) {
            if (!(h in maximum)) { missing=missing " " h; continue }
            delta=maximum[h]-target[h]
            total += delta < 0 ? -delta : delta
            if (both) {
                left=minimum[h]-low[h]
                total += left < 0 ? -left : left
                printf "%s [%.17g,%.17g]\n", h, left, delta
            } else printf "%s %.17g\n", h, delta
        }
        if (!length(target)) exit 2
        if (length(missing)) {
            print "no surface at Y mm" missing > "/dev/stderr"
            exit 2
        }
        printf "mean %.17g\n", total/(length(target)*(1+both))
    }
') || exit 2

report=$(jq -Rn --argjson inputs "$inputs" '
    [inputs | split(" ")] as $rows
    | {inputs:$inputs, mae_mm:($rows[-1][1]|tonumber),
       signed_mm:($rows[:-1]|map({key:.[0],value:(.[1]|fromjson)})|from_entries)}
' <<< "$result") || exit 2
jq -c . <<< "$report"
if [[ -n $limit ]]; then
    jq -e --argjson limit "$limit" '.mae_mm <= $limit' <<< "$report" >/dev/null
fi
