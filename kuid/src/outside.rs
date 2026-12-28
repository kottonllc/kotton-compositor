// SPDX-License-Identifier: AGPL-3.0-or-later
//! **The computer's own way to open a file**: starting it, for a card the person chose Continue on
//! ([`crate::pick::Note`], [`Chosen`]). On Linux and macOS it is the program the computer uses for the
//! file's kind. On Windows it is the system's "Open with" picker, and the person picks there. Where
//! that call fails it is the program the computer uses for the kind, for a kind Kotton opens outside.
//!
//! It takes two steps. The card is answered first, and nothing starts then. The daemon writes the
//! copy once it is told so, asks for the start with where the copy is, and removes it later. This
//! module hands the path to the call that starts, opens and reads nothing there, and logs nothing.
//! `scripts/hygiene.sh` holds that it names no call that would. On Windows the system's code for a call
//! that failed is logged by [`crate::log_failed_start`], which is given no path.
//!
//! `kuid`'s standard input and output are its channel to the daemon, so what is started is handed
//! neither, nor the log.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;

use kotton_wire::ipc::SecretText;
use kotton_wire::kuid_ipc::OutsideAnswer;

/// Whether the computer took the file to open. `false` where it has no program for it, and where
/// the call failed.
pub(crate) type Taken = Pin<Box<dyn Future<Output = bool> + Send>>;

/// How long a card the person chose Continue on may wait for the daemon to ask for its program, in
/// seconds. The daemon writes the copy meanwhile, which may be of a large file. One that waited
/// longer starts nothing.
const KEPT_FOR: f64 = 600.0;

/// **The cards the person chose Continue on**, by the id of each and when, on the app's clock, whose
/// program has not been asked for yet.
#[derive(Default)]
pub(crate) struct Chosen(std::collections::HashMap<u64, f64>);

impl Chosen {
    /// The person chose Continue on the card `id`.
    pub(crate) fn choose(&mut self, id: u64, now: f64) {
        self.0.retain(|_, at| now - *at <= KEPT_FOR);
        self.0.insert(id, now);
    }

    /// Forget the card `id`, and say whether the person chose Continue on it within [`KEPT_FOR`].
    pub(crate) fn take(&mut self, id: u64, now: f64) -> bool {
        self.0.remove(&id).is_some_and(|at| now - at <= KEPT_FOR)
    }

    /// Forget the card `id`.
    pub(crate) fn forget_one(&mut self, id: u64) {
        self.0.remove(&id);
    }

    /// The daemon that raised them is gone.
    pub(crate) fn forget(&mut self) {
        self.0.clear();
    }
}

/// Whether `path` is a whole one. What is not could be read as an option, an address or a program's
/// name.
pub(crate) fn is_whole(path: &SecretText) -> bool {
    Path::new(path.expose()).is_absolute()
}

/// Where programs are started: on the computer ([`Computer`]), or in a test's script.
pub(crate) trait Programs {
    /// Start what opens the file at `path`, which is whole ([`is_whole`]). Called on
    /// the main thread, and it does not wait: the answer is awaited on another.
    fn start(&self, path: SecretText) -> Taken;
}

/// The computer's own programs.
pub(crate) struct Computer;

impl Programs for Computer {
    fn start(&self, path: SecretText) -> Taken {
        let (tell, told) = tokio::sync::oneshot::channel();
        // A thread of its own: on a desktop with no service to ask, `xdg-open` is the program
        // until the person closes it.
        let thread = std::thread::Builder::new().name("opens outside".to_owned());
        let _ = thread.spawn(move || {
            let tell = |taken| {
                let _ = tell.send(taken);
            };
            hand_over(Path::new(path.expose()), tell);
        });
        // One that could not be started tells nothing.
        Box::pin(async move { told.await.unwrap_or(false) })
    }
}

/// What the daemon is told of a program it asked for.
pub(crate) fn answer(taken: bool) -> OutsideAnswer {
    if taken {
        OutsideAnswer::Started
    } else {
        OutsideAnswer::NoProgram
    }
}

/// The program that opens a file in the one the computer uses for its kind.
#[cfg(unix)]
const OPENER: &str = if cfg!(target_os = "macos") {
    "/usr/bin/open"
} else {
    "xdg-open"
};

/// How long [`OPENER`] has to say that it could not. One that is still there after it has the file.
#[cfg(unix)]
const SAYS_WITHIN: std::time::Duration = std::time::Duration::from_secs(5);

/// The call that opens the file at `path`, from a process with the environment variables `named`.
/// Its three standard streams are the null device, so it holds no end of the daemon's channel or of
/// the log. It has a process group of its own, so what is sent to `kuid`'s does not end it. No
/// other descriptor of `kuid`'s outlives the start ([`crate::handed`]).
#[cfg(unix)]
fn opening(path: &Path, named: impl Iterator<Item = std::ffi::OsString>) -> std::process::Command {
    use std::os::unix::process::CommandExt as _;
    use std::process::Stdio;
    let mut opening = std::process::Command::new(OPENER);
    opening
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    for ours in named.filter(|name| crate::handed::is_kottons(name)) {
        opening.env_remove(ours);
    }
    opening
}

/// Open the file at `path`, and `tell` whether the computer took it.
#[cfg(unix)]
fn hand_over(path: &Path, tell: impl FnOnce(bool)) {
    let named = std::env::vars_os().map(|(name, _)| name);
    let Ok(mut opener) = opening(path, named).spawn() else {
        return tell(false);
    };
    let asked = std::time::Instant::now();
    while asked.elapsed() < SAYS_WITHIN {
        if let Ok(Some(ended)) = opener.try_wait() {
            return tell(ended.success());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    tell(true);
    // Its end is waited for, so that nothing is left of it.
    let _ = opener.wait();
}

/// One way Windows is asked to open a file, named for the log.
#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    /// The system's "Open with" picker.
    Picker,
    /// The computer's default program for the file's kind.
    Default,
}

/// The system's code where the person cancelled what it showed them.
#[cfg(any(windows, test))]
const CANCELLED: u32 = 1223;

/// Whether Windows took the file, by the picker or, only where that call fails, by the default
/// program. The person cancelling is no failure of the picker, so nothing is asked after it. Nor is
/// anything where `default_may` is `false` ([`default_may_open`]). `ask` makes the call for a way, and
/// `failed` is told the system's code for each that did not go through.
#[cfg(any(windows, test))]
fn picker_or_default(
    default_may: bool,
    mut ask: impl FnMut(Way) -> Result<(), u32>,
    mut failed: impl FnMut(Way, u32),
) -> bool {
    match ask(Way::Picker) {
        Ok(()) => return true,
        Err(code) => {
            failed(Way::Picker, code);
            if code == CANCELLED {
                return true;
            }
        }
    }
    default_may
        && ask(Way::Default)
            .map_err(|code| failed(Way::Default, code))
            .is_ok()
}

/// Whether the file at `path` is of a kind the default program may be asked for: one of
/// `kotton_wire::runner::OUTSIDE_KINDS`, the list the daemon holds an ask to. In a name with a colon
/// the end is not the file's own, so it is of none.
#[cfg(any(windows, test))]
fn default_may_open(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    !name.contains(':') && kotton_wire::runner::is_opened_outside(name)
}

/// Ask the system for its "Open with" picker for the file at `path`, or for the default program where
/// that call fails ([`picker_or_default`]), and `tell` whether it took either ask. No call names a program, asks for a handle
/// back or waits for what it starts, and each gives the path as the file and never as a line of
/// parameters. The system asks that a thread have COM before it.
#[cfg(windows)]
fn hand_over(path: &Path, tell: impl FnOnce(bool)) {
    use winsafe::co::{COINIT, SEE_MASK, SW};
    use winsafe::prelude::Handle as _;
    let Some(path) = pickable(path) else {
        return tell(false);
    };
    let Ok(_com) = winsafe::CoInitializeEx(COINIT::APARTMENTTHREADED | COINIT::DISABLE_OLE1DDE)
    else {
        return tell(false);
    };
    let ask = |way| {
        let asked = match way {
            // The mask has the verb looked up in the file's own menu. Without it the picker is
            // refused for a kind of file that Windows knows.
            Way::Picker => winsafe::ShellExecuteEx(&winsafe::SHELLEXECUTEINFO {
                mask: SEE_MASK::INVOKEIDLIST,
                verb: Some("openas"),
                file: path,
                show: SW::SHOWNORMAL,
                ..Default::default()
            }),
            Way::Default => {
                winsafe::HWND::NULL.ShellExecute("open", path, None, None, SW::SHOWNORMAL)
            }
        };
        asked.map_err(|code| code.raw())
    };
    tell(picker_or_default(
        default_may_open(path),
        ask,
        crate::log_failed_start,
    ));
}

/// `path` as the picker is asked with it. `None` for one that is not whole, or that has a NUL, where
/// the system would read it to end.
#[cfg(windows)]
fn pickable(path: &Path) -> Option<&str> {
    let path = path.to_str().filter(|path| !path.contains('\0'))?;
    Path::new(path).is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **A start is answered one of two ways**, and neither says more than whether it was taken.
    #[test]
    fn what_is_told_of_a_start() {
        assert_eq!(answer(true), OutsideAnswer::Started);
        assert_eq!(answer(false), OutsideAnswer::NoProgram);
    }

    #[test]
    fn a_whole_path_is_told_from_what_is_not_one() {
        for path in ["", "a.pdf", "-h", "https://example.org/", "mailto:a"] {
            assert!(!is_whole(&SecretText::new(path)), "{path}");
        }
        let whole = if cfg!(windows) { "C:\\a.pdf" } else { "/a.pdf" };
        assert!(is_whole(&SecretText::new(whole)));
    }

    /// **A choice is good once, for its own card, and for ten minutes.**
    #[test]
    fn a_choice_is_taken_once_and_in_time() {
        let mut chosen = Chosen::default();
        assert!(!chosen.take(1, 0.0), "nothing was chosen");
        chosen.choose(1, 100.0);
        chosen.choose(2, 130.0);
        assert!(!chosen.take(3, 130.0));
        assert!(chosen.take(1, 700.0));
        assert!(!chosen.take(1, 700.0), "it was taken");
        assert!(!chosen.take(2, 730.5), "it waited too long");
        chosen.choose(4, 800.0);
        chosen.choose(5, 1500.0);
        assert_eq!(chosen.0.len(), 1, "what waited too long is let go");
        chosen.forget();
        assert!(!chosen.take(5, 1500.0));
    }

    /// **The picker is asked first, the default program only where that call fails, and the answer is
    /// that there is no program only where both do.** The person cancelling the picker is not a failure of it. Each code is told.
    #[test]
    fn the_default_program_is_asked_only_where_the_picker_fails() {
        for (picker, default, asked, failed, taken) in [
            (Ok(()), Ok(()), &[Way::Picker][..], &[][..], true),
            (Ok(()), Err(5), &[Way::Picker], &[], true),
            (
                Err(1155),
                Ok(()),
                &[Way::Picker, Way::Default],
                &[(Way::Picker, 1155)],
                true,
            ),
            (
                Err(1155),
                Err(5),
                &[Way::Picker, Way::Default],
                &[(Way::Picker, 1155), (Way::Default, 5)],
                false,
            ),
            (
                Err(CANCELLED),
                Ok(()),
                &[Way::Picker],
                &[(Way::Picker, 1223)],
                true,
            ),
            (
                Err(5),
                Ok(()),
                &[Way::Picker, Way::Default],
                &[(Way::Picker, 5)],
                true,
            ),
        ] {
            let (mut asks, mut failures) = (Vec::new(), Vec::new());
            let ask = |way| {
                asks.push(way);
                match way {
                    Way::Picker => picker,
                    Way::Default => default,
                }
            };
            let told = picker_or_default(true, ask, |way, code| failures.push((way, code)));
            assert_eq!(told, taken, "{picker:?}, {default:?}");
            assert_eq!(asks, asked);
            assert_eq!(failures, failed);
        }
    }

    /// **The default program is not asked for a kind Kotton does not open outside**, and the answer is
    /// then what became of the picker.
    #[test]
    fn the_default_program_is_not_asked_for_another_kind() {
        for (picker, taken) in [(Ok(()), true), (Err(CANCELLED), true), (Err(1155), false)] {
            let mut asks = Vec::new();
            let ask = |way| {
                asks.push(way);
                picker
            };
            assert_eq!(picker_or_default(false, ask, |_, _| ()), taken);
            assert_eq!(asks, [Way::Picker], "{picker:?}");
        }
    }

    /// **The kind is the end of the file's own name, in either case.**
    #[test]
    fn the_kinds_the_default_program_may_be_asked_for() {
        for kind in kotton_wire::runner::OUTSIDE_KINDS {
            assert!(default_may_open(&format!("C:\\o\\5f\\a.{kind}")), "{kind}");
        }
        for path in ["C:\\o\\Letter to Zoe.DOCX", "C:/o/a.Pdf"] {
            assert!(default_may_open(path), "{path}");
        }
        for path in [
            "",
            "C:\\o\\a",
            "C:\\o\\pdf",
            "C:\\o\\.pdf",
            "C:\\o.pdf\\a",
            "C:\\o.pdf\\",
            "C:\\o\\a.pdf.exe",
            "C:\\o\\a.pdf.",
            "C:\\o\\a.pdf ",
            "C:\\o\\a.exe:b.pdf",
        ] {
            assert!(!default_may_open(path), "{path}");
        }
    }

    /// **The picker is asked for a whole path with no NUL in it**, and for no other. Nothing is asked
    /// for here, not even by the last call, which refuses before it would.
    #[cfg(windows)]
    #[test]
    fn the_picker_is_not_asked_for_a_bad_path() {
        for bad in [
            "",
            "a.pdf",
            "\\a.pdf",
            "C:a.pdf",
            "/select,C:\\a.pdf",
            "https://example.org/",
            "C:\\a.pdf\0.exe",
            "C:\\a.pdf\0",
        ] {
            assert_eq!(pickable(Path::new(bad)), None, "{bad:?}");
        }
        for good in ["C:\\a.pdf", "C:\\a b\\it's & (x).pdf"] {
            assert_eq!(pickable(Path::new(good)), Some(good));
        }
        let mut told = None;
        hand_over(Path::new("a.pdf\0"), |taken| told = Some(taken));
        assert_eq!(told, Some(false));
    }

    /// **What opens the file has the path and nothing of `kuid`'s**: the null device for each
    /// standard stream, a group of its own, and no variable of Kotton's. Nothing is started here:
    /// how a call is made up is read from how it prints.
    #[cfg(unix)]
    #[test]
    fn the_opener_is_given_none_of_kuids_streams() {
        let path = Path::new("/outside/5f/a file; $(x).pdf");
        let named = ["KOTTON_SECRETS", "KUID_RASTER_LOG", "DISPLAY", "MY_KOTTON_"];
        let opening = opening(path, named.into_iter().map(Into::into));
        assert_eq!(opening.get_program(), OPENER);
        assert_eq!(opening.get_args().collect::<Vec<_>>(), [path]);
        let gone: Vec<_> = opening.get_envs().collect();
        assert_eq!(gone.len(), 2);
        assert!(gone.contains(&("KOTTON_SECRETS".as_ref(), None)));
        assert!(gone.contains(&("KUID_RASTER_LOG".as_ref(), None)));

        let made_up = format!("{opening:#?}");
        let made_up: String = made_up.split_whitespace().collect();
        for given in [
            "stdin:Some(Null,)",
            "stdout:Some(Null,)",
            "stderr:Some(Null,)",
            "pgroup:Some(0,)",
        ] {
            assert!(made_up.contains(given), "{given} is not in {made_up}");
        }
    }
}
