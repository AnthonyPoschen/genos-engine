#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C
usage() {
    cat <<'HELP'
Usage: ear-relief.sh DOCUMENT LANDMARKS [--part NAME]... [--side left|right]
  DOCUMENT    Native mesh JSON, metres, +X anatomical left.
  LANDMARKS   JSON object mapping label to [Y mm,Z mm], including bowl.
  --part      Include only whole faces from the named parts (default all).
  --side      Probe from anatomical left or right (default left).
  --help      Print this help.
Print label, lateral depth in mm and relief relative to the bowl in mm.
Each ray keeps the first hit from outside. Exit 2 for missing samples.
HELP
}
fail() { echo "ear-relief: $*" >&2; exit 2; }
parts=()
files=()
side=left
while (($#)); do
    case "$1" in
        --help|-h) usage; exit 0 ;;
        --part) [[ -n ${2:-} ]] || fail 'missing part'; parts+=("$2"); shift ;;
        --side) side=${2:-}; [[ $side == left || $side == right ]] || fail 'expected left or right'; shift ;;
        -*) fail "unknown option $1" ;;
        *) files+=("$1") ;;
    esac
    shift
done
(("${#files[@]}" == 2)) || { usage >&2; exit 2; }
doc=${files[0]}
ref=${files[1]}
for file in "$doc" "$ref"; do
    stat -c '%n %y' -- "$file" >&2 || exit 2
done
jq -er --slurpfile ref "$ref" '
    def finite_number: type=="number" and isfinite and (isnan|not);
    if ($ref|length)!=1 or ($ref[0]|type)!="object" or ($ref[0]|has("bowl")|not)
    then error("expected a landmark object including bowl") else .mesh end
    | $ARGS.positional as $parts
    | if ($parts - [.parts[].name] | length)>0 then error("unknown part") else . end
    | (($ref[0] | to_entries[] |
        if (.key|test("^[a-zA-Z0-9_-]+$")) and (.value|type=="array" and length==2 and all(.[];finite_number))
        then ["ray",.key,.value[]] else error("invalid landmark") end),
       (.parts[] | select(.name as $name | $parts|index($name)) | .vertices[] | ["part",.]),
       (.vertices[] | ["v",.[]]), (.faces[] | ["f",.[1][]])) | @tsv
' --args "${parts[@]}" < "$doc" | awk -v filter="${#parts[@]}" -v side="$side" '
function triangle(a,b,c,  dy,dz,ey,ez,det,k,u,w,d) {
    dy=y[b]-y[a]; dz=z[b]-z[a]; ey=y[c]-y[a]; ez=z[c]-z[a]
    det=dy*ez-dz*ey
    if (det==0) return
    for(k in height){
        u=((height[k]-y[a])*ez-(depth[k]-z[a])*ey)/det
        if(u < -1e-9 || u > 1.000000001) continue
        w=(dy*(depth[k]-z[a])-dz*(height[k]-y[a]))/det
        if(w < -1e-9 || w+u > 1.000000001) continue
        d=(1-u-w)*x[a]+u*x[b]+w*x[c]
        if(d>0 && (!(k in first) || first[k]<d)) first[k]=d
    }
}
$1=="ray" {order[++count]=$2; height[$2]=$3; depth[$2]=$4}
$1=="part" {keep[$2]=1}
$1=="v" && (!filter || $2 in keep) {x[$2]=$3*(side=="left"?1000:-1000); y[$2]=$4*1000; z[$2]=$5*1000}
$1=="f" {
    for(i=2;i<=NF;i++) if(!($i in x)) next
    for(i=3;i<NF;i++) triangle($2,$i,$(i+1))
}
END {
    if(!count) exit 2
    for(k in height) if(!(k in first)){print "no hit at " k > "/dev/stderr"; exit 2}
    print "landmark\tdepth_mm\trelief_mm"
    for(i=1;i<=count;i++){k=order[i]; printf "%s\t%.3f\t%.3f\n",k,first[k],first[k]-first["bowl"]}
}' || exit 2
