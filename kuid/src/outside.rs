// SPDX-License-Identifier: AGPL-3.0-or-later
//! **The computer's own program for a file**: starting it, once the person chose Open on the card
//! ([`crate::pick::Note`]).
//!
//! The daemon made the copy at the path and removes it. This module hands the path to the call that
//! starts the program, opens and reads nothing there, and logs nothing. `scripts/hygiene.sh` holds
//! that it names no call that would.
//!
//! `kuid`'s standard input and output are its channel to the daemon, so the program is given
//! neither, nor the log.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;

use kotton_wire::ipc::SecretText;
use kotton_wire::kuid_ipc::OutsideAnswer;

/// Whether the computer took the file to open. `false` where it has no program for it, and where
/// the call failed.
pub(crate) type Taken = Pin<Box<dyn Future<Output = bool> + Send>>;

/// Where programs are started: on the computer ([`Computer`]), or in a test's script.
pub(crate) trait Programs {
    /// Start the computer's program for the file at `path`. Called on the main thread once the
    /// person chose Open, and it does not wait: the answer is awaited on another.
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
            // What is not a whole path could be read as an option, an address or a program's name.
            match Path::new(path.expose()) {
                path if path.is_absolute() => hand_over(path, tell),
                _ => tell(false),
            }
        });
        // One that could not be started tells nothing.
        Box::pin(async move { told.await.unwrap_or(false) })
    }
}

/// What the daemon is told once the person chose Open.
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

/// Whether `name` is an environment variable of Kotton's.
#[cfg(unix)]
fn is_kottons(name: &std::ffi::OsStr) -> bool {
    let name = name.as_encoded_bytes();
    [
        "KOTTON_", "KUID_", "KUSERD_", "KVAULTD_", "KSYNCD_", "KQUICD_",
    ]
    .iter()
    .any(|ours| name.starts_with(ours.as_bytes()))
}

/// The call that opens the file at `path`, from a process with the environment variables `named`.
/// Its three standard streams are the null device, so it holds no end of the daemon's channel or of
/// the log. It has a process group of its own, so what is sent to `kuid`'s does not end it. Every
/// other descriptor of `kuid`'s is opened to close at a start.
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
    for ours in named.filter(|name| is_kottons(name)) {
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

/// Open the file at `path`, and `tell` whether the computer took it. The shell starts the program,
/// by the verb `open`, and that call has no way to hand it a handle of this process's.
#[cfg(windows)]
fn hand_over(path: &Path, tell: impl FnOnce(bool)) {
    tell(opener::open(path).is_ok());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **The answer after Open is one of two**, and neither says more than whether it was taken.
    #[test]
    fn what_is_told_after_open() {
        assert_eq!(answer(true), OutsideAnswer::Started);
        assert_eq!(answer(false), OutsideAnswer::NoProgram);
    }

    /// **A path that is not whole starts nothing.**
    #[test]
    fn what_is_not_a_whole_path_is_not_taken() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        for path in ["", "a.pdf", "-h", "https://example.org/", "mailto:a"] {
            let taken = Computer.start(SecretText::new(path));
            assert!(!runtime.block_on(taken), "{path}");
        }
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
