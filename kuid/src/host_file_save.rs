// SPDX-License-Identifier: AGPL-3.0-or-later
//! **The host file a person saves** ([`kotton_wire::host_file`]), written here and nowhere else, into
//! the folder they picked. It holds the host's line and a line end. The daemon is told nothing of it,
//! and nothing here logs.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use kotton_wire::host_file;
use kotton_wire::line::InstanceLine;

/// Why no file was saved, which the card says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotSaved {
    /// The computer could not show its folder dialog.
    NoDialog,
    /// It could not be written there.
    NotWritten,
    /// Something else there has the file's name.
    NameTaken,
}

impl NotSaved {
    pub(crate) fn words(self) -> &'static str {
        match self {
            Self::NoDialog => "Kotton could not show your folders.",
            Self::NotWritten => "The file could not be saved there. Choose another folder.",
            Self::NameTaken => {
                "Another file there has that name. Nothing was saved. Choose another folder."
            }
        }
    }
}

/// What became of the ask to save: the name of the folder the file is in, or why there is none, or
/// nothing where the person closed the dialog.
pub(crate) type Ended = Option<Result<String, NotSaved>>;

/// Save the file of the host `line` is of in the folder the dialog ended with, as
/// [`crate::pick::Answer`] has it. It waits for the disk, so it is not called on the event loop.
pub(crate) fn save(line: &str, picks: Option<Vec<PathBuf>>) -> Ended {
    match picks.as_deref() {
        None => Some(Err(NotSaved::NoDialog)),
        Some([]) => None,
        Some([folder, ..]) => Some(save_in(line, folder)),
    }
}

fn save_in(line: &str, folder: &Path) -> Result<String, NotSaved> {
    let (key, _) = host_file::host_at(line).map_err(|_| NotSaved::NotWritten)?;
    let line = InstanceLine::parse(line.trim()).map_err(|_| NotSaved::NotWritten)?;
    let path = folder.join(host_file::name(&key));
    // The name is the host's, so what is there is the same host's file from before, or is not
    // Kotton's to replace.
    if path.symlink_metadata().is_ok() && !is_of(&path, &key) {
        return Err(NotSaved::NameTaken);
    }
    std::fs::File::create(&path)
        .and_then(|mut file| {
            file.write_all(host_file::write(&line).as_bytes())?;
            file.sync_all()
        })
        .map_err(|_| NotSaved::NotWritten)?;
    let name = folder.file_name().unwrap_or(folder.as_os_str());
    Ok(name.to_string_lossy().into_owned())
}

/// Whether the file at `path` is the host file of the host under `key`, with nothing else in it: one
/// line that is the host's, and blanks.
fn is_of(path: &Path, key: &[u8; 32]) -> bool {
    // A pipe or a device is not opened: it may never end.
    if !path.symlink_metadata().is_ok_and(|it| it.is_file()) {
        return false;
    }
    let mut held = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| {
            file.take(host_file::MAX_BYTES as u64 + 1)
                .read_to_end(&mut held)
        })
        .ok()
        .filter(|_| held.len() <= host_file::MAX_BYTES)
        .and_then(|_| std::str::from_utf8(&held).ok())
        .map(|held| held.strip_prefix('\u{feff}').unwrap_or(held).trim())
        // A host's line has no blank in it, and what follows one is a person's own.
        .filter(|line| !line.contains(char::is_whitespace))
        .and_then(|line| host_file::host_at(line).ok())
        .is_some_and(|(of, _)| of == *key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host_line::tests::host;

    const NAME: &str = "host-c4c4c4c4.kotton-host";

    /// An empty folder of its own, called Documents.
    fn folder(test: &str) -> PathBuf {
        let of = format!("kuid-save-{}-{test}", std::process::id());
        let folder = std::env::temp_dir().join(of).join("Documents");
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn inside(folder: &Path) -> Vec<String> {
        let names = std::fs::read_dir(folder).unwrap();
        names
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    fn gone(folder: &Path) {
        std::fs::remove_dir_all(folder.parent().unwrap()).unwrap();
    }

    /// **The host's line and a line end, and nothing else**, under the name of the host's key. Saved
    /// again it is the same one file, with the address the host has now.
    #[test]
    fn the_file_saved_is_the_line_and_a_line_end() {
        let folder = folder("line");
        let before = host().replace("1ecb007109", "1ecb007108");
        assert_ne!(before, host());
        for line in [before, host()] {
            let saved = save(&line, Some(vec![folder.clone()]));
            assert_eq!(saved, Some(Ok("Documents".to_owned())));
            assert_eq!(inside(&folder), [NAME]);
            let held = std::fs::read(folder.join(NAME)).unwrap();
            assert_eq!(held, format!("{line}\n").into_bytes());
        }
        gone(&folder);
    }

    #[test]
    fn a_closed_dialog_saves_nothing() {
        assert_eq!(save(&host(), Some(Vec::new())), None);
        assert_eq!(save(&host(), None), Some(Err(NotSaved::NoDialog)));
    }

    /// What has the name and is not that host's file stays as it is.
    #[test]
    fn a_file_that_is_not_that_hosts_is_not_written_over() {
        let folder = folder("taken");
        let path = folder.join(NAME);
        let picked = || Some(vec![folder.clone()]);
        for held in [
            "a shopping list".to_owned(),
            format!("{}\nthe one in the study\n", host()),
            format!("{} the one in the study", host()),
            format!("{}\n{}", host(), " ".repeat(host_file::MAX_BYTES)),
        ] {
            std::fs::write(&path, &held).unwrap();
            assert_eq!(save(&host(), picked()), Some(Err(NotSaved::NameTaken)));
            assert_eq!(std::fs::read(&path).unwrap(), held.into_bytes());
        }
        // One whose line end was changed on its way is the same file.
        std::fs::write(&path, format!("\u{feff}{}\r\n\r\n", host())).unwrap();
        assert!(matches!(save(&host(), picked()), Some(Ok(_))));
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert_eq!(save(&host(), picked()), Some(Err(NotSaved::NameTaken)));
        gone(&folder);
        assert_eq!(save(&host(), picked()), Some(Err(NotSaved::NotWritten)));
    }

    #[test]
    fn what_is_no_hosts_line_is_not_saved() {
        let folder = folder("other");
        for line in crate::host_line::tests::others() {
            let saved = save(&line, Some(vec![folder.clone()]));
            assert_eq!(saved, Some(Err(NotSaved::NotWritten)));
        }
        assert!(inside(&folder).is_empty());
        gone(&folder);
    }
}
