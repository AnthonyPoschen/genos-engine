#!/usr/bin/env bash
set -euo pipefail
usage() {
    cat <<'HELP'
Usage: face-section.sh DOCUMENT FIXTURE [--inner MM] [--outer MM] [--mesh-do PATH]
  DOCUMENT   Native mesh in metres, facing +Z.
  FIXTURE    Frontal aperture.sh samples in mm. For each Y include X=0,
             paired +X and -X positions and both requested distances.
  --inner    First distance from X=0 in mm (default 15).
  --outer    Second, greater distance in mm (default 25).
  --mesh-do  Probe executable (default target/release/examples/mesh_do).
  -h, --help Show usage.
Print JSON rows with both sides, signed depth drops and slopes. Positive
drop means recession away from the centre. Exit 0 for a complete report,
1 for failed aperture checks and 2 for invalid input or execution errors.
HELP
}
fail() { echo "face-section: $*" >&2; exit 2; }
if [[ ${1-} == --help || ${1-} == -h ]]; then usage; exit 0; fi
(( $# >= 2 )) || fail 'expected DOCUMENT and FIXTURE'
doc=$1 fixture=$2 inner=15 outer=25 tool=target/release/examples/mesh_do
shift 2
while (($#)); do
    [[ -n ${2-} ]] || fail "missing value for $1"
    case $1 in
        --inner) inner=$2 ;;
        --outer) outer=$2 ;;
        --mesh-do) tool=$2 ;;
        *) fail "unknown option $1" ;;
    esac
    shift 2
done
limits=$(jq -cne --arg a "$inner" --arg b "$outer" '
    [($a|tonumber),($b|tonumber)] |
    select(all(.[]; isfinite and (isnan|not)) and .[0]>0 and .[1]>.[0])
') || fail 'expected 0 < inner < outer in mm'
status=0
hits=$("$(dirname "$0")/aperture.sh" "$doc" "$fixture" --mesh-do "$tool") || status=$?
if ((status != 0)); then
    if [[ -n $hits ]]; then jq -c '.samples[] | select(.ok|not)' <<<"$hits" >&2; fi
    exit "$status"
fi
jq -e --argjson limits "$limits" '
    ($limits | .[0]) as $a | ($limits | .[1]) as $b |
    def at_x($x): first(.[]|select(.x==$x)|.z) // error("missing distance \($x) mm");
    def side($sign):
        map({x:(.at[0]*$sign), z:.depth_mm}) | map(select(.x>=0)) | sort_by(.x) as $p
        | [$p | range(1;length) as $i
            | .[$i-1] as $l | .[$i] as $r
            | {from_mm:$l.x,to_mm:$r.x,drop_mm:($l.z-$r.z),
               slope:(($l.z-$r.z)/($r.x-$l.x))}] as $segments
        | {centre_drop_mm:($p|at_x(0)-at_x($a)),drop_mm:($p|at_x($a)-at_x($b)),
           steepest:($segments|max_by(.slope|fabs)), segments:$segments};
    def row:
        .[0].at[1] as $y | map(.at[0]) as $x
        | if ($x|unique|length)!=length or ($x|sort)!=($x|map(-.)|sort) then
            error("need unique mirrored samples at Y=\($y)")
          else {y_mm:$y, negative:side(-1),positive:side(1)} end;
    if any(.samples[]; .yaw!=0 or .pitch!=0) then error("expected frontal samples") else
      {inner_mm:$a,outer_mm:$b,rows:(.samples|group_by(.at[1])|map(row))}
    end
' <<<"$hits" || exit 2
