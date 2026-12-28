#!/usr/bin/env bash
set -euo pipefail
probe="$(dirname "$0")/profile-error.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cat > "$tmp/head" <<'JSON'
{"mesh":{"vertices":[[1,0,0,0],[2,0,0.01,0.01],[3,0,0,0.002],[4,0,0.005,0.04]],
"faces":[[1,[1,2,3]],[2,[1,4,2]]],"parts":[{"name":"face","vertices":[1,2,3]}]}}
JSON
echo '{"0":3,"5":8,"10":7}' > "$tmp/ref"
run() { "$probe" "$tmp/head" "$tmp/ref" --part face "$@"; }
run --limit 2 | jq -e '.mae_mm == 2 and .signed_mm == {"0":-1,"5":-2,"10":3}'
status=0
run --limit 1.99 >/dev/null || status=$?
test "$status" = 1
echo '{"11":0}' > "$tmp/ref"
status=0
run || status=$?
test "$status" = 2

cat > "$tmp/head" <<'JSON'
{"mesh":{"vertices":[[1,-0.004,0,0],[2,0.008,0,0],[3,0.002,0.01,0],[4,0.05,0,0]],
"faces":[[1,[1,2,3]],[2,[1,4,3]]],"parts":[{"name":"face","vertices":[1,2,3]}]}}
JSON
echo '{"0":[-3,5],"5":[1,7]}' > "$tmp/ref"
run --view front --limit 2 | jq -e '.mae_mm == 2 and .signed_mm == {"0":[-1,3],"5":[-2,-2]}'
status=0
run --view front --limit 1.99 >/dev/null || status=$?
test "$status" = 1
for invalid in '{"0":[4,1]}' '{"0":2}' '{"11":[0,1]}'; do
    echo "$invalid" > "$tmp/ref"
    status=0
    run --view front || status=$?
    test "$status" = 2
done
