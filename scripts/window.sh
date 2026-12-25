#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Opens an empty window on a virtual X display and holds that it is there: the CPU build of
# kuid, asked for the desktop surface by the one frame the daemon would send. Then closes the
# daemon's end and holds that kuid leaves with exit 0, with that window open and, run a second
# time, with none ever opened. A third run holds that it leaves when one answer cannot be
# written, with its input still open. No daemon and no graphics card.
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

fail() {
    echo "window: $1" >&2
    cat "$work/err" >&2
    exit 1
}

# Starts kuid with this script holding the daemon's end of its input, on descriptor 3.
start() {
    rm -f "$work/in"
    mkfifo "$work/in"
    WAYLAND_DISPLAY='' "$kuid" < "$work/in" > "$work/out" 2> "$work/err" &
    pid=$!
    exec 3> "$work/in"
}

# Closes the daemon's end, and holds that kuid exits 0 within ten seconds.
leaves() {
    exec 3>&-
    gone "after its input closed $1"
}

# Holds that kuid exits 0 within ten seconds.
gone() {
    for _ in $(seq 100); do
        if ! kill -0 "$pid" 2>/dev/null; then
            local status=0
            wait "$pid" || status=$?
            pid=""
            [ "$status" -eq 0 ] || fail "kuid left with exit $status, $1"
            echo "window: kuid left with exit 0, $1"
            return
        fi
        sleep 0.1
    done
    fail "kuid was still running ten seconds $1"
}

opens() {
    for _ in $(seq 100); do
        kill -0 "$pid" 2>/dev/null || fail "kuid left before a window opened"
        if xwininfo -name "kuid window check" > "$work/window" 2>/dev/null \
            && grep -q 'Map State: IsViewable' "$work/window"; then
            grep -q SurfaceOk "$work/out" || fail "the window opened and the request went unanswered"
            echo "window: open, $(sed -n 's/^ *\(Width\|Height\): /\1 /p' "$work/window" | paste -sd' ')"
            return
        fi
        sleep 0.1
    done
    fail "no window after ten seconds"
}

ask() {
    printf "\\x$(printf %02x $((n & 255)))\\x$(printf %02x $((n >> 8)))\\x00\\x00%s" "$json" >&3
}

start
ask
opens
leaves "with a window open"

start
leaves "with no window ever opened"

# The daemon stops reading: kuid's output is a pipe whose far end is closed before it is asked
# anything, and its input stays open.
rm -f "$work/in" "$work/deaf"
mkfifo "$work/in" "$work/deaf"
WAYLAND_DISPLAY='' "$kuid" < "$work/in" > "$work/deaf" 2> "$work/err" &
pid=$!
exec 3> "$work/in"
exec 4< "$work/deaf"
exec 4<&-
ask
gone "after one answer could not be written"
exec 3>&-
