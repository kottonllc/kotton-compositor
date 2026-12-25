#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Draws the desk in kuid on a virtual X display, in each theme, and saves a picture of each:
# desk-light.png and desk-dark.png. The CPU build of kuid is sent the frames the daemon would
# send it, with the pages the desk itself draws, for a person called Marisol. No daemon and no
# graphics card. It needs what `scripts/window.sh` needs, and ImageMagick's `import` and
# `convert`.
#
#   scripts/desk.sh <path to kuid> <folder for the pictures>
set -euo pipefail
width=1280
height=800
if [ -z "${KUID_DESK_DISPLAY:-}" ]; then
    KUID_DESK_DISPLAY=1 exec xvfb-run -a -s "-screen 0 ${width}x${height}x24" "$0" "$@"
fi
kuid="$(realpath "$1")"
mkdir -p "$2"
pictures="$(realpath "$2")"
cd "$(dirname "$0")/.."
work="$(mktemp -d)"
pid=""
trap '[ -z "$pid" ] || kill "$pid" 2>/dev/null || true; rm -rf "$work"' EXIT

fail() {
    echo "desk: $1" >&2
    cat "$work/err" >&2
    exit 1
}

# has <colour> <picture>: whether the picture has more than a few pixels of it.
has() {
    local n
    n="$(convert "$2" -depth 8 txt:- | grep -c "$1" || true)"
    [ "$n" -gt 200 ]
}

# Takes a picture of kuid's window. The window is found first: `import` waits for a click when it
# is given a name that no window has.
look() {
    local id
    id="$(xwininfo -name Kotton 2>/dev/null | sed -n 's/.*Window id: \(0x[0-9a-f]*\).*/\1/p')"
    [ -n "$id" ] && timeout 10 import -silent -window "$id" "$work/seen.png" 2>/dev/null
}

# picture <theme> <ground> <dock>: the last two are the colours to wait for.
picture() {
    local theme="$1" ground="$2" dock="$3"
    cargo run --quiet --locked --manifest-path desk/Cargo.toml --example frames -- \
        "$theme" "$width" "$height" Marisol > "$work/frames"
    rm -f "$work/in"
    mkfifo "$work/in"
    WAYLAND_DISPLAY='' "$kuid" < "$work/in" > "$work/out" 2> "$work/err" &
    pid=$!
    exec 3> "$work/in"
    cat "$work/frames" >&3
    for _ in $(seq 60); do
        kill -0 "$pid" 2>/dev/null || fail "kuid left before the $theme desk was drawn"
        if look && has "$ground" "$work/seen.png" && has "$dock" "$work/seen.png"; then
            # The dock's words come with its ground, and a window opens over a few frames.
            sleep 1
            look || fail "the $theme desk went away"
            cp "$work/seen.png" "$pictures/desk-$theme.png"
            echo "desk: $pictures/desk-$theme.png, $(identify -format '%wx%h' "$work/seen.png")"
            exec 3>&-
            wait "$pid" || true
            pid=""
            return
        fi
        sleep 0.5
    done
    fail "no $theme desk after thirty seconds"
}

picture light '#1F4A3F' '#173A31'
picture dark '#0E211C' '#0A1915'
