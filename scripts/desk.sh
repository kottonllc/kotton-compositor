#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Draws the desk in kuid on a virtual X display, in each theme, and saves a picture of each:
# desk-light.png and desk-dark.png. Then an app's page over that desk whose field has just asked for
# the focus: app-field-light.png and app-field-dark.png. Then the card that asks before a file is opened in another
# program, over an app's window on that desk: outside-card-light.png and outside-card-dark.png.
# Then the card a new drive is made on where it lists who can keep the drive, before and after a name is
# typed and one is chosen: host-keepers-light.png and host-keepers-chosen-light.png, and the same in
# dark. Then the cards about a host on this computer: host-home-, host-working-, host-ready- and
# host-stopped-, in both. The host's line is made up.
# Then the cards about a drive a host keeps, in both: shared-add-, shared-add-recovery-,
# shared-add-unsent-, shared-card-, shared-card-unreachable-, shared-card-hold-off- and
# shared-eject-unsent-.
# Then, over the desk in the smallest window, the card that asks before it closes, which the window
# is asked to do: close-asks-light.png and close-asks-dark.png.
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

# field <theme>: opens a window whose page has a field with `autofocus` in it, and takes its picture
# with the value selected, before anything is pressed. Then it types over the value, and kuid sends
# the app the new one.
field() {
    local theme="$1" app='"handle":"00000000-0000-4000-8000-000000000004"' page
    ask "{\"SurfaceOpen\":{$app,\"role\":\"Window\",\"title\":\"Files\",\"edge\":null,\"width\":600,\"height\":300}}"
    page='{"templates":[{"id":1,"roots":[{"t":"el","tag":"div","attrs":[
        {"t":"static","name":"style","value":"padding:24px;font:16px sans-serif"}],"children":[
        {"t":"el","tag":"style","children":[{"t":"text","s":"body{margin:0;background:#fbfaf6;color:#1b1b18}
            input{width:260px;height:32px;border:1px solid #1f4a3f;border-radius:6px;padding:0 8px;font-size:16px}
            @media (prefers-color-scheme:dark){body{background:#16201d;color:#e8e6df}
            input{border-color:#7fb3a3;background:#0e1513;color:#e8e6df}}"}]},
        {"t":"el","tag":"input","attrs":[{"t":"static","name":"value","value":"Letter to Zoe.docx"},
            {"t":"static","name":"autofocus","value":"true"}]}]}]}],
        "mutations":[{"op":"load_template","tpl":1,"index":0,"id":1},
        {"op":"assign_node_id","path":[1],"id":2},{"op":"append_children","id":0,"m":1}]}'
    page="$(tr '\n' ' ' <<< "$page")"
    ask "{\"SurfaceCommit\":{$app,\"patch\":\"$({ printf '\x02'; printf '%s' "$page"; } | base64 -w0)\"}}"
    sleep 2
    look || fail "the $theme desk went away under a field"
    cp "$work/seen.png" "$pictures/app-field-$theme.png"
    echo "desk: $pictures/app-field-$theme.png"
    xdotool search --name '^Kotton$' windowfocus --sync type --delay 20 Zoe
    for _ in $(seq 20); do
        if grep -aq '"value":"Zoe"' "$work/out"; then
            ask "{\"SurfaceClose\":{$app}}"
            sleep 1
            return
        fi
        sleep 0.5
    done
    fail "what was typed in the $theme field was not sent to its app"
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
    ask "{\"OutsideRaise\":{\"id\":1,$app,\"name\":\"Letter to Zoe.docx\",\"how\":\"Default\"}}"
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

# shot <name> <what> <cards>: takes a picture once kuid has drawn that many of <what>.
shot() {
    local name="$1" what="$2" cards="$3" drawn
    for _ in $(seq 60); do
        kill -0 "$pid" 2>/dev/null || fail "kuid left before $name was drawn"
        if [ "$(grep -c "raster:.* $what" "$work/err")" -ge "$cards" ]; then
            # It is in the window some frames after it is drawn, and so is what is typed. A track
            # that moves is drawn on and on.
            for _ in 1 2 3; do
                drawn="$(wc -l < "$work/err")"
                sleep 3
                [ "$(wc -l < "$work/err")" -ne "$drawn" ] || break
            done
            look || fail "$name went away"
            cp "$work/seen.png" "$pictures/$name.png"
            echo "desk: $pictures/$name.png"
            return
        fi
        sleep 0.5
    done
    fail "no $name after thirty seconds"
}

# The app's window the cards about a drive are raised over.
app='"handle":"00000000-0000-4000-8000-000000000003"'

# hosts <theme>: raises the card a new drive is made on over the window the card before it was over,
# types a name, chooses the first who can keep it and makes the drive, which kuid tells the daemon.
# Then it raises each card about a host on this computer.
hosts() {
    local theme="$1" drawn line
    local card='{"New":{"refused":null,"keepers":["ThisComputer","OnlyThisComputer"]}}'
    xdotool search --name '^Kotton$' windowfocus --sync key Escape
    sleep 1
    drawn="$(grep -c 'raster:.* note' "$work/err")"
    ask "{\"DriveCardRaise\":{\"id\":2,$app,\"card\":$card}}"
    shot "host-keepers-$theme" note $((drawn + 1))
    drawn="$(grep -c 'raster:.* note' "$work/err")"
    xdotool type --delay 20 Letters
    xdotool key --delay 200 Return space
    shot "host-keepers-chosen-$theme" note $((drawn + 1))
    xdotool key --delay 200 Tab Tab Tab Return
    sleep 3
    grep -aq '{"NamedFor":{"name":"Letters","keeper":"ThisComputer"}}' "$work/out" \
        || fail "the $theme card did not send the name with who is to keep the drive"
    ask '{"DriveCardWithdraw":{"id":2}}'
    line="kotton-instance:vault:$(printf 'c4%.0s' $(seq 30))9f3a@01020007011e1ecb007109"
    raise 3 "host-home-$theme" '"HomeNetwork"'
    raise 4 "host-working-$theme" '{"Working":{"doing":"SettingUpYourHost"}}'
    raise 5 "host-ready-$theme" "{\"HostReady\":{\"line\":\"$line\"}}"
    raise 6 "host-stopped-$theme" '{"HostStopped":{"why":"CannotTellNetwork"}}'
}

# drives <theme>: raises each card about a drive a host keeps, and ejects a drive that has something
# the host has not, which kuid tells the daemon after the second press.
drives() {
    local theme="$1" drawn
    local kept='"name":"Letters","kept_by":"Study"' held='"holds":"All","copies":2,"can_eject":true'
    drive 7 "shared-add-$theme" "{\"Add\":{$kept}}"
    drive 8 "shared-add-recovery-$theme" "{\"Add\":{$kept,\"after_recovery\":true}}"
    drive 9 "shared-add-unsent-$theme" "{\"Add\":{$kept,\"keeps_unsent\":true}}"
    drive 10 "shared-card-$theme" "{\"Shared\":{$kept,\"on_now\":true,$held}}"
    drive 11 "shared-card-unreachable-$theme" \
        "{\"Shared\":{$kept,\"on_now\":false,\"holds\":\"WhenNeeded\",\"copies\":1,\"can_eject\":true}}"
    drive 13 "shared-card-hold-off-$theme" "{\"Shared\":{$kept,\"on_now\":false,\"hold_off\":true,$held}}"
    ask "{\"DriveCardRaise\":{\"id\":12,$app,\"card\":{\"Shared\":{$kept,\"on_now\":false,$held,\"unsent\":true}}}}"
    sleep 3
    drawn="$(grep -c 'raster:.* note' "$work/err")"
    xdotool key --delay 200 Tab Return
    shot "shared-eject-unsent-$theme" note $((drawn + 1))
    ! grep -aq '"answer":"Eject"' "$work/out" || fail "the $theme card ejected before it said what is unsent"
    xdotool key --delay 200 Tab Return
    sleep 3
    grep -aq '"answer":"Eject"' "$work/out" || fail "the $theme card did not eject the drive"
}

# drive <id> <name> <card>: raises one card about a drive over the window, takes its picture and
# withdraws it.
drive() {
    local drawn
    drawn="$(grep -c 'raster:.* note' "$work/err")"
    ask "{\"DriveCardRaise\":{\"id\":$1,$app,\"card\":$3}}"
    shot "$2" note $((drawn + 1))
    ask "{\"DriveCardWithdraw\":{\"id\":$1}}"
}

# raise <id> <name> <prompt>: raises one question, takes its picture and withdraws it.
raise() {
    local drawn
    drawn="$(grep -c 'raster:.* prompt' "$work/err" || true)"
    ask "{\"PromptRaise\":{\"id\":$1,\"prompt\":$3}}"
    shot "$2" prompt $((drawn + 1))
    ask "{\"PromptWithdraw\":{\"id\":$1}}"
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
            field "$theme"
            card "$theme" "$ground"
            hosts "$theme"
            drives "$theme"
            exec 3>&-
            wait "$pid" || true
            pid=""
            return
        fi
        sleep 0.5
    done
    fail "no $theme desk after thirty seconds"
}

# closing <theme>: opens the desk in the smallest window there is, says that closing asks first,
# asks the window to close, and takes the picture of the card.
closing() {
    local theme="$1"
    cargo run --quiet --locked --manifest-path desk/Cargo.toml --example frames -- \
        "$theme" 520 692 Marisol > "$work/frames"
    rm -f "$work/in"
    mkfifo "$work/in"
    WAYLAND_DISPLAY='' KUID_RASTER_LOG=1 "$kuid" < "$work/in" > "$work/out" 2> "$work/err" &
    pid=$!
    exec 3> "$work/in"
    cat "$work/frames" >&3
    ask '{"ClosingAsks":{"why":"KeepsAHost"}}'
    for _ in $(seq 60); do
        ! grep -q 'raster:.* guest' "$work/err" || break
        kill -0 "$pid" 2>/dev/null || fail "kuid left before the small $theme desk was drawn"
        sleep 0.5
    done
    sleep 2
    scripts/close-window.sh "$(xdotool search --name '^Kotton$')"
    for _ in $(seq 60); do
        kill -0 "$pid" 2>/dev/null || fail "kuid left when the $theme window was closed"
        if grep -q 'raster:.* closing' "$work/err"; then
            sleep 1
            look || fail "the $theme card that asks before a close went away"
            cp "$work/seen.png" "$pictures/close-asks-$theme.png"
            echo "desk: $pictures/close-asks-$theme.png, $(identify -format '%wx%h' "$work/seen.png")"
            exec 3>&-
            wait "$pid" || true
            pid=""
            return
        fi
        sleep 0.5
    done
    fail "no $theme card that asks before a close after thirty seconds"
}

picture light '#1F4A3F' '#173A31'
picture dark '#0E211C' '#0A1915'
closing light
closing dark
