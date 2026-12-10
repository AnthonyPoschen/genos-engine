#!/bin/sh
# Run one command as a heavy job: the shared heavy lock, a memory cap,
# low CPU and IO priority.
# Usage: heavy.sh <MemoryMax, e.g. 8G> <cmd...>
# GENOS_HEAVY_LOCK names the lock file (default: the main checkout's
# genos-debug/agents/heavy.lock, found from this worktree).
MEM="$1"; shift
HERE=$(cd "$(dirname "$0")/../../.." && pwd)
case "$HERE" in
*/.claude/worktrees/*) MAIN="${HERE%%/.claude/worktrees/*}" ;;
*) MAIN="$HERE" ;;
esac
LOCK="${GENOS_HEAVY_LOCK:-$MAIN/genos-debug/agents/heavy.lock}"
exec flock "$LOCK" systemd-run --user --wait -q -P -p MemoryMax="$MEM" -p Nice=19 -p IOSchedulingClass=idle --working-directory="$PWD" -- "$@"
