#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Draws the front door's questions in kuid on a virtual X display and saves a picture of each:
# the welcome and the unlock in both themes, and the recovery offer, the recovery words and the
# missing desk in light. The CPU build of kuid is sent the frames the daemon would send it. For
# a dark picture that is a dark desk that opens and closes, which leaves kuid's own ground dark.
# The name and the words are made up. It needs what `scripts/desk.sh` needs.
#
#   scripts/door.sh <path to kuid> <folder for the pictures>
set -euo pipefail
if [ -z "${KUID_DOOR_DISPLAY:-}" ]; then
    KUID_DOOR_DISPLAY=1 exec xvfb-run -a -s "-screen 0 1280x800x24" "$0" "$@"
fi
kuid="$(realpath "$1")"
mkdir -p "$2"
pictures="$(realpath "$2")"
cd "$(dirname "$0")/.."
work="$(mktemp -d)"
pid=""
trap '[ -z "$pid" ] || kill "$pid" 2>/dev/null || true; rm -rf "$work"' EXIT

fail() {
    echo "door: $1" >&2
    cat "$work/err" >&2
    exit 1
}

# ask <json>: sends one frame, a little-endian u32 length and that many bytes.
ask() {
    local json="$1"
    local n=${#json}
    printf "\\x$(printf %02x $((n & 255)))\\x$(printf %02x $((n >> 8)))\\x00\\x00%s" "$json" >&3
}

# drawn <what>: waits until kuid says that it drew it.
drawn() {
    for _ in $(seq 100); do
        ! grep -q "raster:.* $1" "$work/err" || return 0
        kill -0 "$pid" 2>/dev/null || fail "kuid left before the $1 was drawn"
        sleep 0.1
    done
    fail "no $1 after ten seconds"
}

# picture <name> <theme> <prompt> <key>...
picture() {
    local name="$1" theme="$2" prompt="$3" window
    shift 3
    rm -f "$work/in"
    mkfifo "$work/in"
    WAYLAND_DISPLAY='' KUID_RASTER_LOG=1 "$kuid" < "$work/in" > "$work/out" 2> "$work/err" &
    pid=$!
    exec 3> "$work/in"
    if [ "$theme" = dark ]; then
        cargo run --quiet --locked --manifest-path desk/Cargo.toml --example frames -- \
            dark 1280 800 Marisol >&3
        drawn guest
        for surface in 1 2; do
            ask "{\"SurfaceClose\":{\"handle\":\"00000000-0000-4000-8000-00000000000$surface\"}}"
        done
    fi
    ask "{\"PromptRaise\":{\"id\":1,\"prompt\":$prompt}}"
    drawn prompt
    window="$(xdotool search --name '^Kotton$')"
    xdotool windowfocus --sync "$window"
    [ $# -eq 0 ] || xdotool key --delay 30 "$@"
    # What was typed is drawn over the next few frames.
    sleep 2
    timeout 10 import -silent -window "$window" "$pictures/prompt-$name-$theme.png"
    echo "door: $pictures/prompt-$name-$theme.png"
    exec 3>&-
    wait "$pid" || true
    pid=""
}

for theme in light dark; do
    picture welcome "$theme" '{"Welcome":{"refused":null}}' M a r i s o l Tab h o r s e s
    picture unlock "$theme" \
        '{"Unlock":{"name":"Marisol","refused":{"Wrong":{"attempts_remaining":3}}}}' h o r s e
done
words="amber basket candle dolphin ember forest garden harbor island jacket kettle ladder"
words="$words marble needle orange pencil quiver ribbon saddle timber umbrella velvet window yellow"
picture recovery-offer light '"RecoveryOffer"'
picture recovery-words light "{\"RecoveryWords\":{\"words\":\"$words\"}}"
picture no-desk light '"NoDesk"'
