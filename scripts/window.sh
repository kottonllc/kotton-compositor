#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Opens an empty window on a virtual X display and holds that it is there: the CPU build of
# kuid, asked for the desktop surface by the one frame the daemon would send. Raises a prompt,
# types into it with xdotool, and holds that the answer kuid writes is what was typed. Then
# closes the daemon's end and holds that kuid leaves with exit 3, the status of a channel that
# ended with nobody closing the window: with that window open and, run a second time, with none
# ever opened. A third run holds the same when one answer cannot be written, with its input
# still open, and a fourth that it answers a request it does not know and stays, and leaves with
# exit 2 when it is sent a frame longer than any it reads.
# A fifth raises seven questions of the front door with no surface open, and holds that kuid
# opens a window, draws each one, writes the answer it is given by the keyboard, and leaves with
# exit 0 once the last one, which says that the window closes, is answered. A sixth closes the
# desk under a question and asks another after, and holds that both are drawn and answered, and
# that an app's window over the desk that opened again is drawn.
# A seventh asks for the computer's file dialogs, with a script in the dialog's place, and holds that
# the daemon is told what the script picks, that the window goes on drawing until then, that
# no dialog to save copies opens before the button on its card, and that a long list there scrolls.
# It asks too for a file to be opened in another program, with a script in place of `xdg-open`,
# and holds that nothing starts at Continue nor before it, that one asked for then starts once, that
# what starts is given none of kuid's descriptors and none of Kotton's variables, and that the
# daemon is told how it went. And it right clicks on the app's window, and holds that the app is sent
# one `contextmenu`, and nothing while a card is up.
# An eighth closes the window as the computer does, and holds that kuid leaves with exit 0 at once.
# A ninth is told that closing asks first, and holds that a close then draws the card and the window
# stays, that a second close does not end it, that Escape does nothing but take the card down, and
# that "Close anyway" leaves with exit 0 and tells the daemon that the person closed the window.
# No daemon and no graphics card.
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
open='{"SurfaceOpen":{"handle":"00000000-0000-4000-8000-000000000001","role":"Background","title":"kuid window check","edge":null,"width":640,"height":400}}'
raise='{"PromptRaise":{"id":7,"prompt":{"DropTenant":{"vault":"kotton","pool":"sam"}}}}'

fail() {
    echo "window: $1" >&2
    cat "$work/err" >&2
    exit 1
}

# How many tenths of a second to wait for kuid to draw something or to answer. The build here
# draws on the processor and unoptimised, and takes seconds for each frame of a prompt on a
# machine that is busy with something else. A wait ends as soon as what it is for is there.
tries=600

# Starts kuid with this script holding the daemon's end of its input, on descriptor 3. kuid is
# handed an end of two pipes besides, which no program it starts may have.
start() {
    rm -f "$work/in"
    mkfifo "$work/in"
    WAYLAND_DISPLAY='' KUID_RASTER_LOG=1 "$kuid" < "$work/in" > "$work/out" 2> "$work/err" \
        142< <(:) 143> >(cat > /dev/null) &
    pid=$!
    exec 3> "$work/in"
}

# Closes the daemon's end, and holds that kuid exits 3 within ten seconds.
leaves() {
    exec 3>&-
    gone 3 "after its input closed $1"
}

# gone <status> <when>: holds that kuid exits with that status within ten seconds.
gone() {
    local expected="$1" when="$2"
    for _ in $(seq 100); do
        if ! kill -0 "$pid" 2>/dev/null; then
            local status=0
            wait "$pid" || status=$?
            pid=""
            [ "$status" -eq "$expected" ] || fail "kuid left with exit $status, not $expected, $when"
            echo "window: kuid left with exit $status, $when"
            return
        fi
        sleep 0.1
    done
    fail "kuid was still running ten seconds $when"
}

opens() {
    for _ in $(seq "$tries"); do
        kill -0 "$pid" 2>/dev/null || fail "kuid left before a window opened"
        if xwininfo -name "kuid window check" > "$work/window" 2>/dev/null \
            && grep -q 'Map State: IsViewable' "$work/window"; then
            grep -q SurfaceOk "$work/out" || fail "the window opened and the request went unanswered"
            echo "window: open, $(sed -n 's/^ *\(Width\|Height\): /\1 /p' "$work/window" | paste -sd' ')"
            return
        fi
        sleep 0.1
    done
    fail "no window after a minute"
}

# ask <json>: sends one frame.
ask() {
    local json="$1"
    local n=${#json}
    printf "\\x$(printf %02x $((n & 255)))\\x$(printf %02x $((n >> 8)))\\x00\\x00%s" "$json" >&3
}

# Types into a raised prompt as a person would, with a slip taken back in the middle of the
# word, and holds that the answer is the word. No window manager runs here, so the window is
# given the keyboard by name.
answers() {
    ask "$raise"
    for _ in $(seq "$tries"); do
        ! grep -q 'the platform is asking' "$work/err" || break
        sleep 0.1
    done
    xdotool search --name "kuid window check" windowfocus --sync
    xdotool type --delay 20 sxm
    xdotool key --delay 20 Left BackSpace a Return
    for _ in $(seq "$tries"); do
        if grep -qa '"PromptAnswered":{"id":7,' "$work/out"; then
            grep -qa '"PromptAnswered":{"id":7,"answer":{"Typed":"sam"}}' "$work/out" \
                || fail "the prompt was answered with something other than what was typed"
            echo "window: a prompt was answered with what was typed into it"
            return
        fi
        sleep 0.1
    done
    fail "no answer to the prompt after a minute"
}

# door <id> <prompt> <answer> <key>...: raises one question of the front door, waits until it is
# drawn, presses the keys, and holds that the answer is that one. Ids count up from 1.
door() {
    local id="$1" prompt="$2" answer="$3"
    shift 3
    asks "$id" "$prompt"
    types "$id" "$answer" "$@"
}

# asks <id> <prompt>: raises one question and waits until it is drawn.
asks() {
    local id="$1" prompt="$2"
    ask "{\"PromptRaise\":{\"id\":$id,\"prompt\":$prompt}}"
    local drawn="/the platform is asking/ { asked++ } asked == $id && /raster:.* prompt/ { drawn = 1 } END { exit !drawn }"
    for _ in $(seq "$tries"); do
        ! awk "$drawn" "$work/err" || break
        sleep 0.1
    done
    awk "$drawn" "$work/err" || fail "question $id was not drawn after a minute"
    [ "$id" -ne 1 ] || xdotool search --name '^Kotton$' windowfocus --sync
}

# types <id> <answer> <key>...: presses the keys, and holds that the answer to that question is
# that one.
types() {
    local id="$1" answer="$2"
    shift 2
    xdotool key --delay 20 "$@"
    for _ in $(seq "$tries"); do
        if grep -qa "\"PromptAnswered\":{\"id\":$id," "$work/out"; then
            grep -qaF "\"PromptAnswered\":{\"id\":$id,\"answer\":$answer}" "$work/out" \
                || fail "question $id was answered with something other than what was typed"
            return
        fi
        sleep 0.1
    done
    fail "no answer to question $id after a minute"
}

start
ask "$open"
opens
answers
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
ask "$open"
gone 3 "after one answer could not be written"
exec 3>&-

start
ask '{"NoSuchRequest":{}}'
for _ in $(seq "$tries"); do
    ! grep -qa '"Error"' "$work/out" || break
    sleep 0.1
done
grep -qa '"Error"' "$work/out" || fail "a request it does not know went unanswered"
kill -0 "$pid" 2>/dev/null || fail "kuid left after a request it does not know"
echo "window: a request it does not know was answered, and kuid stayed"
printf '\xff\xff\xff\xff' >&3
gone 2 "after a frame longer than any it reads"
exec 3>&-

start
door 1 '{"Welcome":{"refused":null}}' '{"NewIdentity":{"name":"Ana","passphrase":"horse"}}' \
    A n a Tab h o r s e Tab h o r s e Return
door 2 '{"Unlock":{"name":"Ana","refused":{"Wrong":{"attempts_remaining":3}}}}' '{"Typed":"horse"}' \
    h o r s e Return
door 3 '{"Unlock":{"name":"Ana","refused":null}}' '"AnotherWay"' Tab Tab Return
words="amber basket candle dolphin ember forest garden harbor island jacket kettle ladder"
words="$words marble needle orange pencil quiver ribbon saddle timber umbrella velvet window yellow"
mapfile -t letters < <(printf '%s' "$words" | fold -w 1 | sed 's/^ $/space/')
door 4 '{"RecoverWords":{"words":"","refused":null}}' "{\"Words\":\"$words\"}" "${letters[@]}" Return
door 5 '"RecoveryOffer"' '"Now"' Tab Tab Return
door 6 '{"RecoveryWords":{"words":"amber basket candle dolphin"}}' '"Seen"' Tab Return
door 7 '"NoDesk"' '"Seen"' Tab Return
gone 0 "after the last question of the front door"
grep -qa QuitRequested "$work/out" || fail "the window closed and the daemon was not told"
exec 3>&-
! grep -qE 'horse|amber|yellow' "$work/err" || fail "the log holds what was typed or shown"
echo "window: seven of the front door's questions were drawn and answered"

# rasters: how many frames drew a card again.
rasters() {
    grep -c 'raster:.* prompt' "$work/err" || true
}

close='{"SurfaceClose":{"handle":"00000000-0000-4000-8000-000000000001"}}'
unlock='{"Unlock":{"name":"Ana","refused":null}}'
start
ask "${open/kuid window check/Kotton}"
door 1 "$unlock" '{"Typed":"horse"}' h o r s e Return
asks 2 "$unlock"
xdotool key --delay 20 h o
sleep 0.5
before="$(rasters)"
ask "$close"
for _ in $(seq "$tries"); do
    [ "$(rasters)" -le "$before" ] || break
    sleep 0.1
done
[ "$(rasters)" -gt "$before" ] || fail "the question was not drawn again once the desk closed"
types 2 '{"Typed":"horse"}' r s e Return
door 3 "$unlock" '{"Typed":"horse"}' h o r s e Return
ask "${open/kuid window check/Kotton}"
door 4 "$unlock" '{"Typed":"horse"}' h o r s e Return
ask '{"SurfaceOpen":{"handle":"00000000-0000-4000-8000-000000000002","role":"Window","title":"an app","edge":null,"width":320,"height":240}}'
for _ in $(seq "$tries"); do
    ! grep -q 'raster:.* chrome' "$work/err" || break
    sleep 0.1
done
grep -q 'raster:.* chrome' "$work/err" || fail "a window over the desk that opened again was not drawn"
! grep -qa SurfaceClosed "$work/out" || fail "the daemon was told of a surface it did not open"
leaves "with questions asked and the desk closed and opened again"

# No desktop service answers this run, so the dialog is the program `zenity`, and that is this
# script: it waits until it is told to end, and picks what it is told to.
mkdir "$work/bin"
cat > "$work/bin/zenity" << 'EOF'
#!/usr/bin/env bash
set -eu
cd "${WINDOW_WORK:?}"
echo "$@" >> dialogs
env | grep -E '^(KOTTON|KUID_WINDOW)_' >> kottons || true
until [ -e ends ]; do sleep 0.1; done
mv ends ended
cat ended
# As the program ends when a person closes it.
[ -s ended ]
EOF
# What `xdg-open` is given is written down: how many arguments, the first, each open descriptor
# and the variables of Kotton's. It fails as the real one does where no program opens the file.
cat > "$work/bin/xdg-open" << 'EOF'
#!/usr/bin/env bash
cd "${WINDOW_WORK:?}"
# Another program lists the descriptors, so that this script opens none of its own to do it.
echo "$#:$1" > given.part
ls -l "/proc/$$/fd" >> given.part
env | grep -E '^(KOTTON|KUID)_' >> given.part || true
mv given.part "given ${1##*/}"
[ "${1##*/}" != unknown.kind ] || exit 3
EOF
chmod +x "$work/bin/zenity" "$work/bin/xdg-open"

# said <id> <answer>: holds that the daemon is told that of dialog <id>.
said() {
    local id="$1" answer="$2"
    for _ in $(seq "$tries"); do
        ! grep -qa "\"Picked\":{\"id\":$id," "$work/out" || break
        sleep 0.1
    done
    grep -qaF "\"Picked\":{\"id\":$id,$answer}" "$work/out" || fail "dialog $id was not answered with $answer"
}

# picks <id> <what was picked> <answer>: ends the open dialog, and holds what is said of it.
picks() {
    printf '%s' "$2" > "$work/ending"
    mv "$work/ending" "$work/ends"
    said "$1" "$3"
}

# draws <what> <count>: waits for that many frames that drew it again.
draws() {
    local what="$1" count="$2"
    for _ in $(seq "$tries"); do
        [ "$(grep -c "raster:.* $what" "$work/err" || true)" -lt "$count" ] || return 0
        sleep 0.1
    done
    fail "$what was not drawn $count times"
}

# keys <key>...: strikes them in the window.
keys() {
    xdotool search --name "kuid window check" windowfocus --sync key --delay 20 "$@"
}

# opened <count>: waits until that many dialogs were opened.
opened() {
    for _ in $(seq "$tries"); do
        [ "$(cat "$work/dialogs" 2>/dev/null | wc -l)" -lt "$1" ] || return 0
        sleep 0.1
    done
    fail "$1 dialogs were not opened"
}

app='"handle":"00000000-0000-4000-8000-000000000002"'
export WINDOW_WORK="$work" KOTTON_WINDOW_CHECK=1 XDG_RUNTIME_DIR="$work" PATH="$work/bin:$PATH"
export DBUS_SESSION_BUS_ADDRESS="unix:path=$work/none"
# The dialogs' library would say here that it turns to `zenity`, and it is not to say anything.
export RUST_LOG="kuid=info,warn,rfd=trace,rfd::backend=trace"
start
ask "$open"
ask "{\"SurfaceOpen\":{$app,\"role\":\"Window\",\"title\":\"an app\",\"edge\":null,\"width\":320,\"height\":240}}"
draws guest 1
ask "{\"PickRaise\":{\"id\":1,$app,\"pick\":\"SaveInto\",\"count\":5,\"names\":[\"a.pdf\",\"b.txt\",\"c.png\"]}}"
draws note 1
# The card comes first. Enter opens nothing; its second button does.
keys Return
sleep 0.5
[ ! -e "$work/dialogs" ] || fail "a dialog opened before the button on the card was pressed"
# Its buttons act once it has been shown for half a second, so Space may be struck too soon.
keys Tab Tab
for _ in $(seq "$tries"); do
    [ ! -e "$work/dialogs" ] || break
    keys space
    sleep 0.1
done
opened 1
# The app's window is drawn again with the dialog still open.
drawn="$(grep -c 'raster:.* guest' "$work/err")"
page="$(printf '\x01<html><body>again</body></html>' | base64 -w0)"
ask "{\"SurfaceCommit\":{$app,\"patch\":\"$page\"}}"
draws guest "$((drawn + 1))"
ask "{\"PickRaise\":{\"id\":2,$app,\"pick\":\"Files\"}}"
said 2 '"shown":false,"paths":[],"dropped":0'
! grep -qa '"Picked":{"id":1,' "$work/out" || fail "a dialog was answered before it ended"
picks 1 "/picked here/out" '"shown":true,"paths":["/picked here/out"],"dropped":0'
ask "{\"PickRaise\":{\"id\":3,$app,\"pick\":\"Files\"}}"
picks 3 "/picked here/a|/picked here/b" '"shown":true,"paths":["/picked here/a","/picked here/b"],"dropped":0'
ask "{\"PickRaise\":{\"id\":4,$app,\"pick\":\"Files\"}}"
picks 4 "" '"shown":true,"paths":[],"dropped":0'
# A list too long for the card scrolls under the wheel. The card is drawn again for that and for
# nothing else here. Escape cancels, and no dialog has opened.
names="$(seq -s, -f '"letter %.0f.pdf"' 40)"
drawn="$(grep -c 'raster:.* note' "$work/err")"
ask "{\"PickRaise\":{\"id\":5,$app,\"pick\":\"SaveInto\",\"count\":40,\"names\":[$names]}}"
draws note "$((drawn + 1))"
shows="$(xdotool search --name "kuid window check")"
eval "$(xdotool getwindowgeometry --shell "$shows" | grep -E '^(WIDTH|HEIGHT)=[0-9]+$')"
xdotool mousemove --window "$shows" "$((WIDTH / 2))" "$((HEIGHT / 2))" click 5
draws note "$((drawn + 2))"
# menus: how many right clicks an app was sent.
menus() {
    grep -aoF '"event_type":"contextmenu"' "$work/out" | wc -l
}
# The app listens for a right click all over its page, and hears none while the card is up.
drawn="$(grep -c 'raster:.* guest' "$work/err")"
page="$(printf '\x01<html><body style="height:400px">menu</body></html>' | base64 -w0)"
ask "{\"SurfaceCommit\":{$app,\"patch\":\"$page\"}}"
listen='{"mutations":[{"op":"new_event_listener","id":0,"name":"contextmenu"}]}'
listen="$(printf '\x02%s' "$listen" | base64 -w0)"
ask "{\"SurfaceCommit\":{$app,\"patch\":\"$listen\"}}"
draws guest "$((drawn + 1))"
xdotool click 3
keys Escape
said 5 '"shown":true,"paths":[],"dropped":0'
[ "$(menus)" -eq 0 ] || fail "an app was sent a right click while a card was up"
xdotool click 3
for _ in $(seq "$tries"); do
    [ "$(menus)" -eq 0 ] || break
    sleep 0.1
done
sleep 0.5
[ "$(menus)" -eq 1 ] || fail "a right click on an app's window was sent $(menus) times"
grep -aF '"event_type":"contextmenu"' "$work/out" | grep -qaF "$app" || fail "a right click was sent to another surface"

# outside <id> <name> [Choose]: asks for that file to be opened in another program, by the way
# named or by the default, and waits for the card, which is the same for both.
outside() {
    drawn="$(grep -c 'raster:.* note' "$work/err")"
    ask "{\"OutsideRaise\":{\"id\":$1,$app,\"name\":\"$2\",\"how\":\"${3:-Default}\"}}"
    draws note "$((drawn + 1))"
}

# told <id> <answer>: holds that the daemon is told that of the ask to open a file outside.
told() {
    for _ in $(seq "$tries"); do
        ! grep -qaF "\"OutsideAnswered\":{\"id\":$1,\"answer\":\"$2\"}" "$work/out" || break
        sleep 0.1
    done
    grep -qaF "\"OutsideAnswered\":{\"id\":$1,\"answer\":\"$2\"}" "$work/out" \
        || fail "the ask $1 to open a file outside was not answered with $2"
}

# starts <id> <name>: asks for the program for that file, as the daemon does once it has written it.
starts() {
    ask "{\"OutsideStart\":{\"id\":$1,\"path\":\"/none here/$2\"}}"
}

# answers_to <id>: how many answers there are to the asks of that id.
answers_to() {
    grep -aoF "\"OutsideAnswered\":{\"id\":$1," "$work/out" | wc -l
}

# opens_outside <id> <name> <answer> [Choose]: chooses Continue on the card, asks for the program,
# and holds what is said of each. A second ask for the program starts nothing.
opens_outside() {
    outside "$1" "$2" "${4:-Default}"
    keys Return
    keys Tab Tab
    sleep 0.6
    [ ! -e "$work/given $2" ] || fail "a program was started before Continue was chosen"
    ! grep -qa "\"OutsideAnswered\":{\"id\":$1," "$work/out" || fail "an ask was answered before Continue was chosen"
    for _ in $(seq "$tries"); do
        [ "$(answers_to "$1")" -eq 0 ] || break
        keys space
        sleep 0.1
    done
    told "$1" Open
    sleep 0.5
    [ ! -e "$work/given $2" ] || fail "a program was started before it was asked for"
    starts "$1" "$2"
    told "$1" "$3"
    [ -e "$work/given $2" ] || fail "no program was started for $1"
    mv "$work/given $2" "$work/first"
    starts "$1" "$2"
    for _ in $(seq "$tries"); do
        [ "$(answers_to "$1")" -lt 3 ] || break
        sleep 0.1
    done
    [ "$(grep -aoE "\"OutsideAnswered\":\{\"id\":$1,\"answer\":\"[A-Za-z]+\"" "$work/out" | sed 's/.*:"//; s/"$//' | paste -sd' ')" \
        = "Open $3 NoProgram" ] || fail "the asks of $1 were not answered Open, $3 and NoProgram"
    [ ! -e "$work/given $2" ] || fail "a second program was started for one Continue"
    mv "$work/first" "$work/given $2"
}

outside 1 "secret letter.odt"
keys Escape
told 1 Declined
# Nothing was chosen on that card, and there was none for the other.
for id in 1 9; do
    starts "$id" "secret letter.odt"
    told "$id" NoProgram
done
[ ! -e "$work/given secret letter.odt" ] || fail "a program was started that nobody chose"
opens_outside 2 "secret letter.odt" Started
opens_outside 3 unknown.kind NoProgram Choose
given="$work/given secret letter.odt"
grep -qxF '1:/none here/secret letter.odt' "$given" || fail "the program was not given the path alone"
for fd in 0 1 2; do
    grep -q " $fd -> /dev/null$" "$given" || fail "the program was given a stream of kuid's"
done
# bash holds the script it reads, and nothing else is open in it.
! grep -e ' -> ' "$given" | grep -vE ' -> (/dev/null|.*/bin/xdg-open)$' >&2 || fail "the program was given a descriptor of kuid's"
! grep -qE '^(KOTTON|KUID)_' "$given" || fail "the program was given a variable of Kotton's"
leaves "with file dialogs opened and ended"
[ "$(wc -l < "$work/dialogs")" -eq 3 ] || fail "a dialog was opened that was not to be"
[ ! -s "$work/kottons" ] || fail "a dialog was given a variable of Kotton's"
! grep -qE 'a\.pdf|letter' "$work/dialogs" || fail "a dialog was given the name of a file"
! grep -qE 'a\.pdf|letter' "$work/err" || fail "the log holds the name of a file"
! grep -qE 'none here|secret|unknown\.kind' "$work/err" || fail "the log holds a file that was opened outside"
! grep -qF 'picked here' "$work/err" || fail "the log holds what was picked"
! grep -q 'zenity' "$work/err" || fail "the log holds a line of the dialogs' library"
echo "window: a card named what is copied, scrolled, opened a dialog and cancelled one"
echo "window: a right click reached the app under it as contextmenu, and none did under a card"
echo "window: three file dialogs were answered with what was picked"
echo "window: two files were handed to another program after Continue, with none of kuid's descriptors"

# closes: asks the window to close, as the computer's own close button does.
closes() {
    "$(dirname "$0")/close-window.sh" "$(xdotool search --name "kuid window check")"
}

start
ask "$open"
opens
closes
gone 0 "after its window was closed"
grep -qa QuitRequested "$work/out" || fail "the window closed and the daemon was not told"
exec 3>&-
! grep -q 'raster:.* closing' "$work/err" || fail "a close asked, and the daemon had not said to"

start
ask "$open"
opens
ask '{"ClosingAsks":{"why":"KeepsAHost"}}'
for _ in $(seq "$tries"); do
    [ "$(grep -aoF SurfaceOk "$work/out" | wc -l)" -lt 2 ] || break
    sleep 0.1
done
closes
draws closing 1
closes
sleep 1
kill -0 "$pid" 2>/dev/null || fail "a second close ended kuid while the card asked"
keys Escape
sleep 0.5
kill -0 "$pid" 2>/dev/null || fail "Escape on the card that asks before a close ended kuid"
! grep -qa QuitRequested "$work/out" || fail "the daemon was told of a close that was not chosen"
closes
draws closing 2
# Its buttons act once it has been shown for half a second, so Space may be struck too soon.
keys Tab
for _ in $(seq "$tries"); do
    ! grep -qa QuitRequested "$work/out" || break
    keys space 2>/dev/null || true
    sleep 0.1
done
gone 0 "after \"Close anyway\""
grep -qa QuitRequested "$work/out" || fail "the window closed and the daemon was not told"
exec 3>&-
echo "window: a close asked first where the daemon said so, and nowhere else"
