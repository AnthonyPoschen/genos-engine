#!/bin/sh
# Lit renders of a mesh document through the editor's GPU viewer (the real
# renderer with the environment light and ambient specular), on a private
# headless Weston with lavapipe: no window on the desktop.
#
# Usage (from the repository root, after
# `cargo build --release -p genos-editor`):
#   tools/character/soldier_tex/render.sh DOC.gmesh VIEWS.txt OUT_DIR [SIZE]
#
# VIEWS.txt: one view per line, "name<TAB>viewer_view JSON", for example
#   front	{"target":[0,0.95,0],"yaw":0,"pitch":0.05,"distance":2.6,"wear":{"top":"blouse"}}
# Each view is one editor run (--frames GENOS_FRAMES, default 40); it writes OUT_DIR/<name>.png.
# SIZE is WxH (default 512x768). Each run is capped at 8 GB (GENOS_RENDER_MEM; a close-up of the five atlases peaks near 6.1 GB) and runs at
# low CPU and IO priority, one at a time.
set -e
DOC=$1
VIEWS=$2
OUT=$3
SIZE=${4:-512x768}
EDITOR=${GENOS_EDITOR:-target/release/genos-editor}
mkdir -p "$OUT"
SOCK=genos-tex-$$
LVP=/usr/share/vulkan/icd.d/lvp_icd.json
weston --backend=headless --socket=$SOCK --width=1600 --height=1200 --idle-time=0 >"$OUT/weston.log" 2>&1 &
WPID=$!
trap 'kill $WPID 2>/dev/null' EXIT
sleep 2
TAB=$(printf '\t')
while IFS="$TAB" read -r NAME VIEW; do
	[ -z "$NAME" ] && continue
	case "$NAME" in \#*) continue ;; esac
	D="$OUT/run_$NAME"
	mkdir -p "$D"
	systemd-run --user --wait -q -P -p MemoryMax=${GENOS_RENDER_MEM:-8G} -p MemorySwapMax=0 -p Nice=19 -p IOSchedulingClass=idle \
		--setenv=WAYLAND_DISPLAY=$SOCK --setenv=XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" \
		--setenv=VK_DRIVER_FILES=$LVP --setenv=VK_ICD_FILENAMES=$LVP \
		--working-directory="$PWD" -- \
		"$EDITOR" --headless --viewer-gpu --size "$SIZE" --frames "${GENOS_FRAMES:-40}" --mcp-port 0 --out "$D" \
		--drive "{\"do\":\"open_file\",\"path\":\"$DOC\"}" \
		--drive "{\"do\":\"viewer_view\",\"bones\":false,\"checks\":false}" \
		--drive "$(printf '%s' "$VIEW" | sed 's/^{/{"do":"viewer_view",/')" >"$D/log.txt" 2>&1 || echo "view $NAME failed (see $D/log.txt)"
	if [ -f "$D/editor.png" ]; then mv "$D/editor.png" "$OUT/$NAME.png"; echo "$OUT/$NAME.png"; fi
done <"$VIEWS"
