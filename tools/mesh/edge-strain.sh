#!/usr/bin/env bash
set -euo pipefail
usage() {
    cat <<'HELP'
Usage: edge-strain.sh REST POSED [--part NAME] [--min RATIO] [--max RATIO]
  REST POSED   Two native meshes in metres with the same vertex and face IDs
               and the same ordered loop of vertex IDs on each face.
  --part NAME  Measure only edges with both endpoints in this part on both meshes.
               Default is all edges. Part membership must agree.
  --min RATIO  Lowest allowed posed/rest length ratio (default 0).
  --max RATIO  Highest allowed ratio (default unbounded).
  -h, --help   Show usage.
Print JSON with the number of unique perimeter edges and the shortest and
longest relative lengths, including vertex IDs and lengths in mm.
Exit 0 within inclusive limits, 1 outside limits, 2 on invalid or empty input.
HELP
}
fail() { echo "edge-strain: $*" >&2; exit 2; }
if [[ ${1-} == --help || ${1-} == -h ]]; then usage; exit 0; fi
(( $# >= 2 )) || fail 'expected REST POSED'
rest=$1 posed=$2 part='' lower=0 upper=''
shift 2
while (( $# )); do
    [[ -n ${2-} ]] || fail "expected value for $1"
    case $1 in
        --part) part=$2 ;;
        --min) lower=$2 ;;
        --max) upper=$2 ;;
        *) fail "unknown option $1" ;;
    esac
    shift 2
done
stat -c '%n %y' -- "$rest" "$posed" >&2 || exit 2
report=$(jq -ne --slurpfile rest "$rest" --slurpfile posed "$posed" \
    --arg part "$part" --arg lower "$lower" --arg upper "$upper" '
    def finite: type=="number" and isfinite and (isnan|not);
    def id: finite and .>=0 and floor==.;
    def limit: tonumber | if finite and .>=0 then . else error("invalid ratio") end;
    def mesh:
        if length!=1 then error("expected one document per file") end
        | .[0].mesh
        | if (.vertices|type)!="array" or (.faces|type)!="array" or
             any(.vertices[]; type!="array" or length!=4 or (.[0]|id|not) or any(.[1:][];finite|not))
          then error("invalid mesh or vertex") end
        | INDEX(.vertices[];.[0]) as $v
        | if (.vertices|length)!=($v|length) then error("duplicate vertex") end
        | if any(.faces[]; type!="array" or length!=2 or (.[0]|id|not) or
             (.[1]|type)!="array" or (.[1]|length<3 or length!=(unique|length)) or
             any(.[1][]; (id|not) or $v[tostring]==null))
          then error("invalid face loop") end
        | INDEX(.faces[];.[0]) as $f
        | if (.faces|length)!=($f|length) then error("duplicate face") end
        | (if $part=="" then null else
             [.parts[]|select(.name==$part)] |
             if length!=1 then error("expected one matching part") end
             | .[0].vertices
             | if type!="array" or length!=(unique|length) or any(.[];(id|not) or $v[tostring]==null)
               then error("invalid part vertices") end
             | INDEX(.[];.)
           end) as $members
        | {v:$v,f:$f,members:$members};
    def distance($v;$i;$j):
        $v[$i] as $a | $v[$j] as $b |
        (($a[1]-$b[1]) as $x | ($a[2]-$b[2]) as $y | ($a[3]-$b[3]) as $z |
         ($x*$x+$y*$y+$z*$z)|sqrt)*1000;
    ($lower|limit) as $lo | (if $upper=="" then null else $upper|limit end) as $hi
    | if $hi!=null and $hi<$lo then error("reversed limits") end
    | ($rest|mesh) as $a | ($posed|mesh) as $b
    | if ($a.v|keys)!=($b.v|keys) or $a.f!=$b.f or $a.members!=$b.members
      then error("topology or part mismatch") end
    | [$a.f[][1] | range(length) as $k | [.[ $k-1 ],.[$k]] | sort] | unique
    | [ .[] | (.[0]|tostring) as $i | (.[1]|tostring) as $j
        | select($a.members==null or ($a.members[$i]!=null and $a.members[$j]!=null))
        | distance($a.v;$i;$j) as $r | distance($b.v;$i;$j) as $p
        | if $r==0 or ([$r,$p,$p/$r]|any(.[];finite|not)) then error("invalid edge length") end
        | {vertices:.,rest_mm:$r,posed_mm:$p,ratio:($p/$r)} ]
    | if length==0 then error("no edges measured") end
    | {edges:length,minimum:min_by(.ratio),maximum:max_by(.ratio)}
    | .ok=(.minimum.ratio>=$lo and ($hi==null or .maximum.ratio<=$hi))
') || fail 'measurement failed'
echo "$report"
jq -e .ok <<<"$report" >/dev/null
