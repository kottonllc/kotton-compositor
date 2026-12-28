// SPDX-License-Identifier: AGPL-3.0-or-later
//! **What `kuid` is handed as it starts**, and keeps from every program it starts: Kotton's
//! environment variables, and open descriptors beyond the three standard streams.
//!
//! A program has every variable of the one that started it, and every descriptor that is not marked
//! to close at a start. Rust marks those it opens. One that `kuid` was started with is not marked,
//! so it is marked here.

/// Keep what this process was handed from the programs it will start. Called first in `main`,
/// before there is another thread.
pub(crate) fn keep_from_programs() {
    drop_kottons_environment();
    #[cfg(unix)]
    close_at_a_start();
}

/// Mark every descriptor past the standard three to close in a program this process starts. Each
/// stays open here.
#[cfg(unix)]
fn close_at_a_start() {
    use nix::fcntl::{fcntl, FcntlArg, FdFlag};
    // Linux and macOS both list a process's own here. Without it, those a process has by default.
    let open: Vec<std::os::fd::RawFd> = match std::fs::read_dir("/dev/fd") {
        Ok(listed) => listed
            .filter_map(|fd| fd.ok()?.file_name().to_str()?.parse().ok())
            .collect(),
        Err(_) => (0..1024).collect(),
    };
    for fd in open.into_iter().filter(|fd| *fd > 2) {
        // The one the list was read through is closed by now, and there is nothing to mark.
        let _ = fcntl(fd, FcntlArg::F_SETFD(FdFlag::FD_CLOEXEC));
    }
}

/// Whether `name` is an environment variable of Kotton's. Windows does not tell the case of one.
pub(crate) fn is_kottons(name: &std::ffi::OsStr) -> bool {
    let name = name.as_encoded_bytes();
    [
        "KOTTON_",
        "KUID_",
        "KUSERD_",
        "KVAULTD_",
        "KSYNCD_",
        "KQUICD_",
        "KHTTPD_",
        "KDEVICED_",
    ]
    .iter()
    .any(|ours| starts_with(name, ours))
}

fn starts_with(name: &[u8], start: &str) -> bool {
    name.get(..start.len())
        .is_some_and(|there| there.eq_ignore_ascii_case(start.as_bytes()))
}

/// The environment variables of Kotton's that `kuid` reads, once it draws.
const READ_LATER: [&str; 4] = [
    "KUID_DECORATIONS",
    "KUID_PRESENT_LOG",
    "KUID_RASTER_LOG",
    "KUID_FRAME_TIMES",
];

/// Of the environment variables `named`, those `kuid` drops as it starts: every one of Kotton's but
/// those it reads.
fn dropped_at_start(
    named: impl Iterator<Item = std::ffi::OsString>,
) -> impl Iterator<Item = std::ffi::OsString> {
    let read = |name: &std::ffi::OsStr| {
        READ_LATER
            .iter()
            .any(|ours| name.eq_ignore_ascii_case(ours))
    };
    named.filter(move |name| is_kottons(name) && !read(name))
}

/// Take what the daemon's own environment has of Kotton's out of this process's, so that no program
/// it starts is given it, whichever call starts it.
fn drop_kottons_environment() {
    let named: Vec<_> = std::env::vars_os().map(|(name, _)| name).collect();
    for name in dropped_at_start(named.into_iter()) {
        std::env::remove_var(name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **`kuid` drops every variable of Kotton's as it starts but the four it reads**, and no other.
    #[test]
    fn kuid_keeps_none_of_kottons_variables_but_those_it_reads() {
        let kottons = [
            "KOTTON_SECRETS",
            "KUSERD_A",
            "KVAULTD_A",
            "KSYNCD_A",
            "KQUICD_A",
            "KHTTPD_A",
            "KDEVICED_A",
            "Kotton_Secrets",
            "KUID_ANOTHER",
            "KUID_RASTER_LOG_2",
        ];
        let kept = ["PATH", "MY_KOTTON_", "KOTTON", "K", ""];
        let kept = READ_LATER.into_iter().chain(kept);
        let named = kottons.into_iter().chain(kept).map(Into::into);
        assert_eq!(dropped_at_start(named).collect::<Vec<_>>(), kottons);
        assert!(is_kottons("KUID_RASTER_LOG".as_ref()));
    }

    /// **A descriptor `kuid` was started with closes in a program it starts**, and stays open here.
    #[cfg(unix)]
    #[test]
    fn a_descriptor_that_was_handed_over_closes_at_a_start() {
        use nix::fcntl::{fcntl, FcntlArg, FdFlag};
        let (read, write) = nix::unistd::pipe().unwrap();
        let marks = |fd| fcntl(fd, FcntlArg::F_GETFD).map(FdFlag::from_bits_truncate);
        for fd in [read, write] {
            assert_eq!(marks(fd), Ok(FdFlag::empty()));
        }
        close_at_a_start();
        for fd in [read, write] {
            assert_eq!(marks(fd), Ok(FdFlag::FD_CLOEXEC));
            nix::unistd::close(fd).unwrap();
        }
    }
}
