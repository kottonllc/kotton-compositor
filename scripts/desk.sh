#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Draws the desk in kuid on a virtual X display, in each theme, and saves a picture of each:
# desk-light.png and desk-dark.png. Then the card that asks before a file is opened in another
# program, over an app's window on that desk: outside-card-light.png and outside-card-dark.png.
# The CPU build of kuid is sent the frames the daemon would send it, with the pages the desk
# itself draws, for a person called Marisol. No daemon and no graphics card. It needs what `scripts/window.sh` needs, and ImageMagick's `import` and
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

# ask <json>: sends one frame, a little-endian u32 length and that many bytes.
ask() {
    local json="$1"
    local n=${#json}
    printf "\\x$(printf %02x $((n & 255)))\\x$(printf %02x $((n >> 8)))\\x00\\x00%s" "$json" >&3
}

# card <theme> <ground>: opens a window over the desk that is drawn, raises the card for it, and
# takes its picture once the desk is dimmed.
card() {
    local theme="$1" ground="$2" app='"handle":"00000000-0000-4000-8000-000000000003"' page
    ask "{\"SurfaceOpen\":{$app,\"role\":\"Window\",\"title\":\"Files\",\"edge\":null,\"width\":860,\"height\":520}}"
    page='<html><head><style>body{margin:0;padding:24px;font:16px sans-serif;background:#fbfaf6;color:#1b1b18}
        @media (prefers-color-scheme:dark){body{background:#16201d;color:#e8e6df}}</style></head>
        <body>Letter to Zoe.docx</body></html>'
    ask "{\"SurfaceCommit\":{$app,\"patch\":\"$({ printf '\x01'; printf '%s' "$page"; } | base64 -w0)\"}}"
    ask "{\"OutsideRaise\":{\"id\":1,$app,\"name\":\"Letter to Zoe.docx\",\"path\":\"/none/Letter to Zoe.docx\",\"how\":\"Default\"}}"
    # It is in the window a frame after it is drawn, and then the desk's corner is dimmed.
    for _ in $(seq 60); do
        kill -0 "$pid" 2>/dev/null || fail "kuid left before the $theme card was drawn"
        if grep -q 'raster:.* note' "$work/err" && look \
            && [ "#$(convert "$work/seen.png" -depth 8 -format '%[hex:p{4,4}]' info:)" != "$ground" ]; then
            sleep 1
            look || fail "the $theme card went away"
            cp "$work/seen.png" "$pictures/outside-card-$theme.png"
            echo "desk: $pictures/outside-card-$theme.png"
            return
        fi
        sleep 0.5
    done
    fail "no $theme card after thirty seconds"
}

# picture <theme> <ground> <dock>: the last two are the colours to wait for.
picture() {
    local theme="$1" ground="$2" dock="$3"
    cargo run --quiet --locked --manifest-path desk/Cargo.toml --example frames -- \
        "$theme" "$width" "$height" Marisol > "$work/frames"
    rm -f "$work/in"
    mkfifo "$work/in"
    WAYLAND_DISPLAY='' KUID_RASTER_LOG=1 "$kuid" < "$work/in" > "$work/out" 2> "$work/err" &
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
            card "$theme" "$ground"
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
