#!/usr/bin/env bash
set -euo pipefail
usage() {
    cat <<'HELP'
Usage: eye-span.sh DOCUMENT GLOBE X_MM Y_MM [--skin PART] [--step MM] [--mesh-do PATH]
  DOCUMENT   Native head in metres, facing +Z.
  GLOBE      Part expected at the pupil centre.
  X_MM Y_MM  Pupil centre in model millimetres.
  --skin     Part expected just outside the globe (default face).
  --step     Sample pitch in mm (default 0.25). Scan 80 steps each way.
  --mesh-do  Native probe binary (default target/release/examples/mesh_do).
  -h, --help Show usage.
Measure the continuous visible globe across the pupil row and column.
JSON gives signed model-axis offsets and spans in mm. Exit 0 on success,
1 for a hidden centre or unbracketed edge, 2 for input or execution errors.
HELP
}
fail() { echo "eye-span: $*" >&2; exit 2; }
if [[ ${1-} == --help || ${1-} == -h ]]; then usage; exit 0; fi
(( $# >= 4 )) || fail 'expected DOCUMENT GLOBE X_MM Y_MM'
doc=$1 globe=$2 x=$3 y=$4
shift 4
skin=face step=0.25 tool=target/release/examples/mesh_do
while (($#)); do
    [[ -n ${2-} ]] || fail "missing value for $1"
    case $1 in
        --skin) skin=$2 ;;
        --step) step=$2 ;;
        --mesh-do) tool=$2 ;;
        *) fail "unknown option $1" ;;
    esac
    shift 2
done
[[ -n $globe && $globe != "$skin" ]] || fail 'expected distinct globe and skin parts'
stat -c '%n %y' -- "$doc" >&2 || exit 2
params=$(jq -cn --arg x "$x" --arg y "$y" --arg step "$step" '
    def number: tonumber | select(isfinite and (isnan|not));
    {x:($x|number),y:($y|number),step:($step|number|select(.>0))}' -e) || fail 'expected finite coordinates and a positive step'
report=$(jq -c '
    def ray($i;$j): {command:"probe",yaw:0,pitch:0,at:[0,0],
        center:[(.x+$i*.step)/1000,(.y+$j*.step)/1000,0]};
    [ray(0;0), (range(1;81) as $i | ray(-$i;0),ray($i;0),ray(0;-$i),ray(0;$i))]
' <<<"$params" | "$tool" "$doc" - --no-save --full |
jq -ces --argjson p "$params" --arg globe "$globe" --arg skin "$skin" '
    if length!=1 or (.[0].replies|type!="array" or length!=321)
    then error("incomplete probe batch") else .[0].replies end
    | def sees($part): .hit==true and .front==true and .part==$part;
      def edge($dir;$sign):
        first(range(80) as $i | .[1+$dir+4*$i] | select(sees($globe)|not)
              | if sees($skin) then $sign*($i+0.5)*$p.step else null end) // null;
      {globe:$globe,skin:$skin,centre_mm:[$p.x,$p.y],step_mm:$p.step,centre_hit:.[0].part}
      + (if (.[0]|sees($globe)) then
           {offset_mm:{left:edge(0;-1),right:edge(1;1),bottom:edge(2;-1),top:edge(3;1)}}
         else {offset_mm:null} end)
      | if .offset_mm and (.offset_mm|all(.[]; .!=null))
        then . + {ok:true,width_mm:(.offset_mm.right-.offset_mm.left),height_mm:(.offset_mm.top-.offset_mm.bottom)}
        else . + {ok:false} end
') || fail 'measurement failed'
jq . <<<"$report"
jq -e .ok <<<"$report" >/dev/null
