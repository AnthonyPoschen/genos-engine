#!/usr/bin/env bash
set -euo pipefail

usage() {
    cat <<'HELP'
Usage: scripts/check-joint-speed.sh [LOG]
Read a held_weapon_gates log from LOG or standard input. Check each printed
joint speed change against its printed maximum, even on GATE PASS lines.
Measurements without a maximum are counted separately. Values are rounded
by the engine. Keep the original test result for full precision and other checks.

    set -o pipefail
    cargo test -p genos-scene-program --features mesh --lib -- held_weapon_gates --nocapture 2>&1 |
        scripts/check-joint-speed.sh

Exit 0 within the printed limits, 1 for any excess, 2 for invalid input or
no measurements with a limit. Use -h or --help to show this text.
HELP
}

if (( $# > 1 )); then usage >&2; exit 2; fi
case ${1-} in
    -h|--help) usage; exit 0 ;;
    -*) usage >&2; exit 2 ;;
esac
if (( $# )); then
    if [[ ! -f $1 || ! -r $1 ]]; then
        printf 'Cannot read log %s\n' "$1" >&2
        exit 2
    fi
    exec < "$1"
fi

LC_ALL=C awk '
/^GATE (PASS|FAIL) .*joint speed change / {
    action = $0
    sub(/:.*/, "", action)
    sub(/^.*joint speed change /, "")
    if ($0 ~ /^[0-9]+([.][0-9]+)? deg\/tick \([[:alnum:]_]+ tick [0-9]+\)/) {
        # The AK charging handle reports a peak without its maximum.
        unbounded++
        next
    }
    if ($0 !~ /^[0-9]+([.][0-9]+)? deg\/tick \(at most [0-9]+([.][0-9]+)?; /) {
        print "Invalid speed measurement", action, $0 > "/dev/stderr"
        invalid++
        next
    }
    checked++
    if ($1 + 0 > $5 + 0) {
        exceeded++
        sub(/\),.*/, ")", $0)
        print "EXCESS", action, $0
    }
}
END {
    printf "Joint speed change: %d checked, %d over, %d without a printed limit\n", checked, exceeded, unbounded
    if (invalid || !checked) exit 2
    if (exceeded) exit 1
}'
