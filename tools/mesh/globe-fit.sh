#!/usr/bin/env bash
set -euo pipefail
usage() {
    cat <<'HELP'
Usage: globe-fit.sh DOCUMENT GLOBE X_MM Y_MM Z_MM RADIUS_MM [--tolerance MM]
  DOCUMENT   Native mesh in metres.
  GLOBE      Part containing only the eyeball surface.
  X_MM Y_MM Z_MM   Rotation centre in model millimetres.
  RADIUS_MM  Expected positive radius in mm.
  --tolerance MM  Maximum absolute vertex radius error in mm (default 0.01).
  -h, --help Show usage.
Print JSON for the vertex radii about the specified pivot. Exit 0 if all
are within tolerance, 1 outside tolerance, 2 for invalid input or errors.
This does not test faces, lid clearance or motion.
HELP
}
fail() { echo "globe-fit: $*" >&2; exit 2; }
if [[ ${1-} == --help || ${1-} == -h ]]; then usage; exit 0; fi
(( $# == 6 || $# == 8 )) || fail 'expected document, globe, centre, radius and optional tolerance'
[[ -n $2 ]] || fail 'missing globe name'
if (( $# == 8 )); then [[ $7 == --tolerance ]] || fail "unknown option $7"; fi
stat -c '%n %y' -- "$1" >&2 || exit 2
report=$(jq -ces --arg globe "$2" --arg x "$3" --arg y "$4" --arg z "$5" \
    --arg radius "$6" --arg tolerance "${8-0.01}" '
    def valid: type=="number" and isfinite and (isnan|not);
    def mm: tonumber | if valid then . else error("expected finite mm") end;
    ([$x,$y,$z]|map(mm)) as $centre
    | ($radius|mm) as $r | ($tolerance|mm) as $t
    | if $r<=0 or $t<0 then error("expected positive radius and nonnegative tolerance") end
    | if length!=1 then error("expected one document") end
    | .[0].mesh
    | [.parts[] | select(.name==$globe)] as $parts
    | if ($parts|length)!=1 then error("expected exactly one matching part") end
    | $parts[0].vertices as $ids
    | if ($ids|type)!="array" or ($ids|length)==0 or ($ids|unique|length)!=($ids|length)
         or any($ids[]; (valid|not) or floor!=.)
      then error("expected nonempty list of unique vertex ids") end
    | INDEX($ids[]; .) as $want
    | [.vertices[] | select($want[.[0]|tostring]!=null)
       | if length!=4 or (.[0]|valid|not) or any(.[1:][];valid|not)
         then error("invalid globe vertex") end
       | . as $v
       | ([range(3) as $i | ($v[$i+1]*1000-$centre[$i]) as $d | $d*$d] | add | sqrt) as $distance
       | if ($distance|valid|not) then error("invalid distance") end
       | {vertex:$v[0],radius:$distance}] as $samples
    | if ($samples|map(.vertex)|sort)!=($ids|sort) then error("missing or repeated globe vertices") end
    | ($samples|min_by(.radius)) as $lo | ($samples|max_by(.radius)) as $hi
    | ([$r-$lo.radius,$hi.radius-$r]|max) as $err
    | {globe:$globe,centre_mm:$centre,radius_mm:$r,tolerance_mm:$t,vertices:($ids|length),
       min_radius_mm:$lo.radius,min_vertex:$lo.vertex,max_radius_mm:$hi.radius,max_vertex:$hi.vertex,
       max_abs_error_mm:$err,ok:($err<=$t)}
' < "$1") || fail 'measurement failed'
jq . <<<"$report"
jq -e .ok <<<"$report" >/dev/null
