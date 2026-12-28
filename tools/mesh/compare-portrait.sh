#!/usr/bin/env bash
set -euo pipefail

usage() {
    cat <<'HELP'
Usage: compare-portrait.sh BEFORE AFTER [--before-part NAME=PART]... [--after-part NAME=PART]...
  BEFORE, AFTER   Files from portrait-depth --json with the same registered targets.
  --before-part   Expected front or rear hit for one BEFORE landmark (default face).
  --after-part    Same for AFTER. Quote names with spaces. Repeat for other names.
  -h, --help      Show this text.
JSON groups outline, rear, paired and estimate rows separately. Each axis gives
signed before and after errors in mm and improvement = |before| - |after|.
Negative improvement means a regression. Exit 0 on comparison, 2 on invalid input.
HELP
}

fail() { echo "compare-portrait: $*" >&2; exit 2; }
files=()
before=()
after=()
while (($#)); do
    case $1 in
        -h|--help) usage; exit 0 ;;
        --before-part|--after-part)
            [[ ${2-} =~ ^[^=]+=[^=]+$ ]] || fail "$1 needs NAME=PART"
            if [[ $1 == --before-part ]]; then before+=("$2"); else after+=("$2"); fi
            shift ;;
        -*) fail "unknown option $1" ;;
        *) files+=("$1") ;;
    esac
    shift
done
((${#files[@]} == 2)) || fail "expected BEFORE and AFTER"
for file in "${files[@]}"; do [[ -f $file ]] || fail "missing $file"; done
btime=$(date -r "${files[0]}" +%s%N) || exit 2
atime=$(date -r "${files[1]}" +%s%N) || exit 2

jq -ne --slurpfile b "${files[0]}" --slurpfile a "${files[1]}" \
    --arg btime "$btime" --arg atime "$atime" --argjson count "${#before[@]}" '
    def finite: type=="number" and isfinite and (isnan|not);
    def paired: .kind=="paired" or .kind=="estimate";
    def check($which; $args):
        if length!=1 or (.[0]|type!="array" or length==0)
        then error("\($which): expected one nonempty array") else .[0] end
        | INDEX(.[]; .name) as $rows
        | if length!=($rows|length) then error("\($which): duplicate landmark") else . end
        | (reduce $args[] as $arg ({};
            ($arg|split("=")) as [$key,$part]
            | if ($rows[$key]==null or has($key)) then error("unknown or repeated override: \($key)")
              else .[$key]=$part end)) as $parts
        | map(($parts[.name] // "face") as $want
            | if (.name|type!="string" or length==0) or
                 (.kind!="outline" and .kind!="rear" and (paired|not)) or
                 (all(.x,.y,.dy,.target,.z,.delta; finite)|not) or
                 (if paired then (.side_delta|finite|not) else .side_delta!=null end)
              then error("\($which): invalid or missing measurement for \(.name)")
              elif ((.z-.target-.delta)|fabs)>1e-8 then error("\($which): inconsistent depth for \(.name)")
              elif .part!=$want then error("\($which): \(.name) hit \(.part), expected \($want)")
              else . end)
        | INDEX(.[]; .name);
    def target: {kind,x,y,dy,target};
    def axis($x;$y): {before:$x,after:$y,improvement:(($x|fabs)-($y|fabs))};
    ($b|check("before"; $ARGS.positional[:$count])) as $old
    | ($a|check("after"; $ARGS.positional[$count:])) as $new
    | if ($old|keys)!=($new|keys) then error("landmark sets differ") else . end
    | reduce ($old|keys[]) as $name (
        {mtime_ns:{before:$btime,after:$atime},outline:[],rear:[],paired:[],estimate:[]};
        $old[$name] as $p | $new[$name] as $q
        | if ($p|target)!=($q|target) then error("\($name): registered targets differ") else . end
        | .[$p.kind] += [{name:$name,depth_mm:axis($p.delta;$q.delta)}
            + (if ($p|paired) then {side_mm:axis($p.side_delta;$q.side_delta)} else {} end)])
' --args "${before[@]}" "${after[@]}" || exit 2
