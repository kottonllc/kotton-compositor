# kotton-compositor

Kotton's reference compositor: the program that owns the display, draws the frame around
each app's window and the prompts an app must never draw, and routes input.
[`docs/window.md`](https://github.com/kottonllc/kotton/blob/main/docs/window.md) in
kottonllc/kotton is the page it is held to.

| Path | What it is |
|---|---|
| `kuid/` | the compositor, one program |
| `desk/` | the desk: the background and the dock, an app built with the kit |
| `ui/tokens.css` | the design tokens it draws with, built into the program |
| `ui/fonts/` | Geist and Geist Mono, built into the program, with their own licence |
| `scripts/` | the text checks, the check that a window opens, the check on the desk's component, and the pictures of the desk and of the questions |

## How it starts

The daemon starts `kuid` when `kuid`, the desk and a display are there and nothing is recorded
that says otherwise, and holds the other end of its standard input and output. Those two
pipes are the whole conversation with it: `kuid` opens no socket to the daemon, and no path or token is handed to
it. It opens a window when the daemon asks for the desktop surface or asks a person something,
and logs to standard error. A frame in either direction is at most `MAX_KUID_FRAME_LEN` bytes.

Closing the window quits Kotton. `kuid` tells the daemon that the person closed it, waits until
that is written or for two seconds, and exits. Starting Kotton again brings the window back.
There is no tray.

Where the daemon has said that closing asks first (`ClosingAsks` in `kotton-wire`), as it does while
this computer keeps a host, a close puts up a card instead: "Close Kotton?", and that the host stops
while Kotton is closed. The keyboard is on "Keep open". That button and Escape take the card down,
do nothing else, and tell the daemon nothing. "Close anyway" closes as above. Both buttons act once
the card has been shown for half a second, by a click, Space or Enter. Closing again while the card
is up is no answer to it. The card is over everything in the window, a question included, and
"Close" on the question that says there is no desk asks in the same way. It is drawn from what
`kuid` was already told. It goes by itself if the daemon says that closing no longer asks, and the
window stays. Where the card has not been shown two seconds after it was put up, as in a window that
draws nothing, the next close closes the window.

A request `kuid` does not know is answered with an error, in its turn, and `kuid` stays up.

| Exit status | Why `kuid` left |
|---|---|
| 0 | the person closed the window |
| 1 | the event loop ended with no reason given |
| 2 | the daemon sent a frame that is over the limit or cut short |
| 3 | the daemon's channel ended, or a write to it failed, and nobody closed the window |
| 4 | the machine has no graphics card, or this build shows no window |

The daemon stops when `kuid` leaves with 0, or when it is told that the person closed the window.
After 4 it does not start `kuid` again, and runs on without a window. After any other status it
starts `kuid` again, and waits longer each time, up to a minute.

## An app's window

Enough of a window's title bar to hold it by is always inside Kotton's window, clear of the dock.
`kuid` holds that wherever it puts a window: after a drag, after a resize of either window, and
when a maximised window goes back. A window that is moved for it keeps its size.

A window is drawn in the desk's theme, its title bar and its contents. A stylesheet's
`prefers-color-scheme` answers with that theme, and when the desk's switch is clicked every open
window is drawn again in the same frame. The app is not told which theme it is.

## A text field in an app's page

An `<input>` of one line in an app's page takes the keys when it is pressed. One that comes into the
page with `autofocus` has them at once, with all of its value selected. What a person types, pastes
or composes with an input method is then in the field in the next frame, and the app is not waited
for. Only the window with the keyboard has such a field, and a card of Kotton's over it takes every
key first.

| Sent to the app, for the field | When |
|---|---|
| `input`, with the field's value | something typed, pasted, composed or deleted changed it |
| `blur`, where the field listens for it | a press beside it, on the desk or in another window, or its window lost the keyboard |

A field the app takes out of its page sends no `blur`. These reach the app as keys and leave the field
as it is: Enter, Escape, Tab, Insert, the up and down arrows, Page Up, Page Down, the function keys,
and Ctrl or Cmd with a character, but for paste and select all. The field takes the rest, Alt with a
letter among them. While text is being composed every key is the input method's, Enter and Escape
too. A composition that is open when the keys move to another field is ended, and its text reaches no
other field. A field has to have an element id, which the renderer gives to one with a
listener or a value that can change.

The value an app sets is what the field shows. An app that sets it back to each value it is sent may
undo a key that was typed since, so it sets `value` when it shows the field and reads `input` after.

## The right button

A right click on the content of an app's window is sent to that app as the event `contextmenu`, to
the nearest element under the pointer that listens for it, when the button goes down. The window
comes to the front and has the keyboard, as for a left click. Where nothing there listens the app
is sent nothing. A window's frame, the desk's panels and its background do nothing for a right
click, and nor does a window while the left button is down.

The daemon lets an app ask for a file dialog, or for a file to be opened in another program, in
answer to a key, a click or the pointer's release. `contextmenu` is none of those.

## What it asks a person

The daemon asks one question at a time, and `kuid` draws it on a card of its own above every
app's window. Until it is answered every key and click is the question's, and a key that was
already down when it came types nothing. Before a desk is open `kuid` opens its window for it,
and the desk opens in that window later. When a desk closes the window stays, and a question is
asked there on a plain ground of `kuid`'s own. The app windows the desk left are closed with it.

| Question | What is on the card | What answers it |
|---|---|---|
| Welcome | a name, and a passphrase twice | "Continue", once there is a name and the two are the same, or "I already have an identity", which asks for the recovery words |
| Unlock | the person's name, and their passphrase | "Unlock", or "Forgot your passphrase?", which asks for the recovery words |
| The recovery offer | what the words are for, that they work with a host that keeps a sealed copy, and that they are shown once and can be made later | "Show them now" or "Later" |
| The recovery words | the words, numbered | "I have written them down" |
| Your recovery words | the twenty-four words, typed in numbered tiles or pasted, and how many are in | "Continue", once all are in, or "Back" |
| Where are you? | "I'm at home" and "I'm somewhere else", neither chosen | a press on one, or "Back" |
| Your host | "Your host's address", and above it why, where this computer's network was asked for a host and none answered, or could not be asked: the line of the host that keeps a sealed copy, typed, pasted or from a file | "Continue", once the line is whole, or "Back" |
| Which host | each host that was found at home, by its address, and first the one that has the latest changes, none chosen | a press on one, or "Back" |
| A new passphrase | a passphrase twice, for this computer | "Get it back", once the two are the same, or "Back" |
| Getting your identity back | what Kotton is doing, and a track that moves, or is still where less motion is asked for | nothing: the daemon takes it down |
| Why it stopped | that the host did not answer, keeps no copy for these words or needs an update, or that Kotton could not finish | "Try again" or "Check the line"; where there is no copy, "Check the words" or "Try another host" |
| Welcome back | how many things came back, or that they are still coming, whether they came from this computer alone, and whether other sets of words stopped working | "Continue" |
| Setting up your host… | the same track, and on Windows to choose Allow if Windows asks about Kotton Host | nothing: the daemon takes it down |
| Is this your home network? | that the host runs only at home | "Yes" or "No"; Escape declines, which is neither |
| Your host is ready | that this computer keeps the drive, and the host's line, under "Your host's address" | "Done", or Escape |
| No drive was made | why, in a line | "Close", or Escape; and "Try again", but where the network is not the home one or another host answered |
| Change host | the host that keeps the drive, where it has a name here, and one field for what the new host gave, pasted or from a host file | "Continue", once something is in it, or "Cancel" |
| Connect to \<address>? | that it is the address the person was given for the host, and that the drive moves there if it is not there yet | "Connect" or "Back" |
| Do these match? | six digits, and that the new host shows six too and will see this computer's network address | "Yes" or "No" |
| Changing host… | "Reaching your host" or "Moving your drive", and the track | nothing: the daemon takes it down |
| Replace \<host>? | whether this computer holds all of the drive or only the files it opened, and then that the rest will be lost; and whether the recovery words made earlier, where there are any, will still work, or some or all will stop working | "Replace" or "Cancel" |
| Kept by \<host> | that the person's other computers need the host file to find the host, and once it is saved, in which folder | "Done"; "Save host file" answers nothing |
| Not changed, Almost done or Not finished | why, in a line | "Close"; "Try again" and "It's gone", each where the stop offers it |
| No desk | that Kotton could not open, and to start it again | "Close", which closes the window |

A question that is asked again says why. After a wrong passphrase the card says how
many tries are left before a wait, or how long the wait is. Escape answers none of these but the three
about a host on this computer, the two that ask where a host is and which it is, where it goes
back, and those about another host, where it is the button that changes nothing. Enter presses nothing on "Where are you?" and "Which host" until Tab is on a button. A passphrase
is drawn as dots and is typed with no input method. The words are in no log line, and `kuid` lets
go of them when they are answered.

The recovery words a person gives are drawn as they are typed, with no input method. A space or
Enter goes on to the next, and Backspace in an empty tile goes back to the one before. A paste of
all twenty-four fills every tile, with spaces or line breaks between them. A paste of fewer goes in
from the tile the caret is in, and one there is no room for is refused on the card and changes
nothing. Where the daemon says that one is no recovery word, its tile is marked until it is
changed; where they do not go together, the card says so. "Continue" does not send again what was
refused.

The line of a host is read whole before it is taken. Its opening part, which says what kind of line
it is, is never drawn whole: typed, it goes with the last letter of the kind, and pasted, at once.
A line that is whole is drawn as where the host is and the end of its key, and the daemon is sent
all of it. The card that says a host is ready draws the whole line but its opening part, and what it
draws can be typed on the card that asks for a host. A line of another kind, a damaged one, and one over 1,024 characters are refused on the
card.

What a host gave may be an invite, which lets its holder in. It is drawn as dots, at most 22 of them,
with no control that shows it, is typed with no input method, and goes to the daemon whole, which
says what it is. It is in no log line, and the card that says it was refused has none of it. On the
cards that connect to a host, compare digits and replace a host the two buttons look alike, and
Enter presses neither until Tab is on one. The daemon names no drive on these cards, so they say "this
drive".

`kuid` can draw two more, dropping a pool and removing an operator, and nothing in the daemon
asks them.

## The computer's file dialogs

When the daemon asks, `kuid` opens one of the computer's own dialogs over its window: to pick files
to bring in, or one folder to save copies into. "Choose a file" on the card for a host's line opens
one too, without the daemon. The window goes on drawing while it is open. The
dialog is modal to Kotton's window, so the other apps in it wait until it ends; `zenity`, below, is
not. One is open at a time, and a second ask is answered as not shown. What the person picks goes to
the daemon and is in no log, and `kuid` opens none of it, but for the file with a host's line. `kuid`
reads that one itself, 4 KB of it at most, and takes the first line that is not blank. The daemon is
sent the line once the person chooses "Continue", and neither the file's name nor its place. A file
that is larger, or that does not start with a host's line, is refused on the card, and so is more
than one file. On the card that asks what a new host gave, an invite in a file is refused, and the
card says to paste it.

"Save host file" opens the dialog for one folder, also without the daemon, which is told nothing of
it. `kuid` writes one file there, called `host-`, the first eight digits of the host's key and
`.kotton-host`, which holds the host's line and a line end. Over an earlier file of the same host,
with nothing added to it, it writes the new one. Anything else that has the name is left as it is, and the card says so.

The dialog to pick files opens at once. Before the one to save copies, `kuid` draws a card in the
middle of its window and dims the rest, as it does for a question. Its title says which app wants
what: "Files wants to save 3 files to this computer", or the file's name where it is one. The app's
name is the one the daemon opened its window with, never one the app gives. An app with no name is
left out: "Save 3 files to this computer". The card lists every name the daemon gave, one to a line
in the order given, and says that they will be ordinary files on this computer, outside Kotton. A
long name wraps. A character that would hide text, turn it or break the line is drawn as `�`, and a
name of more than 512 characters ends in `…` and its extension. In a title a file's name is cut so
past 255 characters, and an app's past 64.

Names that do not fit scroll inside the card, by the wheel over it or by Page Up, Page Down, Home
and End. A line under them says how many are below. "Choose a folder…" opens the dialog, and the
card stays without its buttons until the dialog ends. "Cancel" and Escape answer as a dialog that
was closed. Tab goes from button to button and Space presses one. Enter does nothing. The buttons
act once the card has been shown for half a second with nothing over it.

While the card is up no app hears a key, the pointer, an input method or a paste, wherever in the
window the pointer is, and the desk is an app here too. A second ask is answered as not shown. When
the window that asked closes or is minimised before the dialog opens, the card goes and is answered
as "Cancel" is.

The dialog's title says how many files and not which. No name is in that title or in a log.

A daemon at the commit of kotton that `Cargo.toml` names gives every name. Where the names given are
fewer than the files, the card says how many are not listed.

On Windows and macOS the dialog is the system's. On Linux it is the desktop's portal, reached over
D-Bus, and where there is none it is `zenity`, which shows a title of its own. Where Linux has
neither, an ask for files is answered as not shown, and an ask for a folder as closed with nothing
picked. On Windows and macOS a dialog that fails to open is answered as closed too, for files and
for a folder. The library `kuid` uses gives the same answer for both.

## A file opened in another program

When the daemon asks, `kuid` asks the person whether to open a file outside Kotton. It is the card
above, with the same dim, half second and keys. Its title is "Files wants to open “Letter to
Zoe.docx” externally". It says first that Kotton doesn't have an app for this kind of file yet, then
that a readable copy stays on this computer until the person is done or Kotton locks, and what can
keep it longer. Its buttons are "Cancel" and "Continue". The daemon's
ask can name the computer's default program or its chooser. The card is the same for both, and so is
what is started.

It takes two steps, so that the daemon writes nothing of the file on the computer before the person
says so. The ask (`OutsideRaise`) has the file's name and no place, and "Continue" on the card starts
nothing: `kuid` tells the daemon. The daemon writes the copy and asks for it to be opened
(`OutsideStart`), with where the copy is. The daemon removes the copy too.

| What `kuid` answers `OutsideRaise` | When |
|---|---|
| `Open` | "Continue" |
| `Declined` | "Cancel" or Escape |
| `NotShown` | the window that asked is not there or is minimised, or went before the person answered; or another card or a file dialog is up |

| What `kuid` answers `OutsideStart` | When |
|---|---|
| `Started` | the computer took the file; on Windows, it took the ask for its picker or for the default program, or the person cancelled the picker |
| `NoProgram` | the computer has no program for the file, the call failed (on Windows, the picker's, and the default program's where it was asked), or nothing was started for one of the reasons below |

A file is opened only for an ask the person chose "Continue" on, once, within ten minutes of that,
and for a whole path. Every `OutsideStart` is answered while the daemon's channel is open: one that
`kuid` will not start is answered `NoProgram`, and `kuid` does not look for a program.
When the daemon's channel ends the card goes, nothing is answered, and what was chosen is
forgotten. Neither the file's name nor its place is in a log, and `kuid` opens none of it.

| Computer | What `kuid` calls | What opens the file |
|---|---|---|
| Linux | `xdg-open` | the program the computer uses for its kind |
| macOS | `/usr/bin/open` | the program the computer uses for its kind |
| Windows | `ShellExecuteExW`, by the verb `openas` and the mask `SEE_MASK_INVOKEIDLIST` | what the person picks in the system's "Open with" picker |
| Windows, where that call fails, other than because the person cancelled, for a kind Kotton opens outside | `ShellExecuteW`, by the verb `open` | the program the computer uses for its kind |

On Linux and macOS that program has the null device for its three standard streams, and a process
group of its own. One that ends with a failure within five seconds is `NoProgram`, and one still
running then has the file. On Windows each call is given the path as the file, no parameters, and no
handle, and a path with a NUL in it is refused. `kuid` does not wait for the picker to close, so
closing it with nothing picked is still `Started`. `kuid` holds the file's kind itself before the
default program opens it, by the list in `kotton-wire` that the daemon holds an ask to. For any
other kind the default program is not asked, and the answer is `NoProgram`. At the `debug` level the
log has the system's code for each call that failed or was cancelled, and not which file it was for.
On a Windows 11 computer the first call, made outside `kuid`, showed the picker for `.txt`, `.docx`
and a kind Windows does not know. Inside `kuid` it is type-checked and was not run on such a
computer.

As `kuid` starts, on every computer, it takes every environment variable of Kotton's out of its own
environment but the four it reads later, so no program it starts is given another. Those are
`KUID_DECORATIONS`, whether the window draws a frame, and `KUID_PRESENT_LOG`, `KUID_RASTER_LOG` and
`KUID_FRAME_TIMES`, three switches for its log. On Linux and macOS the program that opens a file is
not given those either; on Windows it is. On Linux and macOS, any descriptor `kuid` was itself
started with beyond the standard three is marked then too, and closes in every program `kuid`
starts.

## The cards about a drive

When the daemon asks, `kuid` draws a card about a drive over the window that asked: one to make a
drive on, one that shows a drive only this computer has and renames it, one that adds a drive a host
keeps, or one that shows such a drive, gives it another host and ejects it. The requests and answers
are `DriveCardRaise`, `DriveCardNow`, `DriveCardWithdraw` and `DriveCardAnswered` in `kotton-wire`.
Each is a card as those above are: one at a time, over the window that asked and gone with it, with
every key and every use of the pointer its own, the release of the key that ends it included. None
names an app. What is typed on one goes to the daemon and is in no log.

"New drive" has a field for the name, with the keyboard, "Cancel" and "Make drive". The card of a
drive only this computer has shows the drive's name, "Done", a row that says there is one copy and opens to say what that means,
and a "Files and Trash" row with the size of the files in the drive, Trash included, which has no
number until the daemon says one. A click on the name, or Enter on it, makes it a field. Enter, or a click elsewhere on the card,
sends the name. Escape leaves it as it was, and closes the card where no name is being changed. A name
that is empty or as it was is not sent.

Where the daemon says who can keep a new drive, "New drive" lists them under the name, "Which
computer keeps it": "This computer's host", with "The only full copy is on this computer.", and
"Only this computer". None is chosen beforehand, and "Make drive" does nothing until one is; Enter in
the name goes to the list. Where the daemon names nobody there is no list.

The card that adds a drive has its name, "Hosted by" and the host's name, "Keep all of it" and "Open
when needed", and "Cancel" and "Add". Neither way is chosen beforehand, and "Add" does nothing until
one is. After a recovery "Keep all of it" is chosen, a line asks "Last step. How should this
computer hold \<drive>?", and "Cancel" is "Later". Where this computer still keeps something the host
has not shown it holds, a line above the two ways says so.

The card of a drive a host keeps has its name, "Done", its "Host" and whether that is reached now or
the connection to it is off on this computer, whether all of it is on this computer or it opens when
needed, how many copies there are, "Change host", and "Eject from this computer" where the daemon
says it can be ejected. Where no host is known here to keep the drive, "Host" is "None on this
computer yet", and where not all of it is here the card says "Only some of it is on this computer".
"Change host" ends the card, and what follows is asked on the cards above. Where something has not reached the
host, that opens in place to say so, with the keyboard on "Cancel" and an "Eject" of its own, which
acts once that has been shown for half a second. Escape there is "Cancel".

Typing goes into a field at once, by an input method and by a paste too. Cancel, "Done" and Escape
close the card at once. Everything else acts once the card has been shown for half a second. "Done"
with a new name in the field sends the name first, and the card closes when the daemon says the new
name.

| What `kuid` answers `DriveCardRaise` | When |
|---|---|
| `Named` | the person gave a name; the card stays up until the daemon withdraws it, or says why the name was refused, which is under the field |
| `NamedFor` | the same, on a card that lists who can keep the drive: the name, and the one that was chosen |
| `Add` | "Add", with the way that was chosen: `All` or `WhenNeeded`. The card is down |
| `Eject` | "Eject". The card is down |
| `ChangeHost` | "Change host". The card is down |
| `Closed` | "Cancel", "Later", "Done" or Escape. The card is down |
| `NotShown` | the window that asked is not there or is minimised, or went while the card was up; or another card or a file dialog is up |

## Build

```sh
cargo build --release -p kuid --features kuid-desktop,kuid-gpu
```

| Features | What it is |
|---|---|
| `kuid-desktop,kuid-gpu` | what ships. It draws on a graphics card. On a machine with none it says so and exits with status 4 without opening a window |
| `kuid-desktop` | draws on the processor. Only the checks use it |
| none | exits at once with status 4, for a machine that shows no window |

`rust-toolchain.toml` names the compiler. The build also needs Python 3, and on Linux the
fontconfig headers (`libfontconfig1-dev`).

## The desk

`desk/` is a Kotton app like any other: a WebAssembly component built with
[kotton-sdk](https://github.com/kottonllc/kotton-sdk), which `kuid` neither ships nor knows by
name. It draws the background and a dock. The dock holds a switch between light and dark, Files,
and the person's spot: their initial and the name this device has for them, or a plain figure
when it has none. The spot does nothing when it is clicked.

What a click would act on has a ring while the pointer is on it. Files has a dot under its tile
while it has a window, minimised or not. The daemon tells the desk that the open windows changed,
and the desk asks for the list, which gives each window's app by name and not by id, so the dot
is for any app whose name is Files. The desk keeps nothing else of the list.

A click on Files asks the daemon, through the contract's `apps` interface, to open
`kotton.files`. The desk names that one id itself. An app the desk asks for must be beside the
daemon, in `apps/<id>/`. The desk makes the same ask when Files is open; a daemon that answers it
with a restore has `kuid` bring the window to the front, out of a minimise too. The ask is only
queued: when Files is missing or does not start, the daemon's log says so and the desk is not
told. The desk logs an ask that was refused, and the dock shows neither. The desk needs a daemon
at or after the commit of kotton that `Cargo.toml` names.

`just desk` builds it to `desk/target/wasm32-wasip2/release/desk.wasm` and runs its checks. It
fetches kotton-sdk at the commit `desk/Cargo.toml` names; `rust-toolchain.toml` names the
target. `desk/` is a workspace of its own, so building `kuid` fetches no kit.

The daemon looks for `desk/app.wasm` and `desk/manifest.toml` beside its own executable. The
first is that component under another name, and the second is `desk/manifest.toml` here.

Every colour, length and type size is named once, in `desk/src/tokens.rs`. Every start is light:
the contract gives an app no place to keep a choice without a grant, and the desk asks for none.

## Checks

`just lint` runs every check for `kuid` but the sign-off and the Windows build, which have their
own workflows: the text rules in `scripts/hygiene.sh`, formatting, clippy for each row of the
table above, the tests with and without the graphics-card renderer, and `just window`. Install
`just` with `cargo install just --locked --version 1.60.0`.

- `just window` opens an empty window on a virtual display, with no daemon. It types into a
  prompt and reads the answer, and holds the status `kuid` leaves with when its input closes,
  with a window open and with none, when an answer cannot be written, and when it is sent a
  frame longer than any it reads. It sends a request `kuid` does not know, and holds that it is
  answered and that `kuid` stays. It asks seven of the front door's questions, holds that each is drawn, and
  answers them from the keyboard. It closes the desk under a question, and asks one after, and
  holds that both are drawn and answered. It opens the computer's file dialogs with a script in
  their place, and holds that the card comes before the one to save copies, scrolls and cancels.
  It opens files in another program with a script in place of `xdg-open`, and holds that
  "Continue" starts nothing by itself, that the daemon's ask after it starts the script once, and that the
  script is given none of `kuid`'s descriptors. It right clicks on an app's window, and holds that
  the app is sent one `contextmenu`, and none while a card is up. It closes the window as the
  computer does, and holds that `kuid` leaves at once, or asks first where the daemon said so.
  It needs `python3`, `xvfb`, `xdotool`, `x11-utils`,
  `libx11-xcb1`, `libxi6` and `libxkbcommon-x11-0`.
- `just desk` runs the desk's checks. It is not part of `just lint`; GitHub's `lint` job runs
  both. It checks formatting, clippy for the component and for
  the tests, the tests, the desk's pages in pixels on the processor, and that what it built is a
  component that reaches no more of the contract than it draws with, the list of open windows
  and the ask to open an app.
- `just desk-pictures <folder>` draws the desk in `kuid` on a virtual display and saves
  `desk-light.png` and `desk-dark.png`, `app-field-light.png` and `app-field-dark.png`, an app's
  field with its value selected, which it then types into, and `outside-card-light.png` and `outside-card-dark.png`,
  the card that asks before a file is opened in another program, `host-keepers-`,
  `host-keepers-chosen-`, `host-home-`, `host-working-`, `host-ready-` and `host-stopped-`, each in
  light and dark, the cards about a host on this computer, and `close-asks-light.png` and
  `close-asks-dark.png`, the card that asks before the smallest window closes. It needs what
  `just window` needs, and ImageMagick.
- `just door-pictures <folder>` draws the front door's questions the same way and saves a
  picture of each, the dark ones over the ground a dark desk leaves when it closes. Then it draws
  the cards that give a drive another host, `change-host-`, each in light and dark, and holds that the
  host file `kuid` saved is the host's line.
- No test in the gate needs a graphics card. The one that follows a frame from a document to
  pixels is
  `chrome_tests::a_translucent_panel_composites_over_the_base_rather_than_replacing_it`.
- The tests marked `ignored` that need a graphics card run with
  `cargo test -p kuid --features kuid-desktop,kuid-gpu -- --ignored`.
  On Mesa's software Vulkan driver two of them fail, here and in the reference tree:
  `a_title_bars_material_and_a_windows_edge_through_the_pass_match_the_executor` and
  `the_prompts_dim_through_the_pass_matches_the_executor`.
- The `windows` workflow builds what ships with Microsoft's toolchain, runs the tests, and
  starts the program once on a machine with no graphics card.

## The pin on kotton

`kuid` uses two of Kotton's crates, `kotton-wire` and `kotton-ipc`, at one commit of
kottonllc/kotton that `Cargo.toml` names. Moving that commit is a pull request here.

## Not built yet

- On macOS, Quit in the application menu or the Dock ends `kuid` without the card that asks first.
- The daemon raises none of the cards about a host on this computer, and names nobody who can keep a
  new drive. What `kuid` draws of them is held by its tests and `just desk-pictures`.
- Nothing on the unlock card leads to a new identity.
- A question's card does not scroll. The window asks to be no smaller than 520 by 692, which holds
  the tallest card, a welcome that says why an answer was not taken. A display or a window manager
  that gives it less cuts a card off.
- The dock opens Files and no other app: the contract has no call that says what is installed.
- Nothing in the window reopens a closed desk.
- CSS `light-dark()` in an app's stylesheet gives its light colour in both themes: the style
  engine blitz uses does not answer it. A `prefers-color-scheme` rule is what follows the theme.
- Nothing is copied out of a field, on a card or in an app's page.
- In an app's page a selection is not made by dragging, and it is one light blue in both themes. A
  field with light text in the dark theme needs dark text on it while it has the focus.
- A text area and a password field in an app's page take no keys: they go to the app.
- Nothing reduces motion. `kuid` follows what the desk's page says, and the desk has no setting
  for it and no call that tells it the person's. The operating system's is not read.
- The computer's own chooser of programs on Linux and macOS, where the default program opens the file.
- No file has been opened in another program on Windows or macOS, and the Windows picker has not been
  seen.
- It has not been run from this repository on a real Windows PC.

Comments in `kuid/` name decisions and records by identifiers that begin DEC-, IDEA-, RFC- or
TASK-. Those identifiers name pages of the reference tree this code came from.

## Contributing

Contributions follow kottonllc/kotton's
[CONTRIBUTING.md](https://github.com/kottonllc/kotton/blob/main/CONTRIBUTING.md), and
every commit is signed off by its author (`git commit -s`).

## Licence

AGPL-3.0-or-later. See [LICENSE](LICENSE). The fonts are under the SIL Open Font License 1.1;
see [`ui/fonts/OFL.txt`](ui/fonts/OFL.txt).
