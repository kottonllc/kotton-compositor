// SPDX-License-Identifier: AGPL-3.0-or-later
//! **The file a person picked for their host's line** ([`crate::host_line`]), read here and nowhere
//! else. The daemon is told the line, and never the file's name or its place. Nothing here logs,
//! and what is refused is not repeated: it may be any file, a person's words among them.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

use crate::field::Held;
use crate::host_line::{self, Refused, LINE_MAX};
use kotton_wire::LineRefusal;

/// The most bytes a file that holds the line may have.
const FILE_MAX: usize = 4096;

/// What became of the ask for a file: its line, or why there is none, or nothing where the person
/// closed the dialog.
pub(crate) type Chosen = Option<Result<Held, Refused>>;

/// What the dialog ended with, as [`crate::pick::Answer`] has it. It waits for the disk, so it is
/// not called on the event loop.
pub(crate) fn chosen(picks: Option<Vec<PathBuf>>) -> Chosen {
    match picks.as_deref() {
        None => Some(Err(Refused::NoDialog)),
        Some([]) => None,
        Some([path]) => Some(line_of(path)),
        Some(_) => Some(Err(Refused::ManyFiles)),
    }
}

/// The first line of the file at `path` that is not blank, where it is a host's.
fn line_of(path: &Path) -> Result<Held, Refused> {
    // A pipe or a device is not opened: it may never end.
    if !path.is_file() {
        return Err(Refused::FileNotRead);
    }
    // Room for the read that finds the end, so that the buffer does not move and leave a copy.
    let mut held = Zeroizing::new(Vec::with_capacity(FILE_MAX + 64));
    std::fs::File::open(path)
        .and_then(|file| file.take(FILE_MAX as u64 + 1).read_to_end(&mut held))
        .map_err(|_| Refused::FileNotRead)?;
    if held.len() > FILE_MAX {
        return Err(Refused::FileTooLarge);
    }
    let text = std::str::from_utf8(&held).map_err(|_| Refused::FileNotALine)?;
    // Some editors begin a file with a mark that says how it is written.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let line = text.lines().map(str::trim).find(|line| !line.is_empty());
    let line = line.ok_or(Refused::FileNotALine)?;
    match host_line::read(line) {
        Ok(_) if line.chars().count() > LINE_MAX => Err(Refused::TooLong),
        Ok(_) => Ok(line.into()),
        Err(LineRefusal::NotWhole) => Err(Refused::FileNotALine),
        Err(why) => Err(Refused::Line(why)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host_line::tests::{host, others};

    /// What becomes of a file that holds `bytes`.
    fn file(name: &str, bytes: &[u8]) -> Chosen {
        let name = format!("kuid-line-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, bytes).unwrap();
        let read = chosen(Some(vec![path.clone()]));
        std::fs::remove_file(path).unwrap();
        read
    }

    #[test]
    fn the_first_line_that_is_not_blank_is_the_line() {
        let line = host();
        let held = format!("\r\n  \n {line} \r\nsomething else\n");
        assert_eq!(
            file("good", held.as_bytes()),
            Some(Ok(line.as_str().into()))
        );
        let marked = format!("\u{feff}{line}\r\n");
        assert_eq!(
            file("marked", marked.as_bytes()),
            Some(Ok(line.as_str().into()))
        );
        let most = format!("{line}\n{}", " ".repeat(FILE_MAX - line.len() - 1));
        assert_eq!(
            file("most", most.as_bytes()),
            Some(Ok(line.as_str().into()))
        );
    }

    #[test]
    fn a_wrong_file_is_refused_and_a_closed_dialog_says_nothing() {
        let over = format!("{}{}", host(), " ".repeat(FILE_MAX));
        assert_eq!(
            file("over", over.as_bytes()),
            Some(Err(Refused::FileTooLarge))
        );
        for wrong in [
            "",
            "\n \n",
            "a shopping list\n",
            &format!("notes\n{}", host()),
        ] {
            let read = file("wrong", wrong.as_bytes());
            assert_eq!(read, Some(Err(Refused::FileNotALine)), "{wrong}");
        }
        let binary = file("binary", &[0xff, 0xfe, 0]);
        assert_eq!(binary, Some(Err(Refused::FileNotALine)));
        let other = file("other", others()[0].as_bytes());
        assert_eq!(other, Some(Err(Refused::Line(LineRefusal::AnotherKind))));

        let long = file("long", host_line::tests::long().as_bytes());
        assert_eq!(long, Some(Err(Refused::TooLong)));

        let folder = std::env::temp_dir();
        assert_eq!(
            chosen(Some(vec![folder.clone()])),
            Some(Err(Refused::FileNotRead))
        );
        let gone = folder.join("kuid-line-that-is-not-there");
        assert_eq!(chosen(Some(vec![gone])), Some(Err(Refused::FileNotRead)));
        let two = vec![folder.clone(), folder];
        assert_eq!(chosen(Some(two)), Some(Err(Refused::ManyFiles)));
        assert_eq!(chosen(None), Some(Err(Refused::NoDialog)));
        assert_eq!(chosen(Some(Vec::new())), None);
    }
}
