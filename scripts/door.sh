#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Draws the front door's questions in kuid on a virtual X display and saves a picture of each:
# the welcome, the unlock and the questions that get an identity back in both themes, and the
# recovery offer, the recovery words and the missing desk in light. Then the cards that give a drive
# another host, in both: change-host-*. The first two are the drive's own card, over an app's
# window on the desk. The one after a host file was saved is drawn once kuid has written it, in a folder
# that a script in place of `zenity` picks. The CPU build of kuid is
# sent the frames the daemon would send it. For a dark picture that is a dark desk that opens
# and closes, which leaves kuid's own ground dark.
# The name, the words and the host's line are made up. It needs what `scripts/desk.sh` needs.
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

# What follows the opening part of a host's line, which kuid lets go of as it is typed.
key="$(printf 'c4%.0s' $(seq 30))9f3a"
line="$key@01020007011e1ecb007109"
mapfile -t typing < <(printf '%s' "${line/@/ }" | fold -w 1 | sed 's/^ $/at/')
words="amber basket candle dolphin ember forest garden harbor island jacket kettle ladder"
words="$words marble needle orange pencil quiver ribbon saddle timber umbrella velvet window yellow"
mapfile -t nine < <(printf '%s' "${words%%ket kettle*}" | fold -w 1 | sed 's/^ $/space/')

# The app's window the cards about a drive are raised over.
app='"handle":"00000000-0000-4000-8000-000000000003"'

# drive <name> <theme> <card>: the same for a card about a drive, over a window on a desk.
drive() {
    local name="$1" theme="$2" card="$3" page window
    rm -f "$work/in"
    mkfifo "$work/in"
    WAYLAND_DISPLAY='' KUID_RASTER_LOG=1 "$kuid" < "$work/in" > "$work/out" 2> "$work/err" &
    pid=$!
    exec 3> "$work/in"
    cargo run --quiet --locked --manifest-path desk/Cargo.toml --example frames -- \
        "$theme" 1280 800 Marisol >&3
    drawn guest
    ask "{\"SurfaceOpen\":{$app,\"role\":\"Window\",\"title\":\"Files\",\"edge\":null,\"width\":860,\"height\":520}}"
    page='<html><head><style>body{margin:0;padding:24px;font:16px sans-serif;background:#fbfaf6;color:#1b1b18}
        @media (prefers-color-scheme:dark){body{background:#16201d;color:#e8e6df}}</style></head>
        <body>Letters</body></html>'
    ask "{\"SurfaceCommit\":{$app,\"patch\":\"$({ printf '\x01'; printf '%s' "$page"; } | base64 -w0)\"}}"
    ask "{\"DriveCardRaise\":{\"id\":1,$app,\"card\":$card}}"
    drawn note
    sleep 3
    window="$(xdotool search --name '^Kotton$')"
    timeout 10 import -silent -window "$window" "$pictures/$name-$theme.png"
    echo "door: $pictures/$name-$theme.png"
    exec 3>&-
    wait "$pid" || true
    pid=""
}

# change <name> <theme> <prompt> <key>...: a question's picture, by the name alone.
change() {
    local name="$1" theme="$2"
    picture "$@"
    mv "$pictures/prompt-$name-$theme.png" "$pictures/$name-$theme.png"
}

# recover <words> <refused>: the question that asks for the words.
recover() {
    echo "{\"RecoverWords\":{\"words\":\"$1\",\"refused\":$2}}"
}

# found <number> <newest>: a host found on the home network.
found() {
    echo "{\"number\":$1,\"address\":\"192.168.4.$((30 + $1)):7710\",\"newest\":$2}"
}
which="{\"WhichHost\":{\"hosts\":[$(found 1 false),$(found 2 true)]}}"
most="$(found 1 false),$(found 2 true)"
for n in $(seq 3 16); do
    most="$most,$(found "$n" false)"
done
most="{\"WhichHost\":{\"hosts\":[$most]}}"

for theme in light dark; do
    picture 01-welcome "$theme" '{"Welcome":{"refused":null}}'
    picture 03-unlock "$theme" '{"Unlock":{"name":"Sam","refused":null}}'
    picture 04-words-empty "$theme" "$(recover "" null)"
    picture 05-words-typing "$theme" "$(recover "" null)" "${nine[@]}"
    picture 06-words-full "$theme" "$(recover "$words" null)"
    picture 11-wrong-words "$theme" \
        "$(recover "${words/harbor/harbour}" '{"NotAWord":{"number":8}}')"
    picture 11-words-do-not-fit "$theme" "$(recover "$words" '"DoNotFit"')"
    picture host-where "$theme" '"HostWhere"'
    picture looking "$theme" '{"Working":{"doing":"LookingForYourHost"}}'
    picture host-line-nothing-answered "$theme" \
        '{"HostLine":{"refused":null,"looked":"NothingAnswered"}}'
    picture host-line-cannot-ask "$theme" '{"HostLine":{"refused":null,"looked":"CannotAsk"}}'
    picture which-host "$theme" "$which"
    picture which-host-most "$theme" "$most"
    picture 07-host "$theme" '{"HostLine":{"refused":null}}' "${typing[@]:0:${#typing[@]}-1}"
    picture 07-host-empty "$theme" '{"HostLine":{"refused":null}}'
    picture 07-host-whole "$theme" '{"HostLine":{"refused":null}}' "${typing[@]}"
    picture 07-host-refused "$theme" '{"HostLine":{"refused":"AnotherKind"}}'
    picture 08-passphrase "$theme" '{"NewPassphrase":{"why_asked":"GetItBack","refused":null}}' \
        h o r s e s Tab h o r s e s
    picture 08-passphrase-weak "$theme" \
        '{"NewPassphrase":{"why_asked":"GetItBack","refused":"Weak"}}'
    picture 09-working "$theme" '{"Working":{"doing":"AskingYourHost"}}'
    picture 09-working-things "$theme" '{"Working":{"doing":"BringingThingsBack"}}'
    picture 10-done "$theme" \
        '{"Recovered":{"name":"Sam","things":214,"words_retired":0,"still_coming":false}}'
    picture 10-done-still-coming "$theme" \
        '{"Recovered":{"name":"Sam","things":0,"words_retired":1,"still_coming":true}}'
    picture 12-host-unreachable "$theme" '{"RecoverStopped":{"why":"NotReached"}}'
    picture 12-host-says-no-name "$theme" '{"RecoverStopped":{"why":"HostSaysNoName"}}'
    picture 12-failed "$theme" '{"RecoverStopped":{"why":"Failed"}}'
    picture 13-no-copy "$theme" '{"RecoverStopped":{"why":"NothingForTheseWords"}}'
    picture welcome "$theme" '{"Welcome":{"refused":null}}' M a r i s o l Tab h o r s e s
    picture unlock "$theme" \
        '{"Unlock":{"name":"Marisol","refused":{"Wrong":{"attempts_remaining":3}}}}' h o r s e
done
picture recovery-offer light '"RecoveryOffer"'
picture recovery-words light "{\"RecoveryWords\":{\"words\":\"$words\"}}"
picture no-desk light '"NoDesk"'

# What picks the folder a host file is saved in. kuid asks for it where no desktop shows a dialog.
folder="$work/Documents"
mkdir -p "$work/bin" "$folder"
printf '#!/bin/sh\necho "%s"\n' "$folder" > "$work/bin/zenity"
chmod +x "$work/bin/zenity"
export PATH="$work/bin:$PATH"
unset DBUS_SESSION_BUS_ADDRESS

mapfile -t given < <(printf 'mine' | fold -w 1)
held='"holds":"All","copies":2'
host_line="kotton-instance:vault:$line"
changed="{\"HostChanged\":{\"kept_by\":\"Harbor\",\"line\":\"$host_line\",\"moved\":true}}"
for theme in light dark; do
    drive change-host-drive "$theme" \
        "{\"Shared\":{\"name\":\"Letters\",\"kept_by\":\"Study\",\"on_now\":true,$held,\"can_eject\":true}}"
    drive change-host-drive-no-host "$theme" \
        "{\"Shared\":{\"name\":\"Letters\",\"kept_by\":null,\"on_now\":false,\"holds\":\"WhenNeeded\",\"copies\":0,\"can_eject\":false}}"
    change change-host-ask "$theme" '{"ChangeHost":{"kept_by":"Study","refused":null}}'
    change change-host-ask-given "$theme" '{"ChangeHost":{"kept_by":"Study","refused":null}}' \
        "${given[@]}" "${given[@]}"
    for why in NotRead OnlySaysWhere; do
        change "change-host-ask-$why" "$theme" "{\"ChangeHost\":{\"kept_by\":\"Study\",\"refused\":\"$why\"}}"
    done
    change change-host-address "$theme" '{"HostAt":{"host":"Harbor","address":"203.0.113.9:7710"}}'
    change change-host-digits "$theme" '{"HostDigits":{"digits":"798095"}}'
    for doing in ReachingYourHost MovingYourDrive; do
        change "change-host-$doing" "$theme" "{\"Working\":{\"doing\":\"$doing\"}}"
    done
    for holds in All WhenNeeded; do
        for earlier in NoneMade StillWork SomeLost AllLost; do
            change "change-host-gone-$holds-$earlier" "$theme" \
                "{\"HostGone\":{\"host\":\"Study\",\"holds\":\"$holds\",\"words\":\"$earlier\"}}"
        done
    done
    change change-host-changed "$theme" "$changed"
    change change-host-changed-saved "$theme" "$changed" Tab Return
    [ "$(cat "$folder"/host-c4c4c4c4.kotton-host)" = "$host_line" ] \
        || fail "the $theme host file is not the host's line"
    rm "$folder"/host-c4c4c4c4.kotton-host
    for why in RunItElsewhere NotHeld NotThatHost NoAnswer NotAdmitted DigitsDiffer NotTaken \
        OldHostSilent CopyNotKept NotChanged BothHold NotThereYet Failed; do
        case "$why" in
            OldHostSilent | NotChanged | BothHold) about='"Study"' ;;
            CopyNotKept | NotThereYet) about='"Harbor"' ;;
            *) about=null ;;
        esac
        change "change-host-stopped-$why" "$theme" \
            "{\"HostChangeStopped\":{\"why\":\"$why\",\"host\":$about}}"
    done
done
