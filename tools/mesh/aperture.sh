#!/usr/bin/env bash
set -euo pipefail
usage() {
    cat <<'HELP'
Usage: aperture.sh DOCUMENT FIXTURE [--mesh-do PATH]
  DOCUMENT   Native mesh in metres.
  FIXTURE    JSON array of {name, part, at:[X,Y,Z]} samples in mm.
             Optional yaw and pitch in degrees (default 0).
             Optional rim and min_mm require recession from a named
             parallel rim sample by at least this many mm. Optional
             max_mm caps that recession to reject distant surfaces.
  --mesh-do  Probe executable (default target/release/examples/mesh_do).
  -h, --help Show usage.
Print first hits and signed recession in mm as JSON. Exit 0 for pass,
1 for missed rays, back faces, wrong parts or shallow samples, 2 for errors.
HELP
}
fail() { echo "aperture: $*" >&2; exit 2; }
files=()
tool=target/release/examples/mesh_do
while (($#)); do
    case $1 in
        -h|--help) usage; exit 0 ;;
        --mesh-do) [[ -n ${2:-} ]] || fail "missing mesh_do path"; tool=$2; shift ;;
        -*) fail "unknown option $1" ;;
        *) files+=("$1") ;;
    esac
    shift
done
((${#files[@]}==2)) || fail 'expected DOCUMENT and FIXTURE'
doc=${files[0]}
fixture=${files[1]}
for file in "$doc" "$fixture"; do stat -c '%n %y' -- "$file" >&2 || exit 2; done
rows=$(jq -ces '
    def identifier: type=="string" and length>0;
    def num: type=="number" and isfinite and (isnan|not);
    if length!=1 or (.[0]|type!="array" or length==0) then error("expected nonempty sample array") else .[0] end
    | map({yaw:0,pitch:0} + .
        | if (.name|identifier) and (.part|identifier) and (.at|type=="array" and length==3 and all(.[];num))
             and (.yaw|num) and (.pitch|num)
             and ((has("rim") or has("min_mm") or has("max_mm") | not)
                  or ((.rim|identifier) and (.min_mm|num and .>0)
                     and ((has("max_mm")|not) or ((.max_mm|num) and .max_mm>=.min_mm))))
             and (keys - ["name","part","at","yaw","pitch","rim","min_mm","max_mm"] == [])
          then . else error("invalid sample: \(.)") end)
    | INDEX(.[];.name) as $index
    | if length!=($index|length) then error("duplicate sample name") else . end
    | map(if .rim then $index[.rim] as $r
          | if $r.rim or $r.pitch!=.pitch or $r.yaw!=.yaw
            then error("expected parallel rim sample for \(.name)") else . end
          else . end)
' "$fixture") || exit 2
hits=$(jq -c 'map({command:"probe",yaw,pitch,center:(.at|map(./1000)),at:[0,0]})' <<<"$rows" |
    "$tool" "$doc" - --no-save --full) || fail 'probe failed'
report=$(jq -ces --argjson rows "$rows" '
    # Camera::axes toward vector. The native ray origins vary by sample,
    # so project hit positions instead of subtracting travel distances.
    def depth($r):
        ($r.yaw*atan2(0;-1)/180) as $y | ($r.pitch*atan2(0;-1)/180) as $p
        | 1000*((.[0]*($y|sin)+.[2]*($y|cos))*($p|cos)+.[1]*($p|sin));
    if length!=1 or (.[0].replies|type!="array" or length!=($rows|length))
    then error("incomplete probe batch") else .[0].replies end
    | [range(length) as $i | .[$i] as $h | $rows[$i] as $r
       | $r + {actual:$h.part,front:$h.front,face:$h.face,
               point_mm:(if $h.hit then $h.point|map(.*1000) else null end),
               depth_mm:(if $h.hit then $h.point|depth($r) else null end),
               ok:($h.hit==true and $h.front==true and $h.part==$r.part)}]
    | INDEX(.[];.name) as $index
    | map(if .rim then $index[.rim] as $r
          | .recess_mm=(if $r.depth_mm and .depth_mm then $r.depth_mm-.depth_mm else null end)
          | .ok=(.ok and $r.ok and .recess_mm>=.min_mm and (.max_mm==null or .recess_mm<=.max_mm))
          else . end)
    | {ok:all(.[];.ok),samples:.}
' <<<"$hits") || exit 2
jq . <<<"$report"
jq -e .ok <<<"$report" >/dev/null
