#!/usr/bin/env bash
set -euo pipefail
probe="$(dirname "$0")/ear-relief.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cat >"$tmp/head" <<'JSON'
{"mesh":{"vertices":[[1,0.01,0,0],[2,0.02,0.01,0],[3,0.01,0,0.01],
[4,0.03,0,0],[5,0.03,0.01,0],[6,0.03,0,0.01],
[7,-0.02,0,0],[8,-0.02,0.01,0],[9,-0.02,0,0.01]],
"faces":[[1,[1,2,3]],[2,[4,5,6]],[3,[7,8,9]]],
"parts":[{"name":"skin","vertices":[1,2,3,7,8,9]}]}}
JSON
echo '{"bowl":[1,2],"rim":[4,2]}' >"$tmp/marks"
run() { "$probe" "$tmp/head" "$tmp/marks" "$@"; }
[[ $(run | tail -1) == $'rim\t30.000\t0.000' ]]
[[ $(run --part skin | tail -1) == $'rim\t14.000\t3.000' ]]
[[ $(run --side right | tail -1) == $'rim\t20.000\t0.000' ]]
echo '{"bowl":[15,2]}' >"$tmp/marks"
rc=0
run || rc=$?
test "$rc" = 2
