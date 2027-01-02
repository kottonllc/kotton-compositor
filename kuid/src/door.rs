// SPDX-License-Identifier: AGPL-3.0-or-later
//! **The front door**: what a person meets in Kotton's window before their desk. The cards about a
//! host on this computer and about giving a drive another host, which come over it, are drawn here
//! too.
//!
//! The daemon asks one question at a time, and this is what each one is here: the fields it
//! has, the answer it takes, and the card it is drawn on. The dim behind it, the keys and the
//! presses are the prompt layer's, as for any prompt (`main.rs`).
//!
//! A person answers one with its buttons, and Escape does nothing at the front door, but go back from
//! the two that ask where a host is and which it is. It takes down a card about a host on this
//! computer, and on one about another host it is the button that changes nothing.

use std::borrow::Cow;

use kotton_wire::{
    Doing, DriveHolds, EarlierWords, FoundHost, HostChangeStop, HostStop, Looked,
    PassphraseRefusal, PlatformPrompt, PromptAnswer, RecoverStop, UnlockRefusal, WelcomeRefusal,
    WhyPassphrase, WordsRefusal,
};

use crate::field::{
    Field, Focus, Form, Said, Wrong, FIELD_MAX, FIELD_STYLE, PROMPT_ACT_ID, PROMPT_CHOICE_ID,
    PROMPT_DECLINE_ID, PROMPT_WAY_ID, WORDS,
};
use crate::host_line::{rest, Refused};
use crate::pick::drawn_name;
use crate::{escaped, Contrast, Motion, Theme, TOKENS_CSS};

/// The fields of [`PlatformPrompt::Welcome`], in the order they are drawn.
const NAME: usize = 0;
const PASSPHRASE: usize = 1;
const AGAIN: usize = 2;

/// The fields of [`PlatformPrompt::NewPassphrase`], in the order they are drawn.
const NEW: usize = 0;
const NEW_AGAIN: usize = 1;

/// What a host's line is labelled, where it is asked for and where it is shown.
const HOST_ADDRESS: &str = "Your host\u{2019}s address";

/// What is said of the host that has more of the person's log than every other that was found.
const LATEST: &str = "Has your latest changes";

/// The most hosts whose rows are as high as a button. More are in lower ones, so that as many as the
/// daemon finds are inside the smallest window.
const ROOMY: usize = 8;

/// What is said on Windows while a host is set up, since Windows may ask whether it may be reached.
const FIREWALL: &str = if cfg!(windows) {
    "If Windows asks about Kotton Host, choose Allow."
} else {
    ""
};

/// Whether `prompt` is drawn on a card of these.
pub(crate) fn asks(prompt: &PlatformPrompt) -> bool {
    match prompt {
        PlatformPrompt::Welcome { .. }
        | PlatformPrompt::Unlock { .. }
        | PlatformPrompt::RecoveryOffer
        | PlatformPrompt::RecoveryWords { .. }
        | PlatformPrompt::NoDesk
        | PlatformPrompt::RecoverWords { .. }
        | PlatformPrompt::HostWhere
        | PlatformPrompt::HostLine { .. }
        | PlatformPrompt::WhichHost { .. }
        | PlatformPrompt::NewPassphrase { .. }
        | PlatformPrompt::Working { .. }
        | PlatformPrompt::RecoverStopped { .. }
        | PlatformPrompt::Recovered { .. }
        | PlatformPrompt::HomeNetwork
        | PlatformPrompt::HostReady { .. }
        | PlatformPrompt::HostStopped { .. }
        | PlatformPrompt::ChangeHost { .. }
        | PlatformPrompt::HostAt { .. }
        | PlatformPrompt::HostDigits { .. }
        | PlatformPrompt::HostGone { .. }
        | PlatformPrompt::HostChanged { .. }
        | PlatformPrompt::HostChangeStopped { .. } => true,
        PlatformPrompt::DropTenant { .. } | PlatformPrompt::RemoveOperator { .. } => false,
    }
}

/// Whether Escape takes `prompt` down with no answer. One that has nothing but news is answered as
/// its button answers it ([`answer`]).
pub(crate) fn is_declined(prompt: &PlatformPrompt) -> bool {
    matches!(prompt, PlatformPrompt::HomeNetwork)
}

/// The line of the host file that `prompt`'s button beside the one that acts saves. Saving is the
/// window's own ([`crate::host_file_save`]): the daemon is told nothing, and the card stays up.
pub(crate) fn saves(prompt: &PlatformPrompt) -> Option<&str> {
    match prompt {
        PlatformPrompt::HostChanged { line, .. } => line.as_deref(),
        _ => None,
    }
}

/// Whether `prompt` asks for a yes or a no that is not to look like either is the one to press: its
/// two buttons are drawn alike.
fn is_even(prompt: &PlatformPrompt) -> bool {
    matches!(
        prompt,
        PlatformPrompt::HostAt { .. }
            | PlatformPrompt::HostDigits { .. }
            | PlatformPrompt::HostGone { .. }
    )
}

/// The hosts in the order their rows are drawn: the newest, then the others as they were given.
fn newest_first(hosts: &[FoundHost]) -> Vec<&FoundHost> {
    let mut rows: Vec<_> = hosts.iter().collect();
    rows.sort_by_key(|host| !host.newest);
    rows
}

/// What `prompt` lists, each of which answers it by itself: what it is, and what more is said of it.
/// `None` where it has a button that acts instead.
fn choices(prompt: &PlatformPrompt) -> Option<Vec<(&str, &'static str)>> {
    match prompt {
        PlatformPrompt::HostWhere => Some(vec![
            ("I\u{2019}m at home", ""),
            ("I\u{2019}m somewhere else", ""),
        ]),
        PlatformPrompt::WhichHost { hosts } => Some(
            newest_first(hosts)
                .into_iter()
                .map(|host| (host.address.as_str(), if host.newest { LATEST } else { "" }))
                .collect(),
        ),
        _ => None,
    }
}

/// The fields and the buttons `prompt` has.
pub(crate) fn form(prompt: &PlatformPrompt) -> Form {
    if let Some(choices) = choices(prompt) {
        return Form::of_choices(choices.len());
    }
    match prompt {
        PlatformPrompt::Welcome { .. } => Form::new(vec![
            Field::plain("Your name", "", FIELD_MAX),
            Field::masked("Passphrase", FIELD_MAX),
            Field::masked("Passphrase again", FIELD_MAX),
        ])
        .only_acts()
        .with_a_way(),
        PlatformPrompt::Unlock { .. } => Form::new(vec![Field::masked("Passphrase", FIELD_MAX)])
            .only_acts()
            .with_a_way(),
        PlatformPrompt::RecoverWords { words, refused } => Form::words(words, *refused),
        PlatformPrompt::HostLine { refused, .. } => Form::new(vec![Field::host_line(
            HOST_ADDRESS,
            refused.map(Refused::Line),
        )]),
        PlatformPrompt::NewPassphrase { .. } => Form::new(vec![
            Field::masked("Passphrase", FIELD_MAX),
            Field::masked("Passphrase again", FIELD_MAX),
        ]),
        PlatformPrompt::ChangeHost { refused, .. } => Form::new(vec![Field::given(
            "Paste what your new host gave you",
            refused.map(Refused::Given),
        )]),
        PlatformPrompt::HostChangeStopped { why, .. } if why.gone() => {
            Form::new(Vec::new()).with_a_way()
        }
        _ if beside(prompt).is_some() => Form::new(Vec::new()),
        _ => Form::new(Vec::new()).only_acts(),
    }
}

fn typed(form: &Form, field: usize) -> &str {
    form.field(field).map_or("", |f| f.value().as_str())
}

/// Whether the form holds an answer, which is when its button acts.
fn ready(prompt: &PlatformPrompt, form: &Form) -> bool {
    match prompt {
        PlatformPrompt::Welcome { .. } => {
            !typed(form, NAME).trim().is_empty()
                && !typed(form, PASSPHRASE).is_empty()
                && typed(form, PASSPHRASE) == typed(form, AGAIN)
        }
        PlatformPrompt::Unlock { .. } => !typed(form, 0).is_empty(),
        PlatformPrompt::RecoverWords { .. } => form.words_ready(),
        PlatformPrompt::HostLine { .. } => form.field(0).is_some_and(|f| f.whole_line().is_some()),
        PlatformPrompt::ChangeHost { .. } => !typed(form, 0).trim().is_empty(),
        PlatformPrompt::NewPassphrase { .. } => {
            !typed(form, NEW).is_empty() && typed(form, NEW) == typed(form, NEW_AGAIN)
        }
        PlatformPrompt::Working { .. }
        | PlatformPrompt::HostWhere
        | PlatformPrompt::WhichHost { .. } => false,
        _ => true,
    }
}

/// What the button beside the one that acts says, on a card that has one.
fn beside(prompt: &PlatformPrompt) -> Option<&'static str> {
    Some(match prompt {
        PlatformPrompt::RecoveryOffer => "Later",
        PlatformPrompt::RecoverWords { .. }
        | PlatformPrompt::HostWhere
        | PlatformPrompt::HostLine { .. }
        | PlatformPrompt::WhichHost { .. }
        | PlatformPrompt::NewPassphrase { .. } => "Back",
        PlatformPrompt::RecoverStopped {
            why: RecoverStop::NothingForTheseWords,
        } => "Try another host",
        PlatformPrompt::HomeNetwork | PlatformPrompt::HostDigits { .. } => "No",
        PlatformPrompt::HostStopped { why } if why.again() => "Close",
        PlatformPrompt::ChangeHost { .. } | PlatformPrompt::HostGone { .. } => "Cancel",
        PlatformPrompt::HostAt { .. } => "Back",
        PlatformPrompt::HostChanged { line: Some(_), .. } => "Save host file",
        PlatformPrompt::HostChangeStopped { why, .. } if why.again() => "Close",
        PlatformPrompt::RecoverStopped { .. } => "Check the line",
        _ => return None,
    })
}

/// What the text button under the others says: the way in for somebody whom the card's own question
/// does not let in, or that the host that did not answer is gone.
fn way(prompt: &PlatformPrompt) -> Option<&'static str> {
    match prompt {
        PlatformPrompt::Welcome { .. } => Some("I already have an identity"),
        PlatformPrompt::Unlock { .. } => Some("Forgot your passphrase?"),
        PlatformPrompt::HostChangeStopped { why, .. } if why.gone() => Some("It\u{2019}s gone"),
        _ => None,
    }
}

/// What a key or a press answers `prompt` with, if it answers it.
pub(crate) fn answer(prompt: &PlatformPrompt, form: &Form, said: Said) -> Option<PromptAnswer> {
    let secret = |n: usize| form.field(n).map(|f| f.value().secret());
    match (prompt, said) {
        (PlatformPrompt::RecoveryOffer, Said::Decline) => Some(PromptAnswer::Later),
        (PlatformPrompt::HomeNetwork, Said::Decline) => Some(PromptAnswer::No),
        (PlatformPrompt::HostStopped { .. }, Said::Decline | Said::Escape)
        | (PlatformPrompt::HostChangeStopped { .. }, Said::Decline | Said::Escape)
        | (PlatformPrompt::HostReady { .. } | PlatformPrompt::HostChanged { .. }, Said::Escape) => {
            Some(PromptAnswer::Seen)
        }
        (PlatformPrompt::ChangeHost { .. }, Said::Escape) => Some(PromptAnswer::Back),
        (
            PlatformPrompt::HostAt { .. }
            | PlatformPrompt::HostDigits { .. }
            | PlatformPrompt::HostGone { .. },
            Said::Decline | Said::Escape,
        ) => Some(PromptAnswer::No),
        // It saves, which answers nothing.
        (PlatformPrompt::HostChanged { .. }, Said::Decline) => None,
        (PlatformPrompt::HostChangeStopped { .. }, Said::Way) if way(prompt).is_some() => {
            Some(PromptAnswer::Gone)
        }
        (PlatformPrompt::HostWhere, Said::Choice(0)) => Some(PromptAnswer::AtHome),
        (PlatformPrompt::HostWhere, Said::Choice(1)) => Some(PromptAnswer::Elsewhere),
        (PlatformPrompt::WhichHost { hosts }, Said::Choice(n)) => newest_first(hosts)
            .get(n)
            .map(|host| PromptAnswer::Host(host.number)),
        (PlatformPrompt::HostWhere | PlatformPrompt::WhichHost { .. }, Said::Escape) => {
            Some(PromptAnswer::Back)
        }
        (_, Said::Decline) if beside(prompt).is_some() => Some(PromptAnswer::Back),
        (_, Said::Way) if way(prompt).is_some() => Some(PromptAnswer::AnotherWay),
        (_, Said::Act) if ready(prompt, form) => match prompt {
            PlatformPrompt::Welcome { .. } => Some(PromptAnswer::NewIdentity {
                name: typed(form, NAME).trim().to_owned(),
                passphrase: secret(PASSPHRASE)?,
            }),
            PlatformPrompt::Unlock { .. } => secret(0).map(PromptAnswer::Typed),
            PlatformPrompt::NewPassphrase { .. } => secret(NEW).map(PromptAnswer::Typed),
            PlatformPrompt::RecoverWords { .. } => form.whole_words().map(PromptAnswer::Words),
            PlatformPrompt::HostLine { .. } => {
                let line = form.field(0)?.whole_line()?;
                Some(PromptAnswer::Line(line.to_string()))
            }
            PlatformPrompt::RecoverStopped { .. } => Some(PromptAnswer::Again),
            PlatformPrompt::RecoveryOffer => Some(PromptAnswer::Now),
            PlatformPrompt::HomeNetwork
            | PlatformPrompt::HostAt { .. }
            | PlatformPrompt::HostDigits { .. }
            | PlatformPrompt::HostGone { .. } => Some(PromptAnswer::Yes),
            // As it was given: what reads it is the daemon.
            PlatformPrompt::ChangeHost { .. } => secret(0).map(PromptAnswer::HostGiven),
            PlatformPrompt::HostStopped { why } if why.again() => Some(PromptAnswer::Again),
            PlatformPrompt::HostChangeStopped { why, .. } if why.again() => {
                Some(PromptAnswer::Again)
            }
            _ => Some(PromptAnswer::Seen),
        },
        _ => None,
    }
}

/// `n` of something, in words: "1 minute", "5 minutes".
fn count(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// A wait, in seconds under a minute and in minutes from there, rounded up so that it is over
/// when it says it is.
fn wait(seconds: u64) -> String {
    match seconds {
        0..=59 => count(seconds.max(1), "second", "seconds"),
        _ => count(seconds.div_ceil(60), "minute", "minutes"),
    }
}

/// Said of a passphrase, for whichever card asked for it.
const WEAK: &str = "That passphrase is too easy to guess. Choose a longer one.";

/// Why the last answer was not taken.
fn refusal(prompt: &PlatformPrompt, form: &Form) -> Option<String> {
    match prompt {
        PlatformPrompt::Welcome { refused } => refused.map(|why| {
            match why {
                WelcomeRefusal::WeakPassphrase => WEAK,
                WelcomeRefusal::NameNotUsable => "That name cannot be used. Choose another.",
                WelcomeRefusal::Failed => {
                    "Your identity could not be made, and nothing was kept. Try again."
                }
            }
            .to_owned()
        }),
        PlatformPrompt::Unlock { refused, .. } => refused.map(|why| match why {
            UnlockRefusal::Wrong {
                attempts_remaining: Some(n @ 1..),
            } => format!(
                "That is not your passphrase. You have {} left before a short wait. Nothing is \
                 lost.",
                count(n.into(), "try", "tries")
            ),
            UnlockRefusal::Wrong { .. } => "That is not your passphrase.".to_owned(),
            UnlockRefusal::Wait { seconds } => {
                format!(
                    "Too many tries. You can try again in {}. Your things are safe.",
                    wait(seconds)
                )
            }
            UnlockRefusal::Failed => "Kotton could not open your identity. Try again.".to_owned(),
        }),
        PlatformPrompt::NewPassphrase { refused, .. } => refused.map(|why| match why {
            PassphraseRefusal::Weak => WEAK.to_owned(),
        }),
        PlatformPrompt::RecoverWords { .. } => form.words_wrong().map(|why| match why {
            Wrong::Refused(WordsRefusal::NotAWord { number }) => {
                format!("Word {number} is not one of the words. Check it against your paper.")
            }
            Wrong::Refused(WordsRefusal::DoNotFit) => {
                "These words do not go together. Check them, and their order, against your paper."
                    .to_owned()
            }
            Wrong::TooMany { pasted, room } => {
                format!("You pasted {pasted} words, and there is room for {room}.")
            }
            Wrong::NotWords => "What you pasted is not a set of recovery words.".to_owned(),
        }),
        PlatformPrompt::HostChanged { .. } => {
            let saved = form.saved()?.as_ref();
            saved.err().map(|why| why.words().to_owned())
        }
        PlatformPrompt::HostLine { .. } | PlatformPrompt::ChangeHost { .. } => {
            let refused = form.field(0).and_then(Field::refused);
            refused.map(|why| why.words().to_owned())
        }
        _ => None,
    }
}

/// What a card says, as markup.
struct Card {
    title: String,
    /// A paragraph each.
    lede: Vec<String>,
    /// Six digits to compare, drawn large between the title and the note.
    digits: String,
    /// Drawn under the fields.
    note: Cow<'static, str>,
    /// Drawn between the text and the buttons. What is zeroed of it is said where it is built.
    words: String,
    /// Empty where no button acts.
    act: &'static str,
}

/// `note`, or that the passphrase in `again` is not the one in `first`. It is not said while the
/// second is still being typed toward the first.
fn unless_they_differ(
    form: &Form,
    (first, again): (usize, usize),
    note: &'static str,
) -> Cow<'static, str> {
    let chars = |n| typed(form, n).chars().count();
    let differ = typed(form, again) != typed(form, first);
    if differ && chars(again) > 0 && chars(again) >= chars(first) {
        "The two passphrases are not the same.".into()
    } else {
        note.into()
    }
}

/// The greeting of somebody whose identity is here.
fn welcome_back(name: &str) -> String {
    match escaped(name.trim()) {
        name if name.is_empty() => "Welcome back".to_owned(),
        name => format!("Welcome back, {name}"),
    }
}

/// The most characters drawn of a host's name, or of a folder's: a card does not scroll.
const CALLED_CHARS: usize = 64;

/// What this computer calls a host, escaped, or `unnamed` where it has no name for it.
fn called(host: &Option<String>, unnamed: &str) -> String {
    match host {
        Some(host) => escaped(&drawn_name(host, CALLED_CHARS)),
        None => unnamed.to_owned(),
    }
}

/// What is said where a host was not changed, or not wholly: the title and a line. `host` is the one
/// that `why` is about.
fn not_changed(why: HostChangeStop, host: &Option<String>) -> (&'static str, String) {
    let title = match why {
        HostChangeStop::BothHold => "Almost done",
        HostChangeStop::NotThereYet => "Not finished",
        _ => "Not changed",
    };
    let old = called(host, "Your old host");
    let new = called(host, "Your new host");
    let says = match why {
        HostChangeStop::RunItElsewhere => {
            "Change host from the computer where you made your identity, or last used your recovery \
             words."
        }
        HostChangeStop::NotHeld => {
            "This computer doesn\u{2019}t have that host. Add this computer again from one that uses \
             it."
        }
        HostChangeStop::NotThatHost => "What answered there is not that host. Nothing was changed.",
        // It may be another of their hosts than the new one.
        HostChangeStop::NoAnswer => match host {
            Some(_) => return (title, format!("{new} did not answer. Nothing was changed.")),
            None => "Nothing answered there. Nothing was changed.",
        },
        HostChangeStop::NotAdmitted => {
            "That host doesn\u{2019}t know this computer yet. Add this computer again from one that \
             uses it."
        }
        HostChangeStop::DigitsDiffer => {
            "The digits did not match. Nothing was given to that host."
        }
        HostChangeStop::NotTaken => "That host could not be added. Nothing was changed.",
        // The change may have been made before, all but the copy this host still holds.
        HostChangeStop::OldHostSilent => {
            return (title, format!("{old} did not answer."))
        }
        HostChangeStop::CopyNotKept => {
            let says = format!("{new} could not keep what gets you back in. Nothing was changed.");
            return (title, says);
        }
        // With no name for a host, it may be that none is known here to keep the drive.
        HostChangeStop::NotChanged => match host {
            Some(_) => return (title, format!("This drive is still kept by {old}.")),
            None => "This drive is where it was.",
        },
        HostChangeStop::BothHold => {
            let says = format!("Your new host keeps this drive now. {old} still holds its copy.");
            return (title, says);
        }
        HostChangeStop::NotThereYet => {
            return (title, format!("{new} doesn\u{2019}t have all of this drive yet."))
        }
        HostChangeStop::Failed => "Kotton could not finish. What this computer has is still here.",
    };
    (title, says.to_owned())
}

fn card(prompt: &PlatformPrompt, form: &Form) -> Card {
    let plain = |title: &str, lede: &[&str], act| Card {
        title: title.to_owned(),
        lede: lede.iter().map(|p| (*p).to_owned()).collect(),
        digits: String::new(),
        note: "".into(),
        words: String::new(),
        act,
    };
    match prompt {
        PlatformPrompt::Welcome { .. } => Card {
            note: unless_they_differ(
                form,
                (PASSPHRASE, AGAIN),
                "Only you can open this. If you forget it, your recovery words are the way back.",
            ),
            ..plain(
                "Welcome to Kotton",
                &["Make your identity. It lives on this computer and belongs to you."],
                "Continue",
            )
        },
        PlatformPrompt::Unlock { name, .. } => plain(&welcome_back(name), &[], "Unlock"),
        PlatformPrompt::RecoverWords { .. } => Card {
            note: match form.words_in() {
                _ if form.words_wrong().is_some() => "".into(),
                0 => "Type them in order, or paste all twenty-four.".into(),
                n => format!("{n} of {WORDS}").into(),
            },
            ..plain("Your recovery words", &[], "Continue")
        },
        PlatformPrompt::HostWhere => plain("Where are you?", &[], ""),
        PlatformPrompt::HostLine { looked, .. } => {
            let why = looked.map(|looked| match looked {
                Looked::NothingAnswered => "No host answered on this network.",
                Looked::CannotAsk => "This computer can\u{2019}t look on this network.",
            });
            plain("Your host", why.as_slice(), "Continue")
        }
        PlatformPrompt::WhichHost { .. } => plain("Which host", &[], ""),
        PlatformPrompt::NewPassphrase { why_asked, .. } => match why_asked {
            WhyPassphrase::GetItBack => Card {
                note: unless_they_differ(
                    form,
                    (NEW, NEW_AGAIN),
                    "It opens your identity on this computer.",
                ),
                ..plain("A new passphrase", &[], "Get it back")
            },
        },
        PlatformPrompt::Working { doing } => {
            let back = "Getting your identity back";
            let (title, note) = match doing {
                Doing::AskingYourHost => (back, "Asking your host"),
                Doing::LookingForYourHost => (back, "Looking for your host"),
                Doing::BringingThingsBack => (back, "Bringing your things back"),
                Doing::SettingUpYourHost => ("Setting up your host\u{2026}", FIREWALL),
                Doing::ReachingYourHost => ("Changing host\u{2026}", "Reaching your host"),
                Doing::MovingYourDrive => ("Changing host\u{2026}", "Moving your drive"),
            };
            Card {
                note: note.into(),
                ..plain(title, &[], "")
            }
        }
        PlatformPrompt::HomeNetwork => plain(
            "Is this your home network?",
            &["Your host runs only at home."],
            "Yes",
        ),
        // A host's line is drawn without its opening part, which says what kind it is: "Get it back"
        // reads it so. A line of another kind is drawn as it was given.
        PlatformPrompt::HostReady { line } => Card {
            note: format!(
                "<div class=\"label\">{HOST_ADDRESS}</div>{}",
                escaped(rest(line).unwrap_or(line))
            )
            .into(),
            ..plain(
                "Your host is ready",
                &["This computer keeps the drive."],
                "Done",
            )
        },
        PlatformPrompt::HostStopped { why } => plain(
            "No drive was made",
            &[match why {
                HostStop::NotStarted => "Your host did not start.",
                HostStop::NotHome => "Your host runs only on your home network.",
                HostStop::CannotTellNetwork => {
                    "Kotton can\u{2019}t tell which network this is, so your host is not running."
                }
                HostStop::NotYourHost => {
                    "What answered is not the host Kotton started. Nothing was given to it."
                }
                HostStop::DigitsDiffer => {
                    "Kotton and your host did not agree. Nothing was given to it."
                }
                HostStop::NotReached => "Your host did not answer.",
                HostStop::Failed => "Your host could not be set up.",
            }],
            if why.again() { "Try again" } else { "Close" },
        ),
        PlatformPrompt::RecoverStopped { why } => match why {
            RecoverStop::NotReached => plain(
                "Your host did not answer",
                &["Nothing was changed, and your words are still here."],
                "Try again",
            ),
            RecoverStop::NothingForTheseWords => plain(
                "No copy for these words",
                &["This host keeps no sealed copy that these words open. Nothing was changed."],
                "Check the words",
            ),
            RecoverStop::HostSaysNoName => plain(
                "Your host needs an update",
                &[
                    "Update Kotton on it, then try again. Nothing was changed, and your words are \
                   still here.",
                ],
                "Try again",
            ),
            RecoverStop::Failed => plain(
                "Kotton could not finish",
                &["Nothing was changed on your host, and your words are still here."],
                "Try again",
            ),
        },
        PlatformPrompt::Recovered {
            name,
            things,
            words_retired,
            still_coming,
            alone,
        } => {
            let more = match things {
                _ if *still_coming => " Your things are still coming.".to_owned(),
                0 => String::new(),
                n => format!(
                    " {} came back with it.",
                    count((*n).into(), "thing", "things")
                ),
            };
            let mut lede = vec![format!("Your identity is on this computer again.{more}")];
            if *alone {
                let host = "It came from this computer alone, and not from your host.";
                lede.push(host.to_owned());
            }
            if *words_retired > 0 {
                let only = "The words you used are now the only set that brings it back.";
                lede.push(only.to_owned());
            }
            Card {
                lede,
                ..plain(&welcome_back(name), &[], "Continue")
            }
        }
        PlatformPrompt::RecoveryOffer => plain(
            "Recovery words",
            &[
                "Twenty-four words that help bring your identity back if you lose this computer. \
                 They work with a host that keeps a sealed copy, which you can set up \
                 later.",
                "They are shown once, so have a pen and paper ready. If now is not a good time, \
                 choose Later. You can make them any time.",
            ],
            "Show them now",
        ),
        // The words are zeroed when dropped in the prompt that holds them and in the page made of
        // this card, which `PromptLayer::lay_out` keeps in a zeroing buffer. These are only
        // freed: the markup of each word and of all of them built here, the outgrown buffers the
        // page is formatted through, the document the page is parsed into, and the pixels and
        // glyphs drawn from it.
        PlatformPrompt::RecoveryWords { words } => Card {
            words: words
                .expose()
                .split_whitespace()
                .enumerate()
                .map(|(n, word)| {
                    format!(
                        "<div class=\"word\"><span class=\"number\">{}</span><span>{}</span></div>",
                        n + 1,
                        escaped(word)
                    )
                })
                .collect(),
            ..plain(
                "Write these down",
                &["Keep them somewhere safe, in this order. Kotton keeps no copy."],
                "I have written them down",
            )
        },
        PlatformPrompt::ChangeHost { kept_by, .. } => {
            let kept = kept_by
                .is_some()
                .then(|| format!("Kept by {}.", called(kept_by, "")));
            Card {
                lede: kept.into_iter().collect(),
                ..plain("Change host", &[], "Continue")
            }
        }
        // A yes moves the drive too, where that host does not keep it, and the card is not told which.
        PlatformPrompt::HostAt { host, address } => Card {
            lede: vec![format!(
                "This is the address you were given for {}. If this drive isn\u{2019}t there yet, it moves \
                 there.",
                called(host, "your host")
            )],
            ..plain(&format!("Connect to {}?", escaped(address)), &[], "Connect")
        },
        PlatformPrompt::HostDigits { digits } => Card {
            digits: escaped(&match digits.split_at_checked(3) {
                Some((a, b)) if digits.len() == 6 => format!("{a} {b}"),
                _ => digits.clone(),
            }),
            note: "Your new host shows six digits too. It will see your network address while \
                   Kotton is open."
                .into(),
            ..plain("Do these match?", &[], "Yes")
        },
        PlatformPrompt::HostGone { host, holds, words } => {
            let left = match holds {
                DriveHolds::All => {
                    "This computer has all of this drive and will put it on the new host.".to_owned()
                }
                DriveHolds::WhenNeeded => format!(
                    "This computer has only the files it opened. The rest was on {} and will be lost.",
                    called(host, "your old host")
                ),
            };
            let words = match words {
                EarlierWords::NoneMade => None,
                EarlierWords::StillWork => Some("Your recovery words will still work."),
                EarlierWords::SomeLost => {
                    Some("Some of your recovery words will stop working. Make new ones after.")
                }
                EarlierWords::AllLost => {
                    Some("Your recovery words will stop working. Make new ones after.")
                }
            };
            Card {
                lede: std::iter::once(left)
                    .chain(words.map(str::to_owned))
                    .collect(),
                ..plain(
                    &format!("Replace {}?", called(host, "your old host")),
                    &[],
                    "Replace",
                )
            }
        }
        PlatformPrompt::HostChanged {
            kept_by,
            line,
            moved,
        } => {
            let says = match form.saved() {
                Some(Ok(folder)) => Some(format!(
                    "Saved in {}. Keep it with your files, not with your words.",
                    called(&Some(folder.clone()), "")
                )),
                _ if *moved && line.is_some() => Some(format!(
                    "Your other computers need this file to find {}.",
                    called(kept_by, "your new host")
                )),
                _ => None,
            };
            let new = if *moved { "your new host" } else { "your host" };
            Card {
                lede: says.into_iter().collect(),
                ..plain(&format!("Kept by {}", called(kept_by, new)), &[], "Done")
            }
        }
        PlatformPrompt::HostChangeStopped { why, host } => {
            let (title, says) = not_changed(*why, host);
            Card {
                lede: vec![says],
                ..plain(title, &[], if why.again() { "Try again" } else { "Close" })
            }
        }
        // The last two are drawn by `prompt_html`.
        PlatformPrompt::NoDesk
        | PlatformPrompt::DropTenant { .. }
        | PlatformPrompt::RemoveOperator { .. } => plain(
            "Kotton could not open",
            &["Close it and start it again."],
            "Close",
        ),
    }
}

/// **`prompt`'s document**: one card, centred on a transparent ground the size of the layer.
///
/// Every colour, length and size of type is a token, the colours the `--door-` ones, but the card's width, which the consent
/// card states the same way. What came from the daemon is escaped where it lands.
pub(crate) fn html(
    prompt: &PlatformPrompt,
    form: &Form,
    theme: Theme,
    contrast: Contrast,
    motion: Motion,
) -> String {
    let Card {
        title,
        lede,
        digits,
        note,
        words,
        act,
    } = card(prompt, form);
    let part = |class: &str, text: &str| {
        if text.is_empty() {
            String::new()
        } else {
            format!("<div class=\"{class}\">{text}</div>")
        }
    };
    let ring = |button| {
        if form.focus() == button {
            " focused"
        } else {
            ""
        }
    };
    let shut = match prompt {
        // It says what is wrong with a line that is not whole.
        PlatformPrompt::HostLine { .. } => typed(form, 0).is_empty(),
        _ => !ready(prompt, form),
    };
    let choices = choices(prompt);
    let later = beside(prompt).map_or(String::new(), |says| {
        // Under choices it is not one of them.
        let class = if choices.is_some() {
            "way"
        } else {
            "act later"
        };
        format!(
            "<div class=\"{class}{}\" id=\"{PROMPT_DECLINE_ID}\" role=\"button\">{says}</div>",
            ring(Focus::Decline)
        )
    });
    // A card for something Kotton is doing has no button, and its track moves instead.
    let (track, acts) = if let Some(choices) = &choices {
        let class = match prompt {
            PlatformPrompt::WhichHost { hosts } if hosts.len() > ROOMY => " hosts low",
            PlatformPrompt::WhichHost { .. } => " hosts",
            _ => "",
        };
        let choices = choices.iter().enumerate().map(|(n, (says, more))| {
            format!(
                "<div class=\"act later{}\" id=\"{PROMPT_CHOICE_ID}{n}\" role=\"button\">{}{}</div>",
                ring(Focus::Choice(n)),
                escaped(says),
                part("more", more),
            )
        });
        let choices = choices.collect::<String>();
        let acts = format!("<div class=\"acts{class}\">{choices}</div>{later}");
        (String::new(), acts)
    } else if act.is_empty() {
        let still = if motion == Motion::Reduced {
            " still"
        } else {
            ""
        };
        let track = format!("<div class=\"track\"><div class=\"fill{still}\"></div></div>");
        (track, String::new())
    } else {
        let acts = format!(
            "<div class=\"acts\">{later}\
             <div class=\"act {go}{shut}{on_act}\" id=\"{PROMPT_ACT_ID}\" role=\"button\" \
             aria-disabled=\"{disabled}\">{act}</div></div>",
            go = if is_even(prompt) { "later" } else { "go" },
            shut = if shut { " shut" } else { "" },
            disabled = shut,
            on_act = ring(Focus::Act),
        );
        (String::new(), acts)
    };
    let way = way(prompt).map_or(String::new(), |says| {
        format!(
            "<div class=\"way{}\" id=\"{PROMPT_WAY_ID}\" role=\"button\">{says}</div>",
            ring(Focus::Way)
        )
    });
    let refused = part("refused", &refusal(prompt, form).unwrap_or_default());
    // The one field is the whole card, and what is wrong with it is said under it.
    let under = matches!(prompt, PlatformPrompt::ChangeHost { .. });
    format!(
        "<html data-theme=\"{theme}\" data-contrast=\"{contrast}\"><head><style>{TOKENS_CSS}\n\
         html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; background: transparent; }}\n\
         body {{ display: flex; align-items: center; justify-content: center;\n\
           font-family: var(--font-ui); }}\n\
         .card {{ width: 460px; max-width: 100%; box-sizing: border-box; padding: var(--space-8);\n\
           display: flex; flex-direction: column; gap: var(--space-5);\n\
           background: var(--door-card); border-radius: var(--dialog-radius);\n\
           border: var(--border-hairline) solid var(--door-edge);\n\
           box-shadow: var(--door-shadow); color: var(--door-text);\n\
           --color-text: var(--door-text); --color-text-secondary: var(--door-text-quiet);\n\
           --color-text-tertiary: var(--door-text-quiet); }}\n\
         .title {{ font-size: var(--text-title); font-weight: var(--weight-medium);\n\
           line-height: var(--leading-title); letter-spacing: var(--tracking-tight);\n\
           overflow-wrap: anywhere; }}\n\
         .lede {{ margin-top: var(--space-2); font-size: var(--text-callout);\n\
           line-height: var(--leading-callout); color: var(--color-text-secondary);\n\
           overflow-wrap: anywhere; }}\n\
         .digits {{ text-align: center; font-size: var(--text-display);\n\
           line-height: var(--leading-display); font-weight: var(--weight-medium);\n\
           letter-spacing: var(--tracking-wide); }}\n\
         .refused {{ font-size: var(--text-callout); line-height: var(--leading-callout);\n\
           color: var(--door-danger); }}\n\
         .note {{ font-size: var(--text-footnote); line-height: var(--leading-footnote);\n\
           color: var(--color-text-secondary); overflow-wrap: anywhere; }}\n\
         .label {{ margin: 0 0 var(--space-2); font-size: var(--text-footnote);\n\
           color: var(--color-text-secondary); }}\n\
         .well {{ display: flex; align-items: center; min-height: var(--space-10);\n\
           box-sizing: border-box; padding: var(--space-1) var(--space-3);\n\
           border: var(--border-hairline) solid var(--door-field-edge);\n\
           border-radius: var(--input-radius); background: var(--door-field);\n\
           font-size: var(--text-callout); }}\n\
         .on {{ border-color: var(--door-primary); }}\n\
         {FIELD_STYLE}\
         .words {{ display: grid; grid-template-columns: 1fr 1fr 1fr; gap: var(--space-2); }}\n\
         .word {{ display: flex; min-width: 0; gap: var(--space-2); padding: var(--space-2);\n\
           border-radius: var(--radius-sm); background: var(--door-tile);\n\
           font-size: var(--text-callout); }}\n\
         .word .line {{ overflow: hidden; white-space: pre; }}\n\
         .at {{ background: var(--door-field);\n\
           box-shadow: 0 0 0 var(--border-hairline) var(--door-primary); }}\n\
         .bad {{ background: var(--door-field); color: var(--door-danger);\n\
           box-shadow: 0 0 0 var(--border-hairline) var(--door-danger); }}\n\
         .number {{ width: var(--space-5); text-align: right; color: var(--door-text-quiet); }}\n\
         .acts {{ display: flex; gap: var(--space-3); }}\n\
         .act {{ flex: 1; display: flex; align-items: center; justify-content: center;\n\
           min-height: var(--space-10); border-radius: var(--btn-radius);\n\
           font-size: var(--text-callout); font-weight: var(--weight-medium); }}\n\
         .go {{ background: var(--door-primary); color: var(--door-primary-text); }}\n\
         .later {{ background: var(--door-quiet); color: var(--door-quiet-text); }}\n\
         .hosts {{ flex-direction: column; gap: var(--space-2); }}\n\
         .hosts .act {{ flex: none; justify-content: space-between; gap: var(--space-3);\n\
           padding: 0 var(--space-3); }}\n\
         .low {{ gap: var(--space-1); }}\n\
         .low .act {{ min-height: var(--space-6); }}\n\
         .more {{ font-size: var(--text-footnote); font-weight: var(--weight-regular); }}\n\
         .shut {{ background: var(--door-shut); color: var(--door-shut-text); }}\n\
         .way {{ align-self: center; margin-top: calc(-1 * var(--space-1));\n\
           padding: var(--space-1) var(--space-2); border-radius: var(--radius-sm);\n\
           font-size: var(--text-callout); font-weight: var(--weight-medium);\n\
           color: var(--door-primary); }}\n\
         .focused {{ box-shadow: var(--door-focus); }}\n\
         .show.focused {{ border-radius: var(--radius-sm); }}\n\
         .track {{ height: var(--space-1); border-radius: var(--radius-full);\n\
           background: var(--door-quiet); overflow: hidden; }}\n\
         .fill {{ width: 38%; height: 100%; border-radius: var(--radius-full);\n\
           background: var(--door-primary); animation: along 1.6s linear infinite; }}\n\
         .still {{ margin-left: 22%; animation: none; }}\n\
         @keyframes along {{ from {{ margin-left: -38%; }} to {{ margin-left: 100%; }} }}\n\
         </style></head><body>\n\
         <div class=\"card\" role=\"dialog\" aria-label=\"{title}\">\
         <div><div class=\"title\" role=\"heading\">{title}</div>{lede}</div>\
         {refused}{fields}{under}{track}{digits}{note}{words}{acts}{way}</div>\n\
         </body></html>",
        theme = theme.attr(),
        contrast = contrast.attr(),
        lede = lede.iter().map(|p| part("lede", p)).collect::<String>(),
        refused = if under { "" } else { &refused },
        under = if under { &refused } else { "" },
        digits = part("digits", &digits),
        fields = form.html(),
        note = part("note", &note),
        words = part("words", &words),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::PromptKey;
    use crate::host_file_save::NotSaved;
    use crate::host_line::tests::{host, others};
    use crate::{ime_requests, PromptIme, PromptLayer};
    use kotton_wire::ipc::SecretText;
    use kotton_wire::{GivenRefusal, LineRefusal};

    /// Made up, and no identity's.
    const WORDS: &str = "amber basket candle dolphin ember forest garden harbor island jacket \
                         kettle ladder marble needle orange pencil quiver ribbon saddle timber \
                         umbrella velvet window yellow";

    const SIZE: (u32, u32) = (crate::OWN_WINDOW.0, crate::OWN_WINDOW.1);

    fn unlock(name: &str) -> PlatformPrompt {
        PlatformPrompt::Unlock {
            name: name.into(),
            refused: None,
        }
    }

    fn words(words: &str) -> PlatformPrompt {
        PlatformPrompt::RecoveryWords {
            words: SecretText::new(words),
        }
    }

    fn recover(words: &str, refused: Option<WordsRefusal>) -> PlatformPrompt {
        PlatformPrompt::RecoverWords {
            words: SecretText::new(words),
            refused,
        }
    }

    const NOT_A_WORD: Option<WordsRefusal> = Some(WordsRefusal::NotAWord { number: 8 });

    const WELCOME: PlatformPrompt = PlatformPrompt::Welcome { refused: None };

    const HOST: PlatformPrompt = PlatformPrompt::HostLine {
        refused: None,
        looked: None,
    };
    const NEW_ONE: PlatformPrompt = PlatformPrompt::NewPassphrase {
        why_asked: WhyPassphrase::GetItBack,
        refused: None,
    };
    const STOPS: [RecoverStop; 4] = [
        RecoverStop::NotReached,
        RecoverStop::NothingForTheseWords,
        RecoverStop::HostSaysNoName,
        RecoverStop::Failed,
    ];

    /// Each reason, its line, and whether a second try is offered.
    const HOST_STOPS: [(HostStop, &str, bool); 7] = [
        (HostStop::NotStarted, "Your host did not start.", true),
        (
            HostStop::NotHome,
            "Your host runs only on your home network.",
            false,
        ),
        (
            HostStop::CannotTellNetwork,
            "Kotton can\u{2019}t tell which network this is, so your host is not running.",
            true,
        ),
        (
            HostStop::NotYourHost,
            "What answered is not the host Kotton started. Nothing was given to it.",
            false,
        ),
        (
            HostStop::DigitsDiffer,
            "Kotton and your host did not agree. Nothing was given to it.",
            true,
        ),
        (HostStop::NotReached, "Your host did not answer.", true),
        (HostStop::Failed, "Your host could not be set up.", true),
    ];

    fn working(doing: Doing) -> PlatformPrompt {
        PlatformPrompt::Working { doing }
    }

    fn recovered(things: u32, words_retired: u32, still_coming: bool) -> PlatformPrompt {
        PlatformPrompt::Recovered {
            name: "Ana".into(),
            things,
            words_retired,
            still_coming,
            alone: false,
        }
    }

    fn study() -> Option<String> {
        Some("Study".into())
    }

    fn change(kept_by: Option<String>, refused: Option<GivenRefusal>) -> PlatformPrompt {
        PlatformPrompt::ChangeHost { kept_by, refused }
    }

    fn host_at(host: Option<String>) -> PlatformPrompt {
        PlatformPrompt::HostAt {
            host,
            address: "203.0.113.9:7710".into(),
        }
    }

    fn digits() -> PlatformPrompt {
        PlatformPrompt::HostDigits {
            digits: "798095".into(),
        }
    }

    fn gone(host: Option<String>, holds: DriveHolds, words: EarlierWords) -> PlatformPrompt {
        PlatformPrompt::HostGone { host, holds, words }
    }

    fn changed(kept_by: Option<String>, line: Option<String>, moved: bool) -> PlatformPrompt {
        PlatformPrompt::HostChanged {
            kept_by,
            line,
            moved,
        }
    }

    fn stopped(why: HostChangeStop, host: Option<String>) -> PlatformPrompt {
        PlatformPrompt::HostChangeStopped { why, host }
    }

    const EARLIER: [EarlierWords; 4] = [
        EarlierWords::NoneMade,
        EarlierWords::StillWork,
        EarlierWords::SomeLost,
        EarlierWords::AllLost,
    ];

    /// Each reason a host was not changed: the title, and the line where the host it is about has a
    /// name and where it has none.
    const CHANGE_STOPS: [(HostChangeStop, &str, &str, &str); 13] = [
        (
            HostChangeStop::RunItElsewhere,
            "Not changed",
            "Change host from the computer where you made your identity, or last used your recovery words.",
            "Change host from the computer where you made your identity, or last used your recovery words.",
        ),
        (
            HostChangeStop::NotHeld,
            "Not changed",
            "This computer doesn\u{2019}t have that host. Add this computer again from one that uses it.",
            "This computer doesn\u{2019}t have that host. Add this computer again from one that uses it.",
        ),
        (
            HostChangeStop::NotThatHost,
            "Not changed",
            "What answered there is not that host. Nothing was changed.",
            "What answered there is not that host. Nothing was changed.",
        ),
        (
            HostChangeStop::NoAnswer,
            "Not changed",
            "Study did not answer. Nothing was changed.",
            "Nothing answered there. Nothing was changed.",
        ),
        (
            HostChangeStop::NotAdmitted,
            "Not changed",
            "That host doesn\u{2019}t know this computer yet. Add this computer again from one that uses it.",
            "That host doesn\u{2019}t know this computer yet. Add this computer again from one that uses it.",
        ),
        (
            HostChangeStop::DigitsDiffer,
            "Not changed",
            "The digits did not match. Nothing was given to that host.",
            "The digits did not match. Nothing was given to that host.",
        ),
        (
            HostChangeStop::NotTaken,
            "Not changed",
            "That host could not be added. Nothing was changed.",
            "That host could not be added. Nothing was changed.",
        ),
        (
            HostChangeStop::OldHostSilent,
            "Not changed",
            "Study did not answer.",
            "Your old host did not answer.",
        ),
        (
            HostChangeStop::CopyNotKept,
            "Not changed",
            "Study could not keep what gets you back in. Nothing was changed.",
            "Your new host could not keep what gets you back in. Nothing was changed.",
        ),
        (
            HostChangeStop::NotChanged,
            "Not changed",
            "This drive is still kept by Study.",
            "This drive is where it was.",
        ),
        (
            HostChangeStop::BothHold,
            "Almost done",
            "Your new host keeps this drive now. Study still holds its copy.",
            "Your new host keeps this drive now. Your old host still holds its copy.",
        ),
        (
            HostChangeStop::NotThereYet,
            "Not finished",
            "Study doesn\u{2019}t have all of this drive yet.",
            "Your new host doesn\u{2019}t have all of this drive yet.",
        ),
        (
            HostChangeStop::Failed,
            "Not changed",
            "Kotton could not finish. What this computer has is still here.",
            "Kotton could not finish. What this computer has is still here.",
        ),
    ];

    /// Every card about giving a drive another host, with a name for each host and with none.
    fn changes() -> Vec<PlatformPrompt> {
        let mut all = vec![
            working(Doing::ReachingYourHost),
            working(Doing::MovingYourDrive),
            digits(),
        ];
        for host in [study(), None] {
            let refusals = [GivenRefusal::NotRead, GivenRefusal::OnlySaysWhere];
            for refused in [None].into_iter().chain(refusals.map(Some)) {
                all.push(change(host.clone(), refused));
            }
            all.push(host_at(host.clone()));
            for holds in [DriveHolds::All, DriveHolds::WhenNeeded] {
                all.extend(EARLIER.map(|words| gone(host.clone(), holds, words)));
            }
            for line in [Some(self::host()), None] {
                all.extend([true, false].map(|moved| changed(host.clone(), line.clone(), moved)));
            }
            all.extend(CHANGE_STOPS.map(|(why, ..)| stopped(why, host.clone())));
        }
        all
    }

    fn looked(looked: Looked) -> PlatformPrompt {
        PlatformPrompt::HostLine {
            refused: None,
            looked: Some(looked),
        }
    }

    /// As many hosts as `many`, numbered from 3 so that a number is not its row's place. The second
    /// is the newest.
    fn which(many: u32) -> PlatformPrompt {
        let hosts = (0..many).map(|n| FoundHost {
            number: n + 3,
            address: format!("192.168.100.{}:57710", n + 231),
            newest: n == 1,
        });
        PlatformPrompt::WhichHost {
            hosts: hosts.collect(),
        }
    }

    fn all() -> Vec<PlatformPrompt> {
        let mut all = vec![
            WELCOME,
            unlock("Ana"),
            PlatformPrompt::RecoveryOffer,
            words(WORDS),
            PlatformPrompt::NoDesk,
            PlatformPrompt::HostWhere,
            working(Doing::LookingForYourHost),
            HOST,
            looked(Looked::NothingAnswered),
            looked(Looked::CannotAsk),
            which(2),
            // The most the daemon finds.
            which(16),
            NEW_ONE,
            working(Doing::AskingYourHost),
            working(Doing::BringingThingsBack),
            recovered(214, 2, false),
            recovered(0, 0, true),
            recover("", None),
            recover(WORDS, None),
            recover(WORDS, NOT_A_WORD),
            recover(WORDS, Some(WordsRefusal::DoNotFit)),
        ];
        all.extend(STOPS.map(|why| PlatformPrompt::RecoverStopped { why }));
        all.extend([
            working(Doing::SettingUpYourHost),
            PlatformPrompt::HomeNetwork,
            PlatformPrompt::HostReady { line: host() },
        ]);
        all.extend(HOST_STOPS.map(|(why, ..)| PlatformPrompt::HostStopped { why }));
        all.extend(changes());
        all
    }

    fn drawn(p: &PromptLayer) -> String {
        html(
            &p.prompt,
            &p.form,
            Theme::Light,
            Contrast::Standard,
            Motion::Full,
        )
    }

    /// What of a page a person reads: what is between its tags, and what it says it is.
    fn read(page: &str) -> String {
        page.split("</style>").nth(1).unwrap().to_ascii_lowercase()
    }

    /// The control beside the host's line, pressed.
    fn press_aside(p: &mut PromptLayer) -> crate::PromptEnd {
        p.lay_out(SIZE, 1.0, Theme::Light, Contrast::Standard, 0.0);
        let (x0, y0, x1, y1) = rect(p, "#prompt-aside-0");
        p.press((x0 + x1) / 2.0, (y0 + y1) / 2.0, 0.0)
    }

    /// The words the screens do not say, on any card, whatever refused it.
    #[test]
    fn no_banned_word_on_any_card() {
        let line = |why| PlatformPrompt::HostLine {
            refused: Some(why),
            looked: None,
        };
        let refused = [
            line(LineRefusal::NotWhole),
            line(LineRefusal::AnotherKind),
            line(LineRefusal::NoAddress),
        ];
        let mut pages: Vec<String> = all().iter().chain(&refused).map(page).collect();
        for why in [
            Refused::TooLong,
            Refused::FileTooLarge,
            Refused::FileNotALine,
            Refused::FileNotRead,
            Refused::ManyFiles,
            Refused::NoDialog,
        ] {
            let mut p = PromptLayer::new(1, HOST);
            p.form.take_line(Err(why));
            pages.push(drawn(&p));
            assert!(pages.last().unwrap().contains(why.words()));
        }
        for why in [
            Refused::TooLong,
            Refused::FileTooLarge,
            Refused::FileNotALine,
            Refused::FileNotRead,
            Refused::ManyFiles,
            Refused::NoDialog,
            Refused::NotAHostFile,
        ] {
            let mut p = PromptLayer::new(1, change(study(), None));
            p.form.take_line(Err(why));
            pages.push(drawn(&p));
            assert!(pages.last().unwrap().contains(why.words()));
        }
        for saved in [
            Ok("Documents".to_owned()),
            Err(NotSaved::NoDialog),
            Err(NotSaved::NotWritten),
            Err(NotSaved::NameTaken),
        ] {
            let mut p = PromptLayer::new(1, changed(study(), Some(host()), true));
            p.form.host_file_saved(saved.clone());
            pages.push(drawn(&p));
            let says = saved.map_or_else(|why| why.words().to_owned(), |folder| folder + ". Keep");
            assert!(pages.last().unwrap().contains(&says));
        }
        for paste in [
            [WORDS, "extra"].join(" "),
            format!("amber {}", "x".repeat(33)),
        ] {
            let mut p = PromptLayer::new(1, recover("", None));
            p.form.paste(&paste);
            pages.push(drawn(&p));
            assert!(pages.last().unwrap().contains(">You pasted 25 words") != paste.contains("xx"));
        }
        for page in pages.iter().map(|page| read(page)) {
            // Said of the paper the words are written on, and not of a host.
            let page = page.replace("keep them somewhere safe, in this order.", "");
            for word in [
                "vault", "mailbox", "storage", "keeper", "backup", "safe", "synced", "cloud",
                "scan", "discover",
            ] {
                assert!(!page.contains(word), "{word}: {page}");
            }
        }
    }

    /// **A line is never drawn with its opening part**: not typed, at any key, and not pasted.
    /// Whole, it is one line that says where the host is, and the daemon is sent it as it was given.
    #[test]
    fn a_line_is_drawn_without_its_opening_part_and_sent_with_it() {
        let line = host();
        let sent = Some(Some(PromptAnswer::Line(line.clone())));
        let mut typed = PromptLayer::new(1, HOST);
        for (at, key) in line.char_indices() {
            typed.key(text(&key.to_string()));
            let page = read(&drawn(&typed));
            assert!(!page.contains("vault"), "{at}: {page}");
            assert!(!page.contains("class=\"refused\""), "{at}");
        }
        let mut pasted = PromptLayer::new(1, HOST);
        pasted.form.paste(&format!(" {line}\n"));
        let mut rest = PromptLayer::new(1, HOST);
        rest.form.paste(line.rsplit(':').next().unwrap());
        for p in [&mut typed, &mut pasted, &mut rest] {
            let page = drawn(p);
            assert!(page.contains(">203.0.113.9:7710, ends 9f3a<"), "{page}");
            assert!(page.contains(">Change<") && !read(&page).contains("vault"));
            assert_eq!(p.key(text("c")), None, "what is typed on does not touch it");
            assert_eq!(p.key(PromptKey::Enter), sent);
        }
        assert_eq!(press_aside(&mut pasted), None);
        assert!(drawn(&pasted).contains(">Choose a file<"));
        assert_eq!(pasted.key(PromptKey::Enter), None, "it was let go of");
        rest.key(PromptKey::Backspace);
        assert!(drawn(&rest).contains(">Choose a file<"));
        rest.key(text(&line[line.len() - 1..]));
        assert_eq!(rest.key(PromptKey::Enter), sent);
    }

    #[test]
    fn a_line_that_is_no_hosts_is_refused_in_words_and_not_sent() {
        let line = host();
        let no_colon = line.replacen("vault:", "vault", 1);
        let not_whole = Refused::Line(LineRefusal::NotWhole).words();
        let another = Refused::Line(LineRefusal::AnotherKind).words();
        let damaged = [&line[..line.len() - 1], &line[1..], &no_colon, "x"];
        let cases = damaged.map(|given| (given.to_owned(), not_whole));
        for (given, says) in cases
            .into_iter()
            .chain(others().map(|line| (line, another)))
        {
            let mut p = PromptLayer::new(1, HOST);
            p.form.paste(&given);
            let page = drawn(&p);
            assert!(page.contains(says), "{given}");
            assert!(!read(&page).contains("vault"), "{given}");
            assert_eq!(p.key(PromptKey::Enter), None, "{given}");

            let mut p = PromptLayer::new(1, HOST);
            for key in given.chars() {
                p.key(text(&key.to_string()));
                assert!(!read(&drawn(&p)).contains("vault"), "{given}");
            }
            assert_eq!(p.key(PromptKey::Enter), None, "{given}");
            assert!(drawn(&p).contains("class=\"refused\""), "{given}");
        }
    }

    /// What was typed in the place of the `:` is refused, and holds nothing against what
    /// comes next.
    #[test]
    fn a_letter_typed_for_the_colon_leaves_the_field_as_it_looks() {
        let line = host();
        let rest = line.rsplit(':').next().unwrap();
        for wrong in ["x", ""] {
            let mut p = PromptLayer::new(1, HOST);
            p.key(text("kotton-instance:vault"));
            if !wrong.is_empty() {
                p.key(text(wrong));
                assert!(drawn(&p).contains("class=\"refused\""));
            }
            p.form.paste(rest);
            let sent = PromptAnswer::Line(line.clone());
            assert_eq!(p.key(PromptKey::Enter), Some(Some(sent)), "{wrong}");
        }
    }

    /// A line that is longer than the field takes says so, and an empty clipboard says nothing.
    #[test]
    fn a_line_that_is_too_long_says_so() {
        let mut p = PromptLayer::new(1, HOST);
        p.form.paste("\n");
        assert!(!drawn(&p).contains("class=\"refused\""));
        p.form.paste(&crate::host_line::tests::long());
        assert!(drawn(&p).contains(Refused::TooLong.words()));
        assert_eq!(p.key(PromptKey::Enter), None);
    }

    /// A line that is damaged is mended in its place, and a long one is one row with the caret in
    /// it.
    #[test]
    fn a_long_line_is_one_row_and_is_edited_where_the_caret_is() {
        let line = host();
        let mut p = PromptLayer::new(1, HOST);
        p.lay_out(SIZE, 1.0, Theme::Light, Contrast::Standard, 0.0);
        let row = |p: &PromptLayer| {
            let (_, y0, _, y1) = rect(p, "#prompt-field-0");
            y1 - y0
        };
        let empty = row(&p);
        for widest in ["0", "4", "6", "a", "b", "d"] {
            let mut p = PromptLayer::new(1, HOST);
            p.form.paste(&widest.repeat(64));
            p.key(PromptKey::Home);
            for _ in 0..32 {
                p.key(PromptKey::Right);
            }
            p.lay_out(SIZE, 1.0, Theme::Light, Contrast::Standard, 0.0);
            assert_eq!(row(&p), empty, "{widest}");
        }
        p.form.paste(&line.replace("9f3a@", "9f3a@0"));
        for key in [PromptKey::Home, PromptKey::End] {
            p.key(key);
            p.lay_out(SIZE, 1.0, Theme::Light, Contrast::Standard, 0.0);
            assert_eq!(row(&p), empty);
            let (left, _, right, _) = rect(&p, "#prompt-field-0");
            let (caret, ..) = rect(&p, "#prompt-caret");
            assert!(left < caret && caret < right);
        }
        let past = line.len() - line.find('@').unwrap() - 1;
        for _ in 0..past {
            p.key(PromptKey::Left);
        }
        // A press where the caret is drawn leaves it there.
        p.lay_out(SIZE, 1.0, Theme::Light, Contrast::Standard, 0.0);
        let (x, y, _, y1) = rect(&p, "#prompt-caret");
        p.press(x, (y + y1) / 2.0, 0.0);
        p.key(PromptKey::Backspace);
        assert_eq!(
            p.key(PromptKey::Enter),
            Some(Some(PromptAnswer::Line(line)))
        );
    }

    /// The control that asks for a file is reached by a press and by Tab.
    #[test]
    fn a_file_is_asked_for_by_the_control_beside_the_line() {
        let mut p = PromptLayer::new(1, HOST);
        assert_eq!(press_aside(&mut p), None);
        assert!(p.file == crate::LineFile::Asked);
        let mut p = PromptLayer::new(1, HOST);
        p.key(TAB);
        assert_eq!(p.form.focus(), Focus::Aside(0));
        assert_eq!(p.key(PromptKey::Enter), None);
        assert!(p.file == crate::LineFile::Asked);
        p.key(TAB);
        assert_eq!(p.key(PromptKey::Enter), Some(Some(PromptAnswer::Back)));
    }

    #[test]
    fn a_new_passphrase_is_answered_once_it_is_given_twice() {
        let mut p = PromptLayer::new(1, NEW_ONE);
        p.key(text("correct horse"));
        p.key(TAB);
        p.key(text("correct horsf"));
        assert_eq!(p.key(PromptKey::Enter), None);
        assert!(drawn(&p).contains("The two passphrases are not the same."));
        p.key(PromptKey::Backspace);
        p.key(text("e"));
        let typed = PromptAnswer::Typed(SecretText::new("correct horse"));
        assert_eq!(p.key(PromptKey::Enter), Some(Some(typed)));
        p.key(TAB);
        assert_eq!(p.key(PromptKey::Enter), Some(Some(PromptAnswer::Back)));
        let weak = PlatformPrompt::NewPassphrase {
            why_asked: WhyPassphrase::GetItBack,
            refused: Some(PassphraseRefusal::Weak),
        };
        assert!(page(&weak).contains("too easy to guess"));
    }

    #[test]
    fn each_way_it_stops_has_its_own_words_and_both_buttons() {
        for (why, title, beside, act) in [
            (
                STOPS[0],
                "Your host did not answer",
                "Check the line",
                "Try again",
            ),
            (
                STOPS[1],
                "No copy for these words",
                "Try another host",
                "Check the words",
            ),
            (
                STOPS[2],
                "Your host needs an update",
                "Check the line",
                "Try again",
            ),
            (
                STOPS[3],
                "Kotton could not finish",
                "Check the line",
                "Try again",
            ),
        ] {
            let prompt = PlatformPrompt::RecoverStopped { why };
            let page = page(&prompt);
            for says in [title, beside, act] {
                assert!(page.contains(&format!(">{says}<")), "{why:?}: {says}");
            }
            let form = form(&prompt);
            let says = |said| answer(&prompt, &form, said);
            assert_eq!(says(Said::Act), Some(PromptAnswer::Again));
            assert_eq!(says(Said::Decline), Some(PromptAnswer::Back));
        }
    }

    /// **Nothing is chosen for a person who is asked where they are, or which host**: every choice
    /// looks like the others, none has the focus, and none says that it is chosen.
    #[test]
    fn nothing_is_chosen_beforehand_on_where_or_which() {
        for (prompt, says) in [
            (
                PlatformPrompt::HostWhere,
                vec!["I\u{2019}m at home", "I\u{2019}m somewhere else", "Back"],
            ),
            (
                which(2),
                vec!["192.168.100.232:57710", "192.168.100.231:57710", "Back"],
            ),
        ] {
            let page = read(&page(&prompt));
            let says = says.iter().map(|says| says.to_ascii_lowercase());
            assert_eq!(buttons(&page), says.collect::<Vec<_>>());
            assert_eq!(page.matches("class=\"act later\"").count(), 2);
            for chosen in ["act go", "focused", "aria-checked", PROMPT_ACT_ID, "track"] {
                assert!(!page.contains(chosen), "{chosen}: {page}");
            }
            assert!(!page.contains("class=\"lede\"") && !page.contains("class=\"note\""));
            assert_eq!(form(&prompt).focus(), Focus::Nowhere);
        }
        // What is said of the newest is in its row, and is not said where none is.
        let latest = format!("232:57710<div class=\"more\">{LATEST}</div>");
        let page = page(&which(2));
        assert!(page.contains(&latest) && page.matches(LATEST).count() == 1);
        assert!(!self::page(&which(1)).contains(LATEST));
    }

    /// Enter and a space answer neither as the card comes up. A place is chosen by a press on it, or
    /// by Tab to it and a key, as any button is, and a host is answered with its own number.
    #[test]
    fn enter_presses_neither_place() {
        let places = [PromptAnswer::AtHome, PromptAnswer::Elsewhere];
        let hosts = [PromptAnswer::Host(4), PromptAnswer::Host(3)];
        for (prompt, answers) in [(PlatformPrompt::HostWhere, places), (which(2), hosts)] {
            let mut p = laid_out(prompt.clone(), SIZE);
            for key in [PromptKey::Enter, text(" ")] {
                assert_eq!(p.key(key), None);
            }
            for (n, answer) in answers.into_iter().enumerate() {
                assert!(prompt.takes(&answer));
                let (x0, y0, x1, y1) = rect(&p, &format!("#{PROMPT_CHOICE_ID}{n}"));
                let pressed = p.press((x0 + x1) / 2.0, (y0 + y1) / 2.0, 0.0);
                assert_eq!(pressed, Some(Some(answer.clone())));
                p.key(TAB);
                assert_eq!(p.form.focus(), Focus::Choice(n));
                assert_eq!(p.key(PromptKey::Enter), Some(Some(answer)));
            }
        }
    }

    /// The newest is the first row, the others stay in the order given, and each row answers with its
    /// own host's number.
    #[test]
    fn the_newest_host_is_first_and_answers_its_own_number() {
        let prompt = which(4);
        let page = page(&prompt);
        let rows = [232, 231, 233, 234].map(|n| format!("192.168.100.{n}:57710"));
        assert_eq!(buttons(&page)[..4], rows);
        let mut p = laid_out(prompt, SIZE);
        let mut above = 0.0;
        for (n, number) in [4, 3, 5, 6].into_iter().enumerate() {
            let (x0, y0, x1, y1) = rect(&p, &format!("#{PROMPT_CHOICE_ID}{n}"));
            assert!(y0 > above);
            above = y0;
            let pressed = p.press((x0 + x1) / 2.0, (y0 + y1) / 2.0, 0.0);
            assert_eq!(pressed, Some(Some(PromptAnswer::Host(number))));
        }
    }

    #[test]
    fn escape_and_back_send_back() {
        let back = Some(Some(PromptAnswer::Back));
        for prompt in [PlatformPrompt::HostWhere, which(2), which(0)] {
            assert_eq!(answers(&prompt), [None, back.clone(), back.clone()]);
            let mut p = laid_out(prompt, SIZE);
            let (x0, y0, x1, y1) = rect(&p, &format!("#{PROMPT_DECLINE_ID}"));
            assert_eq!(p.press((x0 + x1) / 2.0, (y0 + y1) / 2.0, 0.0), back);
            assert_eq!(p.key(PromptKey::Escape), back);
            p.key(BACK);
            assert_eq!(p.form.focus(), Focus::Decline);
            assert_eq!(p.key(PromptKey::Enter), back);
        }
    }

    /// Why the line is asked for is one line above its box, and is not there where nobody looked.
    #[test]
    fn a_host_that_was_not_found_is_said_above_the_line() {
        for (why, says) in [
            (Looked::NothingAnswered, "No host answered on this network."),
            (
                Looked::CannotAsk,
                "This computer can\u{2019}t look on this network.",
            ),
        ] {
            let card = laid_out(looked(why), SIZE);
            assert!(drawn(&card).contains(&format!("<div class=\"lede\">{says}</div>")));
            assert!(rect(&card, ".lede").3 <= rect(&card, ".well").1);
        }
        assert!(!page(&HOST).contains("class=\"lede\""));
        let looking = page(&working(Doing::LookingForYourHost));
        assert!(looking.contains(">Looking for your host<") && buttons(&looking).is_empty());
    }

    /// What a prompt's two buttons and Escape answer it with, each of which it takes.
    fn answers(prompt: &PlatformPrompt) -> [crate::PromptEnd; 3] {
        [Said::Act, Said::Decline, Said::Escape].map(|said| {
            let end = PromptLayer::new(1, prompt.clone()).end(said);
            if let Some(Some(answer)) = &end {
                assert!(prompt.takes(answer), "{prompt:?}: {answer:?}");
            }
            end
        })
    }

    fn buttons(page: &str) -> Vec<&str> {
        let after = page.split("role=\"button\"").skip(1);
        after.map(|b| b.split(['>', '<']).nth(1).unwrap()).collect()
    }

    /// Escape declines the question, which goes to the daemon as no answer and is not a no.
    #[test]
    fn the_home_network_is_a_yes_or_a_no() {
        let page = page(&PlatformPrompt::HomeNetwork);
        assert!(page.contains(">Is this your home network?<"));
        assert!(page.contains(">Your host runs only at home.<"));
        assert_eq!(buttons(&page), ["No", "Yes"]);
        assert_eq!(
            answers(&PlatformPrompt::HomeNetwork),
            [
                Some(Some(PromptAnswer::Yes)),
                Some(Some(PromptAnswer::No)),
                Some(None)
            ]
        );
    }

    /// The line is drawn without its opening part, and what is drawn is a whole line to the card that
    /// asks for one.
    #[test]
    fn a_ready_host_shows_a_line_that_can_be_typed_on_another_computer() {
        let ready = |line: String| PlatformPrompt::HostReady { line };
        let shown = page(&ready(host()));
        assert!(shown.contains(">Your host is ready<"));
        assert!(shown.contains(">This computer keeps the drive.<"));
        assert_eq!(buttons(&shown), ["Done"]);
        let label = "<div class=\"note\"><div class=\"label\">Your host\u{2019}s address</div>";
        let line = shown.split(label).nth(1).unwrap();
        let mut p = PromptLayer::new(1, HOST);
        p.form.paste(line.split('<').next().unwrap());
        let sent = PromptAnswer::Line(host());
        assert_eq!(p.key(PromptKey::Enter), Some(Some(sent)));
        let seen = Some(Some(PromptAnswer::Seen));
        assert_eq!(answers(&ready(host())), [seen.clone(), None, seen]);
        assert!(page(&ready("<b>".into())).contains(">&lt;b&gt;<"));
        let another = "kotton-invite:vault:c4";
        assert!(page(&ready(another.into())).contains(&format!("</div>{another}<")));
    }

    #[test]
    fn each_way_no_drive_was_made_has_its_line_and_a_second_try_where_it_can_differ() {
        let (seen, again) = (PromptAnswer::Seen, PromptAnswer::Again);
        for (why, says, twice) in HOST_STOPS {
            let prompt = PlatformPrompt::HostStopped { why };
            let page = page(&prompt);
            assert!(page.contains(">No drive was made<"));
            assert!(page.contains(&format!(">{says}<")), "{why:?}");
            let close = Some(Some(seen.clone()));
            let [act, _, escape] = answers(&prompt);
            assert_eq!(escape, close);
            if twice {
                assert_eq!(buttons(&page), ["Close", "Try again"], "{why:?}");
                assert_eq!(act, Some(Some(again.clone())));
                assert_eq!(answers(&prompt)[1], close);
            } else {
                assert_eq!(buttons(&page), ["Close"], "{why:?}");
                assert_eq!(act, close);
            }
        }
    }

    /// What Windows asks is spoken of there and nowhere else.
    #[test]
    fn a_host_being_set_up_is_said_on_the_working_card() {
        let prompt = working(Doing::SettingUpYourHost);
        let page = page(&prompt);
        assert!(page.contains(">Setting up your host\u{2026}<") && buttons(&page).is_empty());
        let allow = page.contains(">If Windows asks about Kotton Host, choose Allow.<");
        assert_eq!(allow, cfg!(windows));
        assert_eq!(answers(&prompt), [None, None, None]);
    }

    #[test]
    fn who_is_back_is_told_what_came_with_them() {
        let retired = "The words you used are now the only set that brings it back.";
        for (prompt, says, tells) in [
            (
                recovered(214, 0, false),
                "again. 214 things came back with it.<",
                false,
            ),
            (
                recovered(1, 1, false),
                "again. 1 thing came back with it.<",
                true,
            ),
            (recovered(0, 0, false), "on this computer again.<", false),
            (
                recovered(7, 2, true),
                "again. Your things are still coming.<",
                true,
            ),
        ] {
            let page = page(&prompt);
            assert!(
                page.contains(">Welcome back, Ana<") && page.contains(says),
                "{page}"
            );
            assert_eq!(page.contains(retired), tells);
            let answered = answer(&prompt, &form(&prompt), Said::Act);
            assert_eq!(answered, Some(PromptAnswer::Seen));
        }
    }

    /// **The track moves while Kotton works**, and is still where less motion was asked for. The
    /// card has no button and answers nothing.
    #[test]
    fn a_working_cards_track_moves_and_the_card_takes_no_answer() {
        let mut places = Vec::new();
        for motion in [Motion::Full, Motion::Reduced] {
            let mut p = PromptLayer::new(1, working(Doing::AskingYourHost));
            p.motion = motion;
            p.lay_out(SIZE, 1.0, Theme::Light, Contrast::Standard, 0.0);
            let mut at = |now: f64| {
                p.doc.as_mut().unwrap().inner_mut().resolve(now);
                rect(&p, ".fill").0
            };
            places.push([at(0.4), at(0.8), at(1.2)]);
            let moves = p.doc.as_ref().unwrap().inner().is_animating();
            assert_eq!(moves, motion == Motion::Full);
            for key in [TAB, PromptKey::Enter, PromptKey::Escape, text(" ")] {
                assert_eq!(p.key(key), None);
            }
        }
        let [moving, still] = [places[0], places[1]];
        assert!(moving[0] < moving[1] && moving[1] < moving[2], "{moving:?}");
        assert!(still[0] == still[1] && still[1] == still[2], "{still:?}");
        let page = page(&working(Doing::BringingThingsBack));
        assert!(page.contains(">Bringing your things back<") && !page.contains("role=\"button\""));
    }

    /// What a card says under its title, a paragraph each.
    fn ledes(page: &str) -> Vec<&str> {
        let after = page.split("<div class=\"lede\">").skip(1);
        after.map(|p| p.split('<').next().unwrap()).collect()
    }

    /// A press in the middle of what `id` names.
    fn press_on(p: &mut PromptLayer, id: &str) -> crate::PromptEnd {
        p.lay_out(SIZE, 1.0, Theme::Light, Contrast::Standard, 0.0);
        let (x0, y0, x1, y1) = rect(p, &format!("#{id}"));
        p.press((x0 + x1) / 2.0, (y0 + y1) / 2.0, 0.0)
    }

    /// **Nothing is chosen for the person where a host is connected to, compared or replaced**: the
    /// two buttons look alike, neither has the focus, Enter and a space press neither, and Escape is
    /// the one that changes nothing.
    #[test]
    fn the_digits_and_the_replace_cards_preselect_nothing_and_escape_is_no() {
        let (yes, no) = (Some(Some(PromptAnswer::Yes)), Some(Some(PromptAnswer::No)));
        let lost = gone(study(), DriveHolds::WhenNeeded, EarlierWords::AllLost);
        for (prompt, title, says) in [
            (digits(), ">Do these match?<", ["No", "Yes"]),
            (lost, ">Replace Study?<", ["Cancel", "Replace"]),
            (
                host_at(study()),
                ">Connect to 203.0.113.9:7710?<",
                ["Back", "Connect"],
            ),
        ] {
            let page = read(&page(&prompt));
            assert!(page.contains(&title.to_ascii_lowercase()), "{page}");
            assert_eq!(buttons(&page), says.map(str::to_ascii_lowercase));
            assert_eq!(page.matches("class=\"act later\"").count(), 2);
            for chosen in ["act go", "focused", "aria-checked"] {
                assert!(!page.contains(chosen), "{chosen}: {page}");
            }
            let mut p = laid_out(prompt.clone(), SIZE);
            assert_eq!(p.form.focus(), Focus::Nowhere);
            for key in [PromptKey::Enter, text(" ")] {
                assert_eq!(p.key(key), None);
            }
            assert_eq!(answers(&prompt), [yes.clone(), no.clone(), no.clone()]);
            assert_eq!(press_on(&mut p, PROMPT_ACT_ID), yes);
            assert_eq!(press_on(&mut p, PROMPT_DECLINE_ID), no);
            p.key(TAB);
            assert_eq!(
                p.key(PromptKey::Enter),
                no,
                "the first is the one that changes nothing"
            );
        }
        let page = page(&digits());
        assert!(page.contains("<div class=\"digits\">798 095</div>"));
        assert!(page.contains(
            ">Your new host shows six digits too. It will see your network address while Kotton \
             is open.<"
        ));
    }

    /// **A yes that moves the drive says so**, and the card does not say that it will where it may
    /// not.
    #[test]
    fn the_address_card_says_that_the_drive_may_move() {
        for (host, called) in [(study(), "Study"), (None, "your host")] {
            let says = format!(
                "This is the address you were given for {called}. If this drive isn\u{2019}t there yet, it \
                 moves there."
            );
            assert_eq!(ledes(&page(&host_at(host))), [says]);
        }
    }

    #[test]
    fn its_gone_is_drawn_only_where_the_stop_offers_it() {
        for (why, title, named, unnamed) in CHANGE_STOPS {
            for (host, says) in [(study(), named), (None, unnamed)] {
                let prompt = stopped(why, host);
                let page = page(&prompt);
                assert!(page.contains(&format!(">{title}<")), "{why:?}");
                assert_eq!(ledes(&page), [says], "{why:?}");
                let mut drawn = vec!["Close"];
                drawn.extend(why.again().then_some("Try again"));
                drawn.extend(why.gone().then_some("It\u{2019}s gone"));
                assert_eq!(buttons(&page), drawn, "{why:?}");
                let seen = Some(Some(PromptAnswer::Seen));
                let [act, decline, escape] = answers(&prompt);
                assert_eq!((&decline, &escape), (&seen, &seen));
                let again = Some(Some(PromptAnswer::Again));
                assert_eq!(act, if why.again() { again } else { seen });
                let mut p = PromptLayer::new(1, prompt);
                let gone = why.gone().then_some(Some(PromptAnswer::Gone));
                assert_eq!(p.end(Said::Way), gone, "{why:?}");
                if why.gone() {
                    assert_eq!(press_on(&mut p, PROMPT_WAY_ID), gone);
                }
            }
        }
        assert_eq!(
            CHANGE_STOPS.iter().filter(|(why, ..)| why.gone()).count(),
            1
        );
    }

    /// **What a host gave goes to the daemon as it was given, and is nowhere on the card**, typed,
    /// pasted or from a file, and in nothing that is printed. The card that comes back has none of it.
    #[test]
    fn what_a_host_gave_is_sent_whole_and_not_drawn_back() {
        let [.., invite] = others();
        for given in [invite.as_str(), &host(), "<b>nothing a host gives</b>"] {
            let sent = Some(Some(PromptAnswer::HostGiven(SecretText::new(given))));
            let mut typed = PromptLayer::new(1, change(study(), None));
            let mut pasted = PromptLayer::new(1, change(study(), None));
            let mut over = PromptLayer::new(1, change(study(), Some(GivenRefusal::NotRead)));
            let mut from_a_file = PromptLayer::new(1, change(None, None));
            for key in given.chars() {
                typed.key(text(&key.to_string()));
            }
            pasted.form.paste(&format!("{given}\r\n"));
            over.key(text("something else"));
            over.form.paste(given);
            from_a_file.form.take_line(Ok(given.into()));
            for p in [&mut typed, &mut pasted, &mut over, &mut from_a_file] {
                let page = read(&drawn(p));
                // The title, the line and the buttons aside, what is drawn is dots.
                let field = page.split("id=\"prompt-line-0\">").nth(1).unwrap();
                let field = field.split("</div>").next().unwrap();
                let mut drawn = String::new();
                for part in field.split('<') {
                    drawn += part.split_once('>').map_or(part, |(_, text)| text);
                }
                assert_eq!(drawn.replace('\u{2022}', ""), "\u{2026}", "{given}");
                assert!(!page.contains("class=\"refused\"") && !page.contains(">show<"));
                let end = p.key(PromptKey::Enter);
                assert!(!format!("{end:?}").contains(given));
                assert_eq!(end, sent);
            }
            // A press in the field, or two, show none of it, and what is pasted next is all there is.
            pasted.lay_out(SIZE, 1.0, Theme::Light, Contrast::Standard, 0.0);
            assert_eq!(press_on(&mut pasted, "prompt-line-0"), None);
            assert_eq!(press_on(&mut pasted, "prompt-line-0"), None);
            pasted.form.paste("another");
            let another = PromptAnswer::HostGiven(SecretText::new("another"));
            assert_eq!(pasted.key(PromptKey::Enter), Some(Some(another)));
        }
    }

    #[test]
    fn what_a_host_gave_is_asked_for_in_one_field_with_a_file_beside_it() {
        let empty = page(&change(study(), None));
        assert!(empty.contains(">Change host<") && empty.contains(">Choose a file<"));
        assert!(empty.contains(">Paste what your new host gave you<"));
        assert!(!empty.contains("class=\"label\"") && !empty.contains("Use this computer"));
        assert_eq!(ledes(&empty), ["Kept by Study."]);
        // With no name the host may have none here, or there may be no host.
        assert!(ledes(&page(&change(None, None))).is_empty());

        let back = Some(Some(PromptAnswer::Back));
        let prompt = change(study(), None);
        assert_eq!(answers(&prompt), [None, back.clone(), back.clone()]);
        let mut p = laid_out(prompt, SIZE);
        assert_eq!(p.form.focus(), Focus::Field(0));
        assert_eq!(p.key(PromptKey::Enter), None, "nothing was given");
        p.key(text(" "));
        assert_eq!(p.key(PromptKey::Enter), None, "a space is nothing");
        assert_eq!(p.ime(kurbo::Point::ZERO), PromptIme::Off);
        assert_eq!(press_aside(&mut p), None);
        assert!(p.file == crate::LineFile::Asked);

        for (why, says) in [
            (GivenRefusal::NotRead, "That is not something a host gives."),
            (
                GivenRefusal::OnlySaysWhere,
                "That says where a host is. Paste its invite to use it.",
            ),
        ] {
            let mut p = laid_out(change(study(), Some(why)), SIZE);
            assert!(drawn(&p).contains(&format!("<div class=\"refused\">{says}</div>")));
            assert!(
                rect(&p, ".refused").1 >= rect(&p, ".well").3,
                "under the field"
            );
            p.key(text("k"));
            assert!(!drawn(&p).contains("class=\"refused\""));
        }
        // An invite is not read from a file, and the card says where it goes.
        let mut p = PromptLayer::new(1, change(study(), None));
        let invite = Refused::Line(LineRefusal::AnotherKind);
        p.form.take_line(Err(invite));
        assert!(drawn(&p).contains(Refused::NotAHostFile.words()));
        p.form.paste(&"x".repeat(5000));
        assert!(drawn(&p).contains(Refused::TooLong.words()));
        assert_eq!(p.key(PromptKey::Enter), None);
    }

    /// **The card that replaces a host says what is lost before the person says yes**: what of the
    /// drive, and which of the recovery words they made.
    #[test]
    fn the_replace_card_says_what_becomes_of_each_answer_about_earlier_words() {
        let all = "This computer has all of this drive and will put it on the new host.";
        let some = "This computer has only the files it opened. The rest was on Study and will be \
                    lost.";
        let old = some.replace("Study", "your old host");
        for (holds, host, files) in [
            (DriveHolds::All, study(), all),
            (DriveHolds::WhenNeeded, study(), some),
            (DriveHolds::WhenNeeded, None, old.as_str()),
        ] {
            for (words, says) in [
                (EarlierWords::NoneMade, None),
                (
                    EarlierWords::StillWork,
                    Some("Your recovery words will still work."),
                ),
                (
                    EarlierWords::SomeLost,
                    Some("Some of your recovery words will stop working. Make new ones after."),
                ),
                (
                    EarlierWords::AllLost,
                    Some("Your recovery words will stop working. Make new ones after."),
                ),
            ] {
                let page = page(&gone(host.clone(), holds, words));
                let lines: Vec<&str> = std::iter::once(files).chain(says).collect();
                assert_eq!(ledes(&page), lines, "{holds:?} {words:?}");
            }
        }
        let unnamed = page(&gone(None, DriveHolds::All, EarlierWords::NoneMade));
        assert!(unnamed.contains(">Replace your old host?<"));
    }

    /// **Save host file answers nothing and leaves the card up**, and the line is then where the file
    /// is. There is no file to save where the daemon gave no line.
    #[test]
    fn save_host_file_is_the_windows_own_and_the_card_stays() {
        let prompt = changed(study(), Some(host()), true);
        let mut p = laid_out(prompt.clone(), SIZE);
        let page = drawn(&p);
        assert!(page.contains(">Kept by Study<"));
        assert_eq!(buttons(&page), ["Save host file", "Done"]);
        let find = "Your other computers need this file to find Study.";
        assert_eq!(ledes(&page), [find]);
        assert!(!read(&page).contains("9f3a"), "the line is not drawn");
        let seen = Some(Some(PromptAnswer::Seen));
        assert_eq!(answers(&prompt), [seen.clone(), None, seen.clone()]);
        assert_eq!(press_on(&mut p, PROMPT_DECLINE_ID), None);
        assert!(p.file == crate::LineFile::Asked);
        p.form.host_file_saved(Ok("<b>Documents".into()));
        let saved = "Saved in &lt;b&gt;Documents. Keep it with your files, not with your words.";
        assert_eq!(ledes(&drawn(&p)), [saved]);
        assert_eq!(buttons(&drawn(&p)), ["Save host file", "Done"]);
        p.form.host_file_saved(Err(NotSaved::NotWritten));
        assert_eq!(ledes(&drawn(&p)), [find]);
        assert!(drawn(&p).contains(NotSaved::NotWritten.words()));
        assert_eq!(press_on(&mut p, PROMPT_ACT_ID), seen);

        let none = changed(None, None, true);
        let mut p = PromptLayer::new(1, none.clone());
        assert_eq!(p.end(Said::Decline), None);
        assert!(p.file == crate::LineFile::None);
        let page = self::page(&none);
        assert!(page.contains(">Kept by your new host<") && ledes(&page).is_empty());
        assert_eq!(buttons(&page), ["Done"]);
        let there = self::page(&changed(None, Some(host()), false));
        assert!(there.contains(">Kept by your host<") && ledes(&there).is_empty());
    }

    #[test]
    fn a_change_of_host_says_what_is_being_done() {
        for (doing, says) in [
            (Doing::ReachingYourHost, ">Reaching your host<"),
            (Doing::MovingYourDrive, ">Moving your drive<"),
        ] {
            let page = page(&working(doing));
            assert!(page.contains(">Changing host\u{2026}<") && page.contains(says));
            assert!(buttons(&page).is_empty());
        }
    }

    #[test]
    fn who_is_back_without_their_host_is_told_so() {
        let mut prompt = recovered(3, 0, false);
        let alone = "It came from this computer alone, and not from your host.";
        assert!(!page(&prompt).contains(alone));
        if let PlatformPrompt::Recovered { alone, .. } = &mut prompt {
            *alone = true;
        }
        assert!(page(&prompt).contains(&format!(">{alone}<")));
    }

    /// A host's name is text, and a long one stays on the card.
    #[test]
    fn a_hosts_name_is_text_and_stays_on_the_card() {
        let long = Some(format!("<b>{}", "W".repeat(400)));
        let stop = HostChangeStop::BothHold;
        for prompt in [
            change(long.clone(), None),
            host_at(long.clone()),
            gone(long.clone(), DriveHolds::WhenNeeded, EarlierWords::AllLost),
            changed(long.clone(), Some(host()), true),
            stopped(stop, long),
        ] {
            assert!(!page(&prompt).contains("<b>"));
            let layer = laid_out(prompt.clone(), crate::MIN_WINDOW);
            let on = rect(&layer, ".card");
            assert!(on.1 >= 20.0 && on.3 <= crate::MIN_WINDOW.1 as f32 - 20.0);
            for part in [".title", ".lede"] {
                let (x0, _, x1, _) = rect(&layer, part);
                assert!(on.0 < x0 && x1 < on.2, "{prompt:?}: {part}");
            }
        }
    }

    fn text(t: &str) -> PromptKey {
        PromptKey::Text(t.into())
    }

    const TAB: PromptKey = PromptKey::Tab { back: false };
    const BACK: PromptKey = PromptKey::Tab { back: true };

    fn page(prompt: &PlatformPrompt) -> String {
        html(
            prompt,
            &form(prompt),
            Theme::Light,
            Contrast::Standard,
            Motion::Full,
        )
    }

    fn laid_out(prompt: PlatformPrompt, size: (u32, u32)) -> PromptLayer {
        let mut layer = PromptLayer::new(1, prompt);
        layer.lay_out(size, 1.0, Theme::Light, Contrast::Standard, 0.0);
        layer
    }

    /// Where the first element `find` matches is: left, top, right, bottom.
    fn rect(layer: &PromptLayer, find: &str) -> (f32, f32, f32, f32) {
        let doc = layer.doc.as_ref().unwrap().inner();
        let node = doc.query_selector(find).unwrap().unwrap();
        let node = doc.get_node(node).unwrap();
        let (at, size) = (node.absolute_position(0.0, 0.0), node.final_layout().size);
        (at.x, at.y, at.x + size.width, at.y + size.height)
    }

    /// A welcome is answered when there is a name and the two passphrases are one, by Enter in
    /// the last field; Tab and Shift+Tab go round the fields and the button.
    #[test]
    fn a_welcome_is_answered_once_it_has_a_name_and_one_passphrase_twice() {
        let mut p = PromptLayer::new(1, WELCOME);
        assert_eq!(p.key(text(" ")), None);
        assert_eq!(p.key(TAB), None);
        p.key(text("correct horse"));
        p.key(PromptKey::Enter);
        p.key(text("correct horsf"));
        let drawn = html(
            &p.prompt,
            &p.form,
            Theme::Light,
            Contrast::Standard,
            Motion::Full,
        );
        assert!(drawn.contains("The two passphrases are not the same."));
        assert_eq!(p.key(PromptKey::Enter), None, "they are not the same");
        p.key(PromptKey::Backspace);
        p.key(text("e"));
        assert_eq!(p.key(PromptKey::Enter), None, "a space is not a name");
        p.key(BACK);
        p.key(BACK);
        p.key(text("Ana "));
        p.key(BACK);
        assert_eq!(p.form.focus(), Focus::Way);
        p.key(BACK);
        assert_eq!(p.form.focus(), Focus::Act);
        let made = Some(Some(PromptAnswer::NewIdentity {
            name: "Ana".into(),
            passphrase: SecretText::new("correct horse"),
        }));
        assert_eq!(p.key(PromptKey::Enter), made);
        p.key(BACK);
        assert_eq!(p.form.focus(), Focus::Field(AGAIN));
        assert_eq!(p.key(PromptKey::Enter), made);

        let mut empty = PromptLayer::new(1, WELCOME);
        empty.key(text("Ana"));
        empty.key(BACK);
        empty.key(BACK);
        assert_eq!(empty.form.focus(), Focus::Act);
        assert_eq!(empty.key(PromptKey::Enter), None, "no passphrase");
    }

    #[test]
    fn an_unlock_is_answered_with_what_was_typed() {
        let mut p = PromptLayer::new(1, unlock("Ana"));
        assert_eq!(p.key(PromptKey::Enter), None);
        p.key(text(" pass "));
        assert_eq!(
            p.key(PromptKey::Enter),
            Some(Some(PromptAnswer::Typed(SecretText::new(" pass "))))
        );
    }

    /// **The welcome and the unlock have another way in**, whatever refused them and whatever is
    /// typed: a press on it, or Tab to it and Enter or a space. No other card has one.
    #[test]
    fn a_welcome_and_an_unlock_have_another_way_in() {
        let waits = PlatformPrompt::Unlock {
            name: "Ana".into(),
            refused: Some(UnlockRefusal::Wait { seconds: 60 }),
        };
        let another = Some(Some(PromptAnswer::AnotherWay));
        for (prompt, says) in [
            (WELCOME, ">I already have an identity<"),
            (unlock("Ana"), ">Forgot your passphrase?<"),
            (waits, ">Forgot your passphrase?<"),
        ] {
            assert!(page(&prompt).contains(says) && prompt.takes(&PromptAnswer::AnotherWay));
            let mut p = PromptLayer::new(1, prompt);
            p.key(text("half"));
            p.lay_out(SIZE, 1.0, Theme::Light, Contrast::Standard, 0.0);
            let (x0, y0, x1, y1) = rect(&p, &format!("#{PROMPT_WAY_ID}"));
            assert!(y0 > rect(&p, &format!("#{PROMPT_ACT_ID}")).3);
            assert_eq!(
                p.press((x0 + x1) / 2.0, (y0 + y1) / 2.0, 0.0),
                another.clone()
            );
            p.key(BACK);
            assert_eq!(p.form.focus(), Focus::Way);
            for key in [PromptKey::Enter, text(" ")] {
                assert_eq!(p.key(key), another.clone());
            }
        }
        let ways = all()
            .iter()
            .filter(|p| page(p).contains(PROMPT_WAY_ID) && p.takes(&PromptAnswer::AnotherWay))
            .count();
        assert_eq!(ways, 2);
    }

    /// The words, answered.
    fn sent() -> crate::PromptEnd {
        Some(Some(PromptAnswer::Words(SecretText::new(WORDS))))
    }

    /// **The words are typed one after another**, with a space or Enter between, and are answered
    /// by Enter after the last. How many are in is said, and nothing is answered before all are.
    #[test]
    fn the_words_are_typed_and_answered() {
        let mut p = PromptLayer::new(1, recover("", None));
        assert!(drawn(&p).contains(">Type them in order, or paste all twenty-four.<"));
        for (n, word) in WORDS.split(' ').enumerate() {
            assert_eq!(p.form.focus(), Focus::Field(n));
            for letter in word.to_uppercase().chars() {
                p.key(text(&letter.to_string()));
            }
            let page = drawn(&p);
            assert_eq!(page.matches(" at\"").count(), 1);
            let says = match n {
                0 => ">Type them".to_owned(),
                23 => ">24 of 24<".to_owned(),
                n => format!(">{n} of 24<"),
            };
            assert!(
                page.contains(&says) && page.contains(&format!(">{word}<")),
                "{n}"
            );
            assert_eq!(page.contains("aria-disabled=\"true\""), n < 23);
            if n < 23 {
                assert_eq!(answer(&p.prompt, &p.form, Said::Act), None);
                let on = [text(" "), PromptKey::Enter][n % 2].clone();
                assert_eq!(p.key(on), None);
                // A second one passes over no word.
                assert_eq!(p.key(text(" ")), None);
                assert_eq!(p.key(PromptKey::Enter), None);
            }
        }
        assert_eq!(p.key(text(" ")), None);
        assert_eq!(p.key(PromptKey::Enter), sent());
        assert_eq!(
            answer(&p.prompt, &p.form, Said::Decline),
            Some(PromptAnswer::Back)
        );
    }

    /// **A paste of all the words fills every tile**, wherever the caret is, whatever is between
    /// them and in capitals or not, and Enter goes on with them.
    #[test]
    fn a_paste_of_twenty_four_fills_every_tile() {
        let lines = WORDS.replace(' ', "\r\n");
        let columns = format!(
            "\n\t {} \n",
            WORDS.to_uppercase().replace(' ', " \u{a0}\n  ")
        );
        for paste in [WORDS, &lines, &columns] {
            for before in ["", WORDS, "amber basket"] {
                let mut p = PromptLayer::new(1, recover(before, None));
                p.key(TAB);
                p.key(text("half"));
                p.form.paste(paste);
                assert!(drawn(&p).contains(">24 of 24<"));
                assert_eq!(p.key(PromptKey::Enter), sent());
            }
        }
    }

    /// **The words are joined for the answer and for nothing else**: not by a key, nor by a drawing.
    #[test]
    fn the_words_are_joined_only_for_the_answer() {
        let joined = || crate::field::words::JOINED.with(std::cell::Cell::get);
        let mut p = PromptLayer::new(1, recover("", None));
        p.form.paste(WORDS);
        for key in [TAB, BACK, BACK, BACK] {
            assert_eq!(p.key(key), None);
            assert!(drawn(&p).contains("aria-disabled=\"false\""));
        }
        assert_eq!((p.form.focus(), joined()), (Focus::Field(23), 0));
        assert_eq!(p.key(PromptKey::Enter), sent());
        assert_eq!(joined(), 1);
    }

    /// Fewer fill the tiles from the caret on, and one goes in at the caret. More than there is
    /// room for are refused in words, and what was there stays.
    #[test]
    fn a_paste_of_another_number_is_shown_or_refused() {
        let (short, last) = WORDS.rsplit_once(' ').unwrap();
        let mut p = PromptLayer::new(1, recover("", None));
        p.form.paste(short);
        assert!(drawn(&p).contains(">23 of 24<"));
        assert_eq!(p.form.focus(), Focus::Field(23));
        assert_eq!(answer(&p.prompt, &p.form, Said::Act), None);
        p.form.paste("two words");
        assert!(drawn(&p).contains(">You pasted 2 words, and there is room for 1.<"));
        p.form.paste(&format!("{WORDS} extra"));
        assert!(drawn(&p).contains(">You pasted 25 words, and there is room for 24.<"));
        p.form.paste(&"x".repeat(33));
        assert!(drawn(&p).contains(">What you pasted is not a set of recovery words.<"));
        p.form.paste(" \n");
        assert!(drawn(&p).contains(">23 of 24<"));
        p.key(text("yel"));
        p.form.paste(&format!(" {}\n", &last[3..]));
        assert_eq!(p.key(PromptKey::Enter), sent());
    }

    /// Tab and Shift+Tab go from tile to tile, and Backspace goes from an empty one to the end of
    /// the one before.
    #[test]
    fn tab_and_backspace_go_across_the_tiles() {
        let mut p = PromptLayer::new(1, recover("", None));
        p.key(PromptKey::Backspace);
        assert_eq!(p.form.focus(), Focus::Field(0));
        for key in [text("ambe"), TAB, TAB, text("x"), PromptKey::Backspace] {
            p.key(key);
        }
        assert_eq!(p.form.focus(), Focus::Field(2));
        p.key(PromptKey::Backspace);
        assert_eq!(p.form.focus(), Focus::Field(1));
        p.key(PromptKey::Backspace);
        assert_eq!(
            (p.form.focus(), typed(&p.form, 0)),
            (Focus::Field(0), "ambe")
        );
        p.key(PromptKey::Home);
        p.key(TAB);
        p.key(PromptKey::Backspace);
        p.key(text("r"));
        assert_eq!(typed(&p.form, 0), "amber");
        for focus in [Focus::Act, Focus::Decline, Focus::Field(23)] {
            p.key(BACK);
            assert_eq!(p.form.focus(), focus);
        }
        assert_eq!(
            p.key(PromptKey::Enter),
            None,
            "an empty last tile answers nothing"
        );
    }

    /// **A word that is not one is marked, and stays so until it is changed.** What was typed is
    /// there, and is not sent again as it was.
    #[test]
    fn a_word_that_is_not_one_is_marked_until_it_is_changed() {
        let typed_in = WORDS.replace("harbor", "harbour");
        let mut p = PromptLayer::new(1, recover(&typed_in, NOT_A_WORD));
        let marked = |p: &PromptLayer| {
            let page = read(&drawn(p));
            let marks = page.contains("class=\"word at bad\" id=\"prompt-field-7\"")
                || page.contains("class=\"word bad\" id=\"prompt-field-7\"");
            assert_eq!(page.matches(" bad\"").count(), usize::from(marks));
            assert_eq!(
                marks,
                page.contains(">word 8 is not one of the words. check")
            );
            assert_eq!(marks, page.contains("aria-disabled=\"true\""));
            assert_ne!(marks, page.contains(">24 of 24<"));
            marks
        };
        assert!(marked(&p) && p.form.focus() == Focus::Field(7));
        assert_eq!(answer(&p.prompt, &p.form, Said::Act), None);
        for key in [TAB, PromptKey::Backspace, text("d"), BACK, PromptKey::End] {
            p.key(key);
        }
        p.key(PromptKey::Left);
        assert!(marked(&p));
        p.key(PromptKey::Backspace);
        assert!(!marked(&p));
        assert_eq!(answer(&p.prompt, &p.form, Said::Act), sent().unwrap());
        // A number that names no tile marks none and shuts nothing for good.
        for number in [0, 25, u32::MAX] {
            let refused = Some(WordsRefusal::NotAWord { number });
            let mut p = PromptLayer::new(1, recover(WORDS, refused));
            assert!(!drawn(&p).contains(" bad\""));
            p.form.paste(WORDS);
            assert_eq!(p.key(PromptKey::Enter), sent());
        }
    }

    /// Words that do not go together are said to, and none is marked. A question that comes back
    /// with no words says nothing of them.
    #[test]
    fn words_that_do_not_fit_are_refused_in_words() {
        let refused = Some(WordsRefusal::DoNotFit);
        let mut p = PromptLayer::new(1, recover(WORDS, refused));
        let page = drawn(&p);
        assert!(page.contains(">These words do not go together.") && !page.contains(" bad\""));
        assert!(page.contains("aria-disabled=\"true\""));
        p.key(TAB);
        p.key(text("x"));
        assert!(!drawn(&p).contains("class=\"refused\""));
        assert!(!self::page(&recover("", refused)).contains("class=\"refused\""));
        // Words that come back with nothing wrong are ready, and the key that answered the
        // question before does not answer this one.
        let mut p = PromptLayer::new(1, recover(WORDS, None));
        assert!(drawn(&p).contains("aria-disabled=\"false\""));
        assert_eq!(p.key(PromptKey::Enter), None);
        p.key(BACK);
        assert_eq!(p.key(PromptKey::Enter), sent());
    }

    /// A press puts the caret in a tile, and the words are typed with no input method. The tiles
    /// stand where they did, whichever has the caret and however long a word is.
    #[test]
    fn the_tiles_stand_still_and_take_no_input_method() {
        let mut p = laid_out(recover(WORDS, None), SIZE);
        let place = |p: &PromptLayer, n: usize| rect(p, &format!("#prompt-field-{n}"));
        let before = [place(&p, 0), place(&p, 12), place(&p, 23)];
        let (x0, y0, x1, y1) = before[1];
        assert_eq!(p.press(x1 - 4.0, (y0 + y1) / 2.0, 0.0), None);
        assert_eq!(p.form.focus(), Focus::Field(12));
        p.key(text(&"n".repeat(26)));
        p.lay_out(SIZE, 1.0, Theme::Light, Contrast::Standard, 0.0);
        assert_eq!([place(&p, 0), place(&p, 12), place(&p, 23)], before);
        assert_eq!(p.ime(kurbo::Point::ZERO), PromptIme::Off);
        let (caret, ..) = p.form.caret(&p.doc.as_ref().unwrap().inner()).unwrap();
        assert!(
            caret as f32 > x0 && (caret as f32) < x1,
            "{caret} {x0} {x1}"
        );
        assert_eq!(typed(&p.form, 12), format!("marble{}", "n".repeat(26)));
    }

    /// The prompts with no field are answered by a press on a button, or by Tab and Enter.
    #[test]
    fn the_offer_the_words_and_the_missing_desk_are_answered_by_their_buttons() {
        let presses = [
            (
                PlatformPrompt::RecoveryOffer,
                PROMPT_ACT_ID,
                PromptAnswer::Now,
            ),
            (
                PlatformPrompt::RecoveryOffer,
                PROMPT_DECLINE_ID,
                PromptAnswer::Later,
            ),
            (words(WORDS), PROMPT_ACT_ID, PromptAnswer::Seen),
            (PlatformPrompt::NoDesk, PROMPT_ACT_ID, PromptAnswer::Seen),
        ];
        for (prompt, id, answer) in presses {
            let mut p = laid_out(prompt.clone(), SIZE);
            let (x0, y0, x1, y1) = rect(&p, &format!("#{id}"));
            let pressed = p.press((x0 + x1) / 2.0, (y0 + y1) / 2.0, 0.0);
            assert_eq!(pressed, Some(Some(answer.clone())));
            assert_eq!(p.press(2.0, 2.0, 0.0), None, "the dim is not a button");

            assert_eq!(p.key(PromptKey::Enter), None, "nothing has the focus");
            p.key(if id == PROMPT_ACT_ID { BACK } else { TAB });
            assert_eq!(p.key(PromptKey::Enter), Some(Some(answer)));
        }
    }

    /// Every answer is of a kind its prompt takes, and Escape gives none at the front door: it takes
    /// down the cards about a host on this computer and those about another host, and goes back from
    /// where a host is and which.
    #[test]
    fn escape_answers_only_where_it_may_and_every_answer_is_one_the_prompt_takes() {
        for prompt in all() {
            assert!(asks(&prompt));
            let mut p = PromptLayer::new(1, prompt.clone());
            let about_a_host = matches!(
                prompt,
                PlatformPrompt::HomeNetwork
                    | PlatformPrompt::HostReady { .. }
                    | PlatformPrompt::HostStopped { .. }
                    | PlatformPrompt::ChangeHost { .. }
                    | PlatformPrompt::HostAt { .. }
                    | PlatformPrompt::HostDigits { .. }
                    | PlatformPrompt::HostGone { .. }
                    | PlatformPrompt::HostChanged { .. }
                    | PlatformPrompt::HostChangeStopped { .. }
            );
            let goes_back = matches!(
                prompt,
                PlatformPrompt::HostWhere | PlatformPrompt::WhichHost { .. }
            );
            let ends = p.key(PromptKey::Escape).is_some();
            assert_eq!(ends, about_a_host || goes_back, "{prompt:?}");
            for field in ["Ana", "one", "one"] {
                p.key(text(field));
                p.key(TAB);
            }
            for said in [Said::Decline, Said::Act] {
                if let Some(answer) = answer(&prompt, &p.form, said) {
                    assert!(prompt.takes(&answer), "{prompt:?} {answer:?}");
                }
            }
        }
    }

    /// A name and the words are text, whatever they hold.
    #[test]
    fn what_the_daemon_names_is_text() {
        let markup = "<b>\"x\"&y</b>";
        for page in [page(&unlock(markup)), page(&words(markup))] {
            assert!(!page.contains("<b>"), "{page}");
            assert!(page.contains("&lt;b&gt;&quot;x&quot;&amp;y&lt;/b&gt;"));
        }
        assert!(page(&unlock(" ")).contains(">Welcome back<"));
    }

    #[test]
    fn a_refusal_says_why_in_plain_words() {
        let welcome = |why| PlatformPrompt::Welcome { refused: Some(why) };
        let unlock = |why| PlatformPrompt::Unlock {
            name: "Ana".into(),
            refused: Some(why),
        };
        let wrong = |attempts_remaining| unlock(UnlockRefusal::Wrong { attempts_remaining });
        let waits = |seconds| unlock(UnlockRefusal::Wait { seconds });
        for (prompt, says) in [
            (welcome(WelcomeRefusal::WeakPassphrase), "too easy to guess"),
            (
                welcome(WelcomeRefusal::NameNotUsable),
                "name cannot be used",
            ),
            (welcome(WelcomeRefusal::Failed), "could not be made"),
            (
                wrong(Some(3)),
                "passphrase. You have 3 tries left before a short wait. Nothing is lost.<",
            ),
            (wrong(Some(1)), "You have 1 try left before"),
            (wrong(Some(0)), ">That is not your passphrase.<"),
            (wrong(None), ">That is not your passphrase.<"),
            (waits(0), "try again in 1 second. Your things are safe."),
            (waits(59), "in 59 seconds."),
            (waits(60), "in 1 minute."),
            (waits(61), "in 2 minutes."),
            (waits(3601), "in 61 minutes."),
            (unlock(UnlockRefusal::Failed), "could not open"),
        ] {
            assert!(page(&prompt).contains(says), "{says}");
        }
        assert!(!page(&WELCOME).contains("class=\"refused\""));
    }

    /// The words are drawn in their order, each with its number, inside the card.
    #[test]
    fn the_words_are_numbered_in_a_grid_inside_the_card() {
        let page = page(&words(WORDS));
        for (n, word) in [(1, "amber"), (13, "marble"), (24, "yellow")] {
            let drawn = format!("<span class=\"number\">{n}</span><span>{word}</span>");
            assert!(page.contains(&drawn), "{n} {word}");
        }
        assert_eq!(page.matches("class=\"word\"").count(), 24);
        let layer = laid_out(words(WORDS), SIZE);
        let (left, _, right, _) = rect(&layer, ".words");
        let (x0, y0, x1, _) = rect(&layer, ".word:nth-child(1)");
        let third = rect(&layer, ".word:nth-child(3)");
        let fourth = rect(&layer, ".word:nth-child(4)");
        assert!(x0 >= left && third.2 <= right + 0.5 && third.0 > x1);
        assert!(third.1 == y0 && fourth.1 > y0 && fourth.0 == x0);
    }

    /// The words print nowhere: not in what the channel queues, and not in an answer.
    #[test]
    fn the_words_are_not_printed() {
        let event = crate::KuidEvent::Prompt {
            id: 1,
            prompt: words(WORDS),
        };
        assert!(!format!("{event:?}").contains("amber"));
    }

    /// The words a person types print nowhere: not the key, not what the channel queues, not what
    /// is wrong with them, and not the answer.
    #[test]
    fn the_words_a_person_types_are_not_printed() {
        let asked = crate::KuidEvent::Prompt {
            id: 1,
            prompt: recover(WORDS, NOT_A_WORD),
        };
        let mut p = PromptLayer::new(1, recover("", None));
        let key = text("amber");
        let mut printed = format!("{asked:?} {key:?}");
        p.key(key);
        p.form.paste(&format!("amber {WORDS}"));
        printed += &format!("{:?}", p.form.words_wrong());
        p.form.paste(WORDS);
        printed += &format!("{:?}", p.key(PromptKey::Enter));
        assert!(printed.contains("TooMany") && printed.contains("Words("));
        assert!(
            !WORDS.split(' ').any(|word| printed.contains(word)),
            "{printed}"
        );
    }

    /// Every card is whole and centred in the window the front door opens, with the longest
    /// refusal and with a long name.
    #[test]
    fn every_card_fits_its_window() {
        let refused = PlatformPrompt::Welcome {
            refused: Some(WelcomeRefusal::Failed),
        };
        for prompt in all().into_iter().chain([refused, unlock(&"W".repeat(64))]) {
            let layer = laid_out(prompt.clone(), SIZE);
            let (x0, y0, x1, y1) = rect(&layer, ".card");
            let (w, h) = (SIZE.0 as f32, SIZE.1 as f32);
            assert!(y0 > 0.0 && y1 < h, "{prompt:?}: {y0} {y1}");
            assert!((x0 + x1 - w).abs() < 1.5 && (y0 + y1 - h).abs() < 1.5);
            let buttons = match prompt {
                PlatformPrompt::Working {
                    doing: Doing::SettingUpYourHost,
                } if FIREWALL.is_empty() => ".track",
                PlatformPrompt::Working { .. } => ".note",
                _ => ".acts",
            };
            for part in [".title", buttons] {
                let (a, b, c, d) = rect(&layer, part);
                assert!(a > x0 && b > y0 && c < x1 && d < y1, "{prompt:?}: {part}");
            }
        }
    }

    /// **No window is too small for a card**: each is whole, with its shadow's room round it, at
    /// the least size the window can be made.
    #[test]
    fn every_card_fits_the_smallest_window() {
        let refused = PlatformPrompt::Welcome {
            refused: Some(WelcomeRefusal::Failed),
        };
        let long = words(&["mushroom"; 24].join(" "));
        let typed = recover(&["mushroom"; 24].join(" "), NOT_A_WORD);
        for prompt in all().into_iter().chain([refused, long, typed]) {
            let layer = laid_out(prompt.clone(), crate::MIN_WINDOW);
            let (x0, y0, x1, y1) = rect(&layer, ".card");
            let (w, h) = (crate::MIN_WINDOW.0 as f32, crate::MIN_WINDOW.1 as f32);
            assert!(x0 >= 20.0 && x1 <= w - 20.0, "{prompt:?}: {x0} {x1}");
            assert!(y0 >= 20.0 && y1 <= h - 20.0, "{prompt:?}: {y0} {y1}");
        }
    }

    /// The control that shows a passphrase stays at the end of its field, whether the field is
    /// empty, has the focus or holds text.
    #[test]
    fn a_fields_control_stays_at_its_end() {
        let mut layer = PromptLayer::new(1, WELCOME);
        for key in [TAB, text("horse"), TAB] {
            layer.key(key);
            layer.lay_out(SIZE, 1.0, Theme::Light, Contrast::Standard, 0.0);
            for n in [PASSPHRASE, AGAIN] {
                let (_, _, well, _) = rect(&layer, &format!("#prompt-field-{n}"));
                let (_, _, show, _) = rect(&layer, &format!("#prompt-show-{n}"));
                assert!(
                    well - show > 0.0 && well - show < 20.0,
                    "{n}: {show} {well}"
                );
            }
        }
    }

    /// **Later is as good an answer as now**: its button is the other's size, and is not shut.
    #[test]
    fn later_is_a_button_like_the_other() {
        let offer = laid_out(PlatformPrompt::RecoveryOffer, SIZE);
        let size = |id| {
            let (x0, y0, x1, y1) = rect(&offer, &format!("#{id}"));
            (x1 - x0, y1 - y0)
        };
        assert_eq!(size(PROMPT_ACT_ID), size(PROMPT_DECLINE_ID));
        assert!(page(&PlatformPrompt::RecoveryOffer).contains("class=\"act later\""));
    }

    /// The button that puts the words away is not where the one that asked for them was, so a
    /// second click there does not put them away.
    #[test]
    fn a_second_click_on_show_them_now_leaves_the_words_up() {
        let offer = laid_out(PlatformPrompt::RecoveryOffer, SIZE);
        let (x0, y0, x1, y1) = rect(&offer, &format!("#{PROMPT_ACT_ID}"));
        let mut shown = laid_out(words(WORDS), SIZE);
        for (x, y) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
            assert_eq!(shown.press(x, y, 0.0), None);
        }
    }

    /// **A passphrase is typed with no input method**, and a name with one.
    #[test]
    fn only_the_name_is_typed_with_an_input_method() {
        let origin = kurbo::Point::ZERO;
        let mut layer = laid_out(WELCOME, SIZE);
        assert!(matches!(
            layer.ime(origin),
            PromptIme::On { field: NAME, .. }
        ));
        for _ in [PASSPHRASE, AGAIN] {
            layer.key(TAB);
            layer.lay_out(SIZE, 1.0, Theme::Light, Contrast::Standard, 0.0);
            assert_eq!(layer.ime(origin), PromptIme::Off);
        }
        let layer = laid_out(unlock("Ana"), SIZE);
        assert!(matches!(
            ime_requests(None, layer.ime(origin))[..],
            [winit::window::ImeRequest::Disable]
        ));
    }

    /// **Every word on a card is at least 4.5 to 1 with what is behind it**, in both themes and
    /// with more contrast asked for.
    #[test]
    fn a_cards_words_are_readable_in_every_appearance() {
        let luminance = |c: peniko::Color| {
            let [r, g, b, _] = c.components.map(|c| match c {
                c if c <= 0.04045 => c / 12.92,
                c => ((c + 0.055) / 1.055).powf(2.4),
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        for (appearance, tokens) in [
            ("light", crate::light_tokens(TOKENS_CSS)),
            ("dark", crate::root_tokens(TOKENS_CSS)),
            ("light, more", crate::more_tokens(TOKENS_CSS, Theme::Light)),
            ("dark, more", crate::more_tokens(TOKENS_CSS, Theme::Dark)),
        ] {
            let token = |name: &str| {
                let value = crate::resolve_token(&tokens, &format!("--door-{name}")).unwrap();
                luminance(crate::parse_color(&value).unwrap())
            };
            for (words, behind) in [
                ("text", "card"),
                ("text-quiet", "card"),
                ("danger", "card"),
                ("text", "field"),
                ("text-quiet", "field"),
                ("text", "tile"),
                ("text-quiet", "tile"),
                ("danger", "field"),
                ("primary", "card"),
                ("primary-text", "primary"),
                ("quiet-text", "quiet"),
                ("shut-text", "shut"),
            ] {
                let (a, b) = (token(words), token(behind));
                let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(ratio >= 4.5, "{appearance}: {words} on {behind}: {ratio}");
            }
        }
    }

    /// The card's ground is the token file's in each theme, in pixels, and the style names no
    /// colour of its own.
    #[test]
    fn a_card_is_drawn_in_the_colours_of_the_token_file() {
        for prompt in all() {
            let mut grounds = Vec::new();
            for theme in [Theme::Light, Theme::Dark] {
                let page = html(
                    &prompt,
                    &form(&prompt),
                    theme,
                    Contrast::Standard,
                    Motion::Reduced,
                );
                let style = page.split("</style>").next().unwrap();
                let style = style.split(TOKENS_CSS).nth(1).unwrap();
                assert!(!style.contains('#') && !style.contains("rgb"), "{style}");

                let (x0, y0, ..) = rect(&laid_out(prompt.clone(), SIZE), ".card");
                let buf = crate::through_blitz::render_at(&page, SIZE.0, SIZE.1);
                let at = ((y0 as u32 + 30) * SIZE.0 + x0 as u32 + 10) as usize * 4;
                let token = match theme {
                    Theme::Light => crate::light_tokens(TOKENS_CSS),
                    Theme::Dark => crate::root_tokens(TOKENS_CSS),
                };
                let token = crate::resolve_token(&token, "--door-card").unwrap();
                let token = crate::parse_color(&token).unwrap().to_rgba8();
                assert_eq!(buf[at..at + 4], [token.r, token.g, token.b, token.a]);
                grounds.push(token);
            }
            assert_ne!(grounds[0], grounds[1]);
        }
    }
}
