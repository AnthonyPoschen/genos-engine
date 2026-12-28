#!/usr/bin/env bash
set -euo pipefail
usage() {
    cat <<'HELP'
Usage: portrait-regression.sh BASELINE CANDIDATE FIXTURE [--ears LANDMARKS] [--mesh-do PATH]
  BASELINE CANDIDATE  Registered native heads in metres, facing +Z.
  FIXTURE             JSON settings and sample paths relative to this file.
  --ears LANDMARKS    Require both candidate ears to pass ear-relief.sh ordering.
  --mesh-do PATH      Probe executable (default target/release/examples/mesh_do).
  -h, --help          Show help.
Print JSON of rest-pose checks. Exit 0 for pass, 1 for a failed measurement,
2 for invalid inputs or execution errors. See docs/systems/mesh-kernel.md.
HELP
}
fail() { echo "portrait-regression: $*" >&2; exit 2; }
if [[ ${1:-} == --help || ${1:-} == -h ]]; then usage; exit 0; fi
(( $# >= 3 )) || fail 'expected BASELINE CANDIDATE FIXTURE'
base=$1 head=$2 fixture=$3
shift 3
tool=target/release/examples/mesh_do ears=
while (($#)); do
    [[ -n ${2:-} ]] || fail "missing value for $1"
    case $1 in
        --ears) ears=$2 ;;
        --mesh-do) tool=$2 ;;
        *) fail "unknown option $1" ;;
    esac
    shift 2
done
dir=$(dirname "$0")
ref=$(dirname "$fixture")
cfg=$(jq -ces '
    def num: type=="number" and isfinite and (isnan|not);
    def pos: num and .>0;
    def name: type=="string" and length>0;
    select(length==1) | .[0] |
    select((.apertures|name) and (.sections|name) and (.skin|name)
        and (.aperture_count|pos) and (.section_count|pos)
        and (.step_mm|pos) and (.radius_tolerance_mm|num and .>=0)
        and (.max_change_mm|num and .>=0)
        and (.columns_mm|type=="array" and all(.[];num) and min<0 and max>0)
        and (.eyes|type=="array" and length==2 and (map(.part)|unique|length)==2
          and all(.[]; (.part|name) and (.radius_mm|pos)
           and (.centre_mm|type=="array" and length==3 and all(.[];num)))))
' "$fixture") || fail 'invalid portrait fixture'
setting() { jq -r "$1" <<<"$cfg"; }
apertures="$ref/$(setting .apertures)"
sections="$ref/$(setting .sections)"
jq -ne --argjson c "$cfg" --slurpfile a "$apertures" --slurpfile s "$sections" '
    ($a|length)==1 and ($s|length)==1 and ($a[0]|length)==$c.aperture_count
    and ($s[0]|length)==$c.section_count and ([$a[0][]|select(.rim)|.rim]|unique|length)>=2
    and ([$a[0][].part] as $names | ($c.eyes|map(.part)-$names)==[])
    and all($s[0][]; .part==$c.skin and (.yaw//0)==0 and (.pitch//0)==0)
    and ($s[0]|group_by(.at[1])|length>=3 and all(.[];
      map(.at[0])|length>=5 and index(0)!=null and sort==([.[]|-.]|unique)))' >/dev/null ||
    fail 'incomplete coverage'
tmp=$(mktemp -d) || fail 'cannot create scratch directory'
trap 'rm -rf "$tmp"' EXIT
if [[ -n $ears ]]; then
    for side in left right; do
        "$dir/ear-relief.sh" "$head" "$ears" --side "$side" |
        jq -Rse --arg side "$side" '
            split("\n")[1:] | map(select(length>0) | split("\t") |
                {key:.[0],value:(.[1]|tonumber)}) | from_entries as $z |
            [["helix","scapha"],["upper_branch","fossa"],["lower_branch","fossa"],
             ["tragus","notch"],["antitragus","notch"],["tragus","bowl"],["antitragus","bowl"]]
            | map(. as [$a,$b] | if $z[$a]==null or $z[$b]==null then error("missing ear landmarks")
                else {side:$side,high:$a,low:$b,relief_mm:($z[$a]-$z[$b]),ok:($z[$a]>$z[$b])} end)
        ' >>"$tmp/ears" || fail "cannot measure $side ear"
    done
else
    echo '[]' >"$tmp/ears"
fi
measure() {
    local out=$1
    shift
    "$@" >"$out" || { [[ $? == 1 ]] && jq -e '.ok==false' "$out" >/dev/null || exit 2; }
}
skin=$(setting .skin)
step=$(setting .step_mm)
columns=$(setting '.columns_mm|join(",")')
tolerance=$(setting .radius_tolerance_mm)
measure_head() {
    local doc=$1 out=$2 i part x y z radius
    measure "$out.a" "$dir/aperture.sh" "$doc" "$apertures" --mesh-do "$tool"
    measure "$out.s" "$dir/aperture.sh" "$doc" "$sections" --mesh-do "$tool"
    for i in 0 1; do
        part=$(setting ".eyes[$i].part")
        read -r x y z radius <<<"$(setting ".eyes[$i]|[.centre_mm[],.radius_mm]|@tsv")"
        measure "$out.g$i" "$dir/globe-fit.sh" "$doc" "$part" "$x" "$y" "$z" "$radius" --tolerance "$tolerance"
        measure "$out.e$i" "$dir/eye-span.sh" "$doc" "$part" "$x" "$y" --skin "$skin" --step "$step" --columns "$columns" --mesh-do "$tool"
    done
    jq -es 'select(length==6) | {apertures:.[0], sections:.[1], globes:.[2:4],eyes:.[4:6]}' \
        "$out.a" "$out.s" "$out.g0" "$out.g1" "$out.e0" "$out.e1" >"$out"
}
measure_head "$base" "$tmp/base" &
pid=$!
status=0
measure_head "$head" "$tmp/head" &
candidate=$!
wait "$pid" || status=2
wait "$candidate" || status=2
((status==0)) || fail 'measurement failed'
jq -es --argjson c "$cfg" --slurpfile ears "$tmp/ears" '
    def metrics:
        [.apertures.samples[],.sections.samples[] |
          {name:.name,value:.depth_mm,ok:.ok},(select(.rim)|{name:(.name+"/recess"),value:.recess_mm,ok:.ok})]
        + [.eyes[] | . as $e |
           ((["left","right","top","bottom"][] as $k |
             {name:($e.globe+"/"+$k),value:$e.offset_mm[$k],ok:$e.ok}),
            (.columns[] | . as $col | ["top_mm","bottom_mm"][] as $k |
             {name:"\($e.globe)/\($col.x_offset_mm)/\($k)",value:$col[$k],ok:$col.ok}))];
    (.[0]|metrics) as $a | (.[1]|metrics) as $b |
    [range($a|length) as $i | $a[$i] as $before | $b[$i] as $after |
      (if $before.ok and $after.ok then ($after.value-$before.value) else null end) as $d |
      {name:$before.name,baseline_mm:$before.value,candidate_mm:$after.value,delta_mm:$d,
       ok:($d!=null and ($d|fabs)<=$c.max_change_mm+1e-9)}] as $checks |
    ($ears|add) as $ear |
    {ok:(all(.[]; .globes|all(.[];.ok)) and all($checks[];.ok) and all($ear[];.ok)),
     globes:{baseline:.[0].globes,candidate:.[1].globes},ears:$ear,
     max_change_mm:$c.max_change_mm,measurements:$checks}
' "$tmp/base" "$tmp/head" >"$tmp/report" || fail 'invalid report'
cat "$tmp/report"
jq -e .ok "$tmp/report" >/dev/null
