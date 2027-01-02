// SPDX-License-Identifier: AGPL-3.0-or-later
//! **The line that says where a person's host is**, as the card that asks for it reads it
//! ([`crate::door`]).
//!
//! A line is read whole, its opening part with it, before anything of it is dropped or drawn. Its
//! opening part says what kind of line it is, and is never drawn whole: the field keeps what comes
//! after it, and [`whole`] puts it back for the daemon.

use kotton_wire::ipc::OperatedService;
use kotton_wire::line::{Code, InstanceLine, INVITE_PREFIX, LINE_PREFIX};
use kotton_wire::{GivenRefusal, LineRefusal};
use zeroize::Zeroizing;

/// The most characters the field takes. A line that names a relay is longer than other text.
pub(crate) const LINE_MAX: usize = 1024;

/// The kind of a host's line, as the line writes it. No line has it anywhere but at its start.
const KIND: &str = "vault";

/// Why no line was taken, which the card says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    Line(LineRefusal),
    /// It is over [`LINE_MAX`].
    TooLong,
    /// The file is larger than one that holds a line.
    FileTooLarge,
    /// The file's first line is no line of a host's.
    FileNotALine,
    FileNotRead,
    /// More files than one were picked.
    ManyFiles,
    /// The computer could not show its file dialog.
    NoDialog,
    /// What a host gave, which the daemon did not take.
    Given(GivenRefusal),
    /// The file's line is whole and is not one that says where a host is.
    NotAHostFile,
}

impl Refused {
    pub(crate) fn words(self) -> &'static str {
        match self {
            Self::Line(LineRefusal::NotWhole) => {
                "That line is not whole, or not a host\u{2019}s. Check it against your copy."
            }
            Self::Line(LineRefusal::AnotherKind) => {
                "That line is for something else. Use your host\u{2019}s address."
            }
            Self::Line(LineRefusal::NoAddress) => {
                "That line does not say where your host can be reached."
            }
            Self::TooLong => "That line is too long for Kotton to take here.",
            Self::FileTooLarge => {
                "That file is too large to be the one with your host\u{2019}s line."
            }
            Self::FileNotALine => "That file does not start with your host\u{2019}s line.",
            Self::FileNotRead => "That file could not be read.",
            Self::ManyFiles => "Choose one file.",
            Self::NoDialog => "Kotton could not show your files. Paste the line instead.",
            Self::Given(GivenRefusal::NotRead) => "That is not something a host gives.",
            Self::Given(GivenRefusal::OnlySaysWhere) => {
                "That says where a host is. Paste its invite to use it."
            }
            Self::NotAHostFile => "That is not a host file. An invite is pasted here.",
        }
    }
}

/// Whether `text` begins as a line or an invite does.
pub(crate) fn begins(text: &str) -> bool {
    let text = text.trim_start();
    text.starts_with(LINE_PREFIX) || text.starts_with(INVITE_PREFIX)
}

/// `text` with its opening part, put back where it has none. Zeroed when dropped: anything may have
/// been typed in the field.
pub(crate) fn whole(text: &str) -> Zeroizing<String> {
    let mut line = Zeroizing::new(String::with_capacity(
        LINE_PREFIX.len() + KIND.len() + 2 + text.len(),
    ));
    if !begins(text) {
        line.extend([LINE_PREFIX, ":", KIND, ":"]);
    }
    line.push_str(text);
    line
}

/// Read a line, with its opening part or without it: where the host is and the end of its key, as
/// the card shows them.
pub(crate) fn read(text: &str) -> Result<String, LineRefusal> {
    let line = whole(text.trim());
    match Code::parse(&line) {
        Err(_) => Err(LineRefusal::NotWhole),
        Ok(Code::Line(InstanceLine {
            kind: OperatedService::Vault,
            ..
        })) => {
            let (key, at) = InstanceLine::vault(&line).map_err(|_| LineRefusal::NoAddress)?;
            Ok(format!("{at}, ends {:02x}{:02x}", key[30], key[31]))
        }
        Ok(_) => Err(LineRefusal::AnotherKind),
    }
}

/// What the field keeps of `text`: what comes after a host's opening part, as soon as that says
/// what kind it is. `None` where there is a kind anywhere else, and nothing of it is kept.
pub(crate) fn rest(text: &str) -> Option<&str> {
    let text = text.trim_start();
    let after = text
        .strip_prefix(LINE_PREFIX)
        .and_then(|t| t.strip_prefix(':'))
        .and_then(|t| t.strip_prefix(KIND));
    let rest = match after {
        None | Some("") => after.unwrap_or(text),
        Some(after) => after.strip_prefix(':')?,
    };
    let kind = |part: &[u8]| part.eq_ignore_ascii_case(KIND.as_bytes());
    let said = rest.as_bytes().windows(KIND.len()).any(kind);
    (!said).then_some(rest)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use kotton_wire::address::{Address, AddressList};
    use kotton_wire::line::InviteCode;

    /// A host's line, made up, which ends 9f3a.
    pub(crate) fn host() -> String {
        let at = AddressList::of_vault_text("203.0.113.9:7710").unwrap();
        format!(
            "{LINE_PREFIX}:{KIND}:{}9f3a@{}",
            "c4".repeat(30),
            at.to_hex()
        )
    }

    /// A host's line, whole, that is longer than the field takes: it names a kind of address that
    /// this build does not know.
    pub(crate) fn long() -> String {
        let one = host();
        let (head, at) = one.split_once("@01").unwrap();
        let line = format!("{head}@02{at}900200{}", "ab".repeat(512));
        assert!(read(&line).is_ok() && line.len() > LINE_MAX);
        line
    }

    /// Lines and invites that are whole and are no host's line.
    pub(crate) fn others() -> [String; 3] {
        let at = AddressList::of_relay_url("https://relay.example").unwrap();
        let relay = format!("{LINE_PREFIX}:relay:{}@{}", "c4".repeat(32), at.to_hex());
        let stand = InviteCode::Relay {
            key: [1; 32],
            addresses: at.clone(),
            invited: [2; 32],
            opens: [3; 32],
        };
        let join = InviteCode::Vault {
            key: [1; 32],
            words: "amber-basket-candle".into(),
            relay_key: [2; 32],
            relay_addresses: at,
        };
        [
            relay,
            Code::Invite(stand).to_text(),
            Code::Invite(join).to_text(),
        ]
    }

    #[test]
    fn a_line_is_read_with_its_opening_part_or_without_it() {
        let line = host();
        let shown = Ok("203.0.113.9:7710, ends 9f3a".to_owned());
        assert_eq!(read(&line), shown);
        assert_eq!(read(rest(&line).unwrap()), shown);
        assert_eq!(*whole(rest(&line).unwrap()), line);
        assert_eq!(read(&format!("  {line}\n")), shown);
    }

    #[test]
    fn a_line_of_another_kind_and_a_damaged_one_are_refused() {
        for other in others() {
            assert_eq!(read(&other), Err(LineRefusal::AnotherKind));
        }
        let line = host();
        for damaged in [
            &line[1..],
            &line[..line.len() - 1],
            &line.replace("9f3a@", "9f3@"),
            &line.replace("kotton-instance", "Kotton-instance"),
            &format!("{line}{line}"),
            "",
        ] {
            assert_eq!(read(damaged), Err(LineRefusal::NotWhole), "{damaged}");
        }
        let nowhere = format!("{}@", line.split('@').next().unwrap());
        assert_eq!(read(&nowhere), Err(LineRefusal::NoAddress));
    }

    /// **No line begins with another whole line**, so one that is typed is whole at its last
    /// key and not before: its addresses say how many they are and how long each is, and nothing is after.
    #[test]
    fn no_part_of_a_line_from_its_start_is_whole() {
        let addresses = [
            "203.0.113.9:7710",
            "198.51.100.7:7710",
            "[2001:db8::7]:7710",
        ];
        let addresses = addresses.map(|at| Address::vault_from_text(at).unwrap());
        let line = InstanceLine {
            kind: OperatedService::Vault,
            addresses: Some(AddressList::write(&addresses).unwrap()),
            key: [0xc4; 32],
            relay: Some((
                [7; 32],
                AddressList::of_relay_url("https://relay.example").unwrap(),
            )),
        };
        for line in [line.to_text(), host()] {
            assert!(read(&line).is_ok());
            for end in 0..line.len() {
                assert!(read(&line[..end]).is_err(), "{}", &line[..end]);
            }
        }
    }

    /// The opening part goes with the letter that says its kind, and is kept nowhere.
    #[test]
    fn nothing_that_is_kept_says_the_kind() {
        assert_eq!(rest("kotton-instance:vaul"), Some("kotton-instance:vaul"));
        assert_eq!(rest("kotton-instance:vault"), Some(""));
        assert_eq!(rest("kotton-instance:vault:c4"), Some("c4"));
        for none in [
            "vault",
            "kotton-invite:vault",
            "c4Vault",
            "kotton-instance:vaultc4",
            "Kotton-instance:VAULT:c4",
        ] {
            assert_eq!(rest(none), None, "{none}");
        }
    }
}
