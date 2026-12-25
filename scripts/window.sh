#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Opens an empty window on a virtual X display and holds that it is there: the CPU build of
# kuid, asked for the desktop surface by the one frame the daemon would send. No daemon and
# no graphics card.
#
#   scripts/window.sh <path to kuid>
set -euo pipefail
if [ -z "${KUID_WINDOW_DISPLAY:-}" ]; then
    KUID_WINDOW_DISPLAY=1 exec xvfb-run -a "$0" "$@"
fi
kuid="$1"
work="$(mktemp -d)"
pid=""
trap '[ -z "$pid" ] || kill "$pid" 2>/dev/null || true; rm -rf "$work"' EXIT

# A frame is a little-endian u32 length and that many bytes of JSON.
json='{"SurfaceOpen":{"handle":"00000000-0000-4000-8000-000000000001","role":"Background","title":"kuid window check","edge":null,"width":640,"height":400}}'
n=${#json}

mkfifo "$work/in"
WAYLAND_DISPLAY='' "$kuid" < "$work/in" > "$work/out" 2> "$work/err" &
pid=$!
# Held open: the daemon's end closing is not what this checks.
exec 3> "$work/in"
printf "\\x$(printf %02x $((n & 255)))\\x$(printf %02x $((n >> 8)))\\x00\\x00%s" "$json" >&3

fail() {
    echo "window: $1" >&2
    cat "$work/err" >&2
    exit 1
}
for _ in $(seq 100); do
    kill -0 "$pid" 2>/dev/null || fail "kuid left before a window opened"
    if xwininfo -name "kuid window check" > "$work/window" 2>/dev/null \
        && grep -q 'Map State: IsViewable' "$work/window"; then
        grep -q SurfaceOk "$work/out" || fail "the window opened and the request went unanswered"
        echo "window: open, $(sed -n 's/^ *\(Width\|Height\): /\1 /p' "$work/window" | paste -sd' ')"
        exit 0
    fi
    sleep 0.1
done
fail "no window after ten seconds"
