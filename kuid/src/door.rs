// SPDX-License-Identifier: AGPL-3.0-or-later
//! **The front door**: what a person meets in Kotton's window before their desk.
//!
//! The daemon asks one question at a time, and this is what each one is here: the fields it
//! has, the answer it takes, and the card it is drawn on. The dim behind it, the keys and the
//! presses are the prompt layer's, as for any prompt (`main.rs`).
//!
//! None of the five is declined. A person answers one with its button, and Escape does nothing.

use kotton_wire::{PlatformPrompt, PromptAnswer, UnlockRefusal, WelcomeRefusal};

use crate::field::{
    Field, Focus, Form, Said, FIELD_MAX, FIELD_STYLE, PROMPT_ACT_ID, PROMPT_DECLINE_ID,
};
use crate::{escaped, Contrast, Theme, TOKENS_CSS};

/// The fields of [`PlatformPrompt::Welcome`], in the order they are drawn.
const NAME: usize = 0;
const PASSPHRASE: usize = 1;
const AGAIN: usize = 2;

/// Whether `prompt` is one of the front door's.
pub(crate) fn asks(prompt: &PlatformPrompt) -> bool {
    match prompt {
        PlatformPrompt::Welcome { .. }
        | PlatformPrompt::Unlock { .. }
        | PlatformPrompt::RecoveryOffer
        | PlatformPrompt::RecoveryWords { .. }
        | PlatformPrompt::NoDesk => true,
        PlatformPrompt::DropTenant { .. } | PlatformPrompt::RemoveOperator { .. } => false,
    }
}

/// The fields and the buttons `prompt` has.
pub(crate) fn form(prompt: &PlatformPrompt) -> Form {
    match prompt {
        PlatformPrompt::Welcome { .. } => Form::new(vec![
            Field::plain("Your name", "", FIELD_MAX),
            Field::masked("Passphrase", FIELD_MAX),
            Field::masked("Passphrase again", FIELD_MAX),
        ])
        .only_acts(),
        PlatformPrompt::Unlock { .. } => {
            Form::new(vec![Field::masked("Passphrase", FIELD_MAX)]).only_acts()
        }
        PlatformPrompt::RecoveryOffer => Form::new(Vec::new()),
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
        _ => true,
    }
}

/// What a key or a press answers `prompt` with, if it answers it.
pub(crate) fn answer(prompt: &PlatformPrompt, form: &Form, said: Said) -> Option<PromptAnswer> {
    let secret = |n: usize| form.field(n).map(|f| f.value().secret());
    match (prompt, said) {
        (PlatformPrompt::RecoveryOffer, Said::Decline) => Some(PromptAnswer::Later),
        (_, Said::Act) if ready(prompt, form) => match prompt {
            PlatformPrompt::Welcome { .. } => Some(PromptAnswer::NewIdentity {
                name: typed(form, NAME).trim().to_owned(),
                passphrase: secret(PASSPHRASE)?,
            }),
            PlatformPrompt::Unlock { .. } => secret(0).map(PromptAnswer::Typed),
            PlatformPrompt::RecoveryOffer => Some(PromptAnswer::Now),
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

/// Why the last answer was not taken.
fn refusal(prompt: &PlatformPrompt) -> Option<String> {
    match prompt {
        PlatformPrompt::Welcome { refused } => refused.map(|why| {
            match why {
                WelcomeRefusal::WeakPassphrase => {
                    "That passphrase is too easy to guess. Choose a longer one."
                }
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
        _ => None,
    }
}

/// What a card says, as markup.
struct Card {
    title: String,
    /// A paragraph each.
    lede: &'static [&'static str],
    /// Drawn under the fields.
    note: &'static str,
    /// Drawn between the text and the buttons. What is zeroed of it is said where it is built.
    words: String,
    act: &'static str,
}

fn card(prompt: &PlatformPrompt, form: &Form) -> Card {
    let plain = |title: &str, lede, act| Card {
        title: title.to_owned(),
        lede,
        note: "",
        words: String::new(),
        act,
    };
    match prompt {
        PlatformPrompt::Welcome { .. } => {
            let chars = |n| typed(form, n).chars().count();
            let differ = typed(form, AGAIN) != typed(form, PASSPHRASE);
            Card {
                // Not while the second is still being typed toward the first.
                note: if differ && chars(AGAIN) > 0 && chars(AGAIN) >= chars(PASSPHRASE) {
                    "The two passphrases are not the same."
                } else {
                    "Only you can open this. If you forget it, your recovery words are the way back."
                },
                ..plain(
                    "Welcome to Kotton",
                    &["Make your identity. It lives on this computer and belongs to you."],
                    "Continue",
                )
            }
        }
        PlatformPrompt::Unlock { name, .. } => {
            let name = escaped(name.trim());
            let title = if name.is_empty() {
                "Welcome back".to_owned()
            } else {
                format!("Welcome back, {name}")
            };
            plain(&title, &[], "Unlock")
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
        _ => plain(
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
) -> String {
    let Card {
        title,
        lede,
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
    let later = if matches!(prompt, PlatformPrompt::RecoveryOffer) {
        format!(
            "<div class=\"act later{}\" id=\"{PROMPT_DECLINE_ID}\" role=\"button\">Later</div>",
            ring(Focus::Decline)
        )
    } else {
        String::new()
    };
    let shut = !ready(prompt, form);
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
           line-height: var(--leading-callout); color: var(--color-text-secondary); }}\n\
         .refused {{ font-size: var(--text-callout); line-height: var(--leading-callout);\n\
           color: var(--door-danger); }}\n\
         .note {{ font-size: var(--text-footnote); line-height: var(--leading-footnote);\n\
           color: var(--color-text-secondary); }}\n\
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
         .word {{ display: flex; gap: var(--space-2); padding: var(--space-2);\n\
           border-radius: var(--radius-sm); background: var(--door-tile);\n\
           font-size: var(--text-callout); }}\n\
         .number {{ width: var(--space-5); text-align: right; color: var(--door-text-quiet); }}\n\
         .acts {{ display: flex; gap: var(--space-3); }}\n\
         .act {{ flex: 1; display: flex; align-items: center; justify-content: center;\n\
           min-height: var(--space-10); border-radius: var(--btn-radius);\n\
           font-size: var(--text-callout); font-weight: var(--weight-medium); }}\n\
         .go {{ background: var(--door-primary); color: var(--door-primary-text); }}\n\
         .later {{ background: var(--door-quiet); color: var(--door-quiet-text); }}\n\
         .shut {{ background: var(--door-shut); color: var(--door-shut-text); }}\n\
         .focused {{ box-shadow: var(--door-focus); }}\n\
         </style></head><body>\n\
         <div class=\"card\" role=\"dialog\" aria-label=\"{title}\">\
         <div><div class=\"title\" role=\"heading\">{title}</div>{lede}</div>\
         {refused}{fields}{note}{words}\
         <div class=\"acts\">{later}\
         <div class=\"act go{shut}{on_act}\" id=\"{PROMPT_ACT_ID}\" role=\"button\" aria-disabled=\"{disabled}\">{act}</div>\
         </div></div>\n\
         </body></html>",
        theme = theme.attr(),
        contrast = contrast.attr(),
        lede = lede.iter().map(|p| part("lede", p)).collect::<String>(),
        refused = part("refused", &refusal(prompt).unwrap_or_default()),
        fields = form.html(),
        note = part("note", note),
        words = part("words", &words),
        shut = if shut { " shut" } else { "" },
        disabled = shut,
        on_act = ring(Focus::Act),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::PromptKey;
    use crate::{ime_requests, PromptIme, PromptLayer};
    use kotton_wire::ipc::SecretText;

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

    const WELCOME: PlatformPrompt = PlatformPrompt::Welcome { refused: None };

    fn all() -> [PlatformPrompt; 5] {
        [
            WELCOME,
            unlock("Ana"),
            PlatformPrompt::RecoveryOffer,
            words(WORDS),
            PlatformPrompt::NoDesk,
        ]
    }

    fn text(t: &str) -> PromptKey {
        PromptKey::Text(t.into())
    }

    const TAB: PromptKey = PromptKey::Tab { back: false };
    const BACK: PromptKey = PromptKey::Tab { back: true };

    fn page(prompt: &PlatformPrompt) -> String {
        html(prompt, &form(prompt), Theme::Light, Contrast::Standard)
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
        assert!(html(&p.prompt, &p.form, Theme::Light, Contrast::Standard)
            .contains("The two passphrases are not the same."));
        assert_eq!(p.key(PromptKey::Enter), None, "they are not the same");
        p.key(PromptKey::Backspace);
        p.key(text("e"));
        assert_eq!(p.key(PromptKey::Enter), None, "a space is not a name");
        p.key(BACK);
        p.key(BACK);
        p.key(text("Ana "));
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

    /// Every answer is of a kind its prompt takes, and Escape gives none.
    #[test]
    fn escape_answers_nothing_and_every_answer_is_one_the_prompt_takes() {
        for prompt in all() {
            assert!(asks(&prompt));
            let mut p = PromptLayer::new(1, prompt.clone());
            assert_eq!(p.key(PromptKey::Escape), None, "{prompt:?}");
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
            for part in [".title", ".acts"] {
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
        for prompt in all().into_iter().chain([refused, long]) {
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
                let page = html(&prompt, &form(&prompt), theme, Contrast::Standard);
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
