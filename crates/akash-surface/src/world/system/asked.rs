//! What the words in the asking field say about settings.
//!
//! `Enter` does what stands first. So words change a setting only when every single one of
//! them is about that: "Why is it so dark?" is a question, and changes nothing.

use akash_proto::{
    Appearance, Deed, MotionPreference, Offer, ProviderId, ProviderStatus, Setting, SettingName,
    Settings, WhyNot,
};

use super::{
    connect,
    sentences::{self, step},
};

#[derive(Debug, Clone, PartialEq)]
pub enum Meant {
    To(Setting),
    /// One sentence with its choices, or all of them.
    Show(Option<SettingName>),
    /// What the computer around AkashOS looks after.
    OutOfReach(&'static str),
}

/// Words that don't say what is meant.
const SMALL: &[&str] = &[
    "a",
    "akashos",
    "all",
    "an",
    "and",
    "be",
    "bit",
    "change",
    "everything",
    "give",
    "go",
    "have",
    "i",
    "id",
    "ill",
    "it",
    "its",
    "just",
    "let",
    "lets",
    "like",
    "little",
    "make",
    "me",
    "mode",
    "my",
    "now",
    "on",
    "please",
    "put",
    "set",
    "switch",
    "that",
    "the",
    "this",
    "to",
    "turn",
    "want",
    "would",
];
/// Who begins like this wants to know something.
pub const ASKING: &[&str] = &[
    "am", "are", "can", "could", "did", "do", "does", "has", "how", "is", "should", "was", "what",
    "whats", "when", "where", "which", "who", "why", "will",
];
const COMPUTER: &[&str] = &[
    "auto",
    "automatic",
    "automatically",
    "computer",
    "follow",
    "system",
];
const OFF: &[&str] = &["no", "off", "without"];

/// How many sentences are shown for words that only begin one.
const MOST: usize = 3;

/// `in_code` is whether someone was at code when they began to ask, and `last` the number
/// they changed last, which "more" goes on with.
pub fn asked(text: &str, now: &Settings, in_code: bool, last: Option<SettingName>) -> Vec<Meant> {
    let words = words(text);
    let said: Vec<&str> = words.iter().map(String::as_str).collect();
    // Who asks how to change something is shown where, and does it there.
    let (said, polite, only_shown) = match said.as_slice() {
        [] => return vec![Meant::Show(None)],
        ["what", "can", "i", "change" | "set", ..] => return vec![Meant::Show(None)],
        ["how" | "where", "do" | "can" | "could", "i", wish @ ..] | ["how", "to", wish @ ..] => {
            (wish, true, true)
        }
        ["where", "are" | "is", page @ ..] if is_page(page) => (page, true, true),
        ["can" | "could" | "would" | "will", "you", wish @ ..] => (wish, true, false),
        said => (said, false, false),
    };
    let asks = |first: &&str| ASKING.contains(first);
    if !polite && (text.contains('?') || said.first().is_some_and(asks)) {
        return Vec::new();
    }
    let mut meant = wishes(said, now, in_code, last);
    if only_shown {
        meant = meant
            .iter()
            .filter_map(Meant::name)
            .map(Meant::sentence)
            .collect();
    }
    if is_page(said) {
        meant.push(Meant::Show(None));
    }
    let named: Vec<_> = meant.iter().filter_map(Meant::name).collect();
    let begun = sentences::all().filter(|name| !named.contains(name) && begins(said, *name));
    meant.extend(begun.take(MOST).map(Meant::sentence));
    meant
}

/// The line that offers it.
pub fn offer(meant: Meant, now: &Settings, providers: &[ProviderStatus]) -> Offer {
    let (label, effect, deed) = match meant {
        // Once connected, they answer.
        Meant::To(Setting::Provider(Some(id))) if connect::model(providers, id).is_none() => {
            return connect::way(id);
        }
        Meant::To(to) => {
            let was = now.get(to.name());
            let effect = match &to {
                _ if to != was => match to {
                    Setting::Provider(_) => format!("{} answers now", was.value()),
                    _ => format!("It's {} now", was.value()),
                },
                _ if sentences::is_number(to.name()) && step(&to, 1) == to => {
                    "That's the largest".into()
                }
                _ if sentences::is_number(to.name()) && step(&to, -1) == to => {
                    "That's the smallest".into()
                }
                _ => "It already is so".into(),
            };
            (to.sentence(""), effect, Deed::Set { to, was })
        }
        Meant::Show(Some(name)) => {
            let choices = sentences::choices(name);
            let effect = match (choices.first(), choices.last()) {
                (Some(least), Some(most)) if sentences::is_number(name) => {
                    format!("Anything from {} to {}", least.value(), most.value())
                }
                _ => "Show the choices".into(),
            };
            let about = Some(name);
            let label = now.get(name).sentence("");
            (label, effect, Deed::ShowSettings { about })
        }
        Meant::Show(None) => (
            "Settings".into(),
            "What you see, code, agents and memory".into(),
            Deed::ShowSettings { about: None },
        ),
        Meant::OutOfReach(what) => (
            format!("Change the {what}"),
            "AkashOS can't. The computer around it looks after that".into(),
            Deed::NotPossible {
                what: format!("change the {what}"),
                why: WhyNot::OutOfReach,
            },
        ),
    };
    Offer {
        label,
        effect,
        way_back: true,
        deed,
    }
}

impl Meant {
    fn sentence(name: SettingName) -> Self {
        Self::Show(Some(name))
    }

    fn name(&self) -> Option<SettingName> {
        match self {
            Self::To(setting) => Some(setting.name()),
            Self::Show(name) => *name,
            Self::OutOfReach(_) => None,
        }
    }
}

/// In small letters, and "don't" as one word.
pub fn words(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace(['\'', '’'], "");
    text.split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

pub fn has(said: &[&str], words: &[&str]) -> bool {
    said.iter().any(|word| words.contains(word))
}

/// Whether nothing was said that isn't in one of these lists.
pub fn only(said: &[&str], known: &[&[&str]]) -> bool {
    said.iter()
        .all(|word| SMALL.contains(word) || known.iter().any(|words| words.contains(word)))
}

fn wishes(said: &[&str], now: &Settings, in_code: bool, last: Option<SettingName>) -> Vec<Meant> {
    if let Some(what) = out_of_reach(said) {
        return vec![Meant::OutOfReach(what)];
    }
    let to = appearance(said)
        .map(Setting::Appearance)
        .or_else(|| motion(said).map(Setting::Motion))
        .or_else(|| provider(said).map(Setting::Provider));
    match to {
        Some(to) => vec![Meant::To(to)],
        None => sizes(said, now, in_code, last),
    }
}

fn out_of_reach(said: &[&str]) -> Option<&'static str> {
    const AROUND: &[(&[&str], &str)] = &[
        (&["volume", "louder", "quieter"], "volume"),
        (&["brightness"], "brightness of the screen"),
        (&["wifi", "wi", "fi", "wlan"], "Wi-Fi"),
        (&["bluetooth"], "Bluetooth"),
        (&["resolution"], "resolution of the screen"),
    ];
    let (words, what) = AROUND.iter().find(|(words, _)| has(said, words))?;
    let turned = &["up", "down", "off", "higher", "lower", "screen", "sound"];
    only(said, &[words, turned]).then_some(what)
}

fn appearance(said: &[&str]) -> Option<Appearance> {
    const DARK: &[&str] = &["dark", "darker", "night"];
    const LIGHT: &[&str] = &["light", "lighter", "bright", "brighter", "day"];
    const KIND: &[&str] = &["appearance", "mode", "theme"];
    if !only(said, &[DARK, LIGHT, KIND, COMPUTER, OFF, &["or"]]) {
        return None;
    }
    let (dark, light, kind) = (has(said, DARK), has(said, LIGHT), has(said, KIND));
    if has(said, COMPUTER) {
        return (dark || light || kind).then_some(Appearance::Auto);
    }
    // A day or a night by itself is a time.
    if dark == light || (!kind && has(said, &["day", "night"])) {
        return None;
    }
    Some(match dark != has(said, OFF) {
        true => Appearance::Dark,
        false => Appearance::Light,
    })
}

fn motion(said: &[&str]) -> Option<MotionPreference> {
    const MOVING: &[&str] = &[
        "animation",
        "animations",
        "motion",
        "movement",
        "movements",
        "moving",
    ];
    const LESS: &[&str] = &["disable", "fewer", "less", "reduce", "reduced", "stop"];
    const CALM: &[&str] = &["calm", "calmer"];
    const FULL: &[&str] = &["full", "more"];
    if !only(said, &[MOVING, LESS, CALM, FULL, COMPUTER, OFF, &["or"]]) {
        return None;
    }
    let (moving, calm) = (has(said, MOVING), has(said, CALM));
    let less = has(said, LESS) || has(said, OFF);
    if has(said, COMPUTER) {
        return (moving || calm).then_some(MotionPreference::Auto);
    }
    match (moving, calm) {
        (_, true) if !has(said, OFF) => Some(MotionPreference::Calm),
        (true, false) if less => Some(MotionPreference::Calm),
        (true, false) if has(said, FULL) || said.contains(&"on") => Some(MotionPreference::Full),
        _ => None,
    }
}

/// A name by itself is no wish: "ask Claude" is a question to somebody.
fn provider(said: &[&str]) -> Option<Option<ProviderId>> {
    const NAMES: &[(&str, ProviderId)] = &[
        ("chatgpt", ProviderId::Gpt),
        ("codex", ProviderId::Gpt),
        ("gpt", ProviderId::Gpt),
        ("claude", ProviderId::Claude),
        ("copilot", ProviderId::Copilot),
    ];
    const ANSWER: &[&str] = &["answer", "answers", "use", "using"];
    let named = |word: &&str| NAMES.iter().find(|(name, _)| name == word);
    let mut ids: Vec<_> = said.iter().filter_map(named).map(|(_, id)| *id).collect();
    ids.dedup();
    let known = |word: &&str| {
        named(word).is_some() || only(&[*word], &[ANSWER, OFF, &["github", "model", "work"]])
    };
    if !said.iter().all(known) {
        return None;
    }
    let to = said.contains(&"to") && has(said, &["change", "switch"]);
    match ids.as_slice() {
        [id] if !has(said, OFF) && (to || has(said, ANSWER)) => Some(Some(*id)),
        [] if said.contains(&"model") && has(said, OFF) => Some(None),
        _ => None,
    }
}

fn sizes(said: &[&str], now: &Settings, in_code: bool, last: Option<SettingName>) -> Vec<Meant> {
    const TEXT: &[&str] = &["font", "fonts", "letters", "text"];
    const SIZE: &[&str] = &["size", "sizes"];
    const LARGER: &[&str] = &["bigger", "larger"];
    const SMALLER: &[&str] = &["smaller", "tinier"];
    // These say nothing about size by themselves.
    const UP: &[&str] = &["increase", "raise", "up"];
    const DOWN: &[&str] = &["decrease", "down", "lower", "reduce", "shrink"];
    const ON: &[&str] = &["even", "less", "more", "still"];
    const ZOOM: &[&str] = &["in", "out", "zoom"];
    let number = |word: &str| {
        let digits = word.strip_suffix("px").or(word.strip_suffix("pt"));
        digits.unwrap_or(word).parse::<u16>().ok()
    };
    let lists = [TEXT, SIZE, LARGER, SMALLER, UP, DOWN, ON, ZOOM, &["code"]];
    if !said
        .iter()
        .all(|word| number(word).is_some() || only(&[*word], &lists))
    {
        return Vec::new();
    }
    let (text, code) = (has(said, TEXT), said.contains(&"code"));
    let named = text || code || has(said, SIZE);
    let zoom = |to| said.contains(&"zoom") && said.contains(&to);
    let larger = has(said, LARGER) || zoom("in") || (named && has(said, UP));
    let smaller = has(said, SMALLER) || zoom("out") || (named && has(said, DOWN));
    let by = isize::from(larger) - isize::from(smaller);
    let to = |name: SettingName, by| Meant::To(step(&now.get(name), by));
    let numbers: Vec<_> = said.iter().filter_map(|word| number(word)).collect();

    if let Some(last) = last
        && !named
        && numbers.is_empty()
        && has(said, ON)
    {
        let on = isize::from(said.contains(&"more")) - isize::from(said.contains(&"less"));
        return match if by == 0 { on } else { by } {
            0 => Vec::new(),
            by => vec![to(last, by)],
        };
    }
    let both = match (text, code) {
        (true, false) => &[SettingName::TextSize][..],
        (false, true) => &[SettingName::CodeSize],
        (false, false) if !in_code => &[SettingName::TextSize, SettingName::CodeSize],
        _ => &[SettingName::CodeSize, SettingName::TextSize],
    };
    let meant = |name: SettingName| match numbers.as_slice() {
        [size] if named => {
            let size = u8::try_from(*size).ok().map(|size| match name {
                SettingName::CodeSize => Setting::CodeSize(size),
                _ => Setting::TextSize(size),
            });
            // Out of its range, so it can't be that. The sentence shows how far it goes.
            let to = size.filter(Setting::usable).map(Meant::To);
            Some(to.unwrap_or(Meant::Show(Some(name))))
        }
        [] if by != 0 => Some(to(name, by)),
        _ => None,
    };
    both.iter().filter_map(|name| meant(*name)).collect()
}

/// Whether they are the first letters of "Settings", or of another word for them.
fn is_page(said: &[&str]) -> bool {
    let around = ["all", "my", "open", "show", "the"];
    let mut names = said
        .iter()
        .filter(|word| !around.contains(*word))
        .peekable();
    names.peek().is_some()
        && names.all(|word| {
            ["settings", "preferences", "options"]
                .iter()
                .any(|name| name.starts_with(word))
        })
}

/// Whether each word begins one that people use for this setting.
fn begins(said: &[&str], name: SettingName) -> bool {
    let small = |word: &&&str| !SMALL.contains(*word);
    let telling: Vec<_> = said.iter().filter(small).collect();
    let telling = match telling.is_empty() {
        true => said.iter().collect(),
        false => telling,
    };
    let letters: usize = telling.iter().map(|word| word.chars().count()).sum();
    letters > 1
        && telling.iter().all(|word| {
            sentences::called(name)
                .split(' ')
                .any(|known| known.starts_with(**word))
        })
}

#[cfg(test)]
mod tests {
    use SettingName as Name;
    use akash_proto::ProviderState;

    use super::*;

    fn dark() -> Meant {
        Meant::To(Setting::Appearance(Appearance::Dark))
    }

    fn light() -> Meant {
        Meant::To(Setting::Appearance(Appearance::Light))
    }

    fn moves(motion: MotionPreference) -> Meant {
        Meant::To(Setting::Motion(motion))
    }

    fn answers(id: ProviderId) -> Meant {
        Meant::To(Setting::Provider(Some(id)))
    }

    fn text(size: u8) -> Meant {
        Meant::To(Setting::TextSize(size))
    }

    fn code(size: u8) -> Meant {
        Meant::To(Setting::CodeSize(size))
    }

    /// What was understood as a change, at the desk and with nothing changed before.
    fn changes(said: &str) -> Vec<Meant> {
        let mut meant = asked(said, &Settings::default(), false, None);
        meant.retain(|meant| matches!(meant, Meant::To(_)));
        meant
    }

    #[test]
    fn a_wish_for_a_setting_is_understood() {
        use MotionPreference::{Auto, Calm, Full};
        for (said, meant) in [
            ("dark", vec![dark()]),
            ("Dark mode, please", vec![dark()]),
            ("Make it dark", vec![dark()]),
            ("can you make it darker?", vec![dark()]),
            ("I'd like a dark theme", vec![dark()]),
            ("night mode", vec![dark()]),
            ("turn off dark mode", vec![light()]),
            ("light", vec![light()]),
            ("switch to light mode", vec![light()]),
            (
                "light or dark like my computer",
                vec![Meant::To(Setting::Appearance(Appearance::Auto))],
            ),
            ("calm", vec![moves(Calm)]),
            ("less movement", vec![moves(Calm)]),
            ("turn animations off", vec![moves(Calm)]),
            ("animations on", vec![moves(Full)]),
            ("full motion", vec![moves(Full)]),
            ("motion like my computer", vec![moves(Auto)]),
            ("use Claude", vec![answers(ProviderId::Claude)]),
            (
                "switch to GitHub Copilot",
                vec![answers(ProviderId::Copilot)],
            ),
            ("let codex answer", vec![answers(ProviderId::Gpt)]),
            (
                "work without a model",
                vec![Meant::To(Setting::Provider(None))],
            ),
            ("bigger", vec![text(16), code(16)]),
            ("make everything a bit smaller", vec![text(14), code(14)]),
            ("text bigger", vec![text(16)]),
            ("increase the code size", vec![code(16)]),
            ("the font in code smaller", vec![code(14), text(14)]),
            ("text size 18", vec![text(18)]),
            ("set the code to 13px", vec![code(13)]),
            ("zoom in", vec![text(16), code(16)]),
        ] {
            assert_eq!(changes(said), meant, "{said:?}");
        }
    }

    #[test]
    fn a_question_or_a_sentence_about_something_else_changes_nothing() {
        for said in [
            "why is it so dark?",
            "is it dark",
            "what makes the text bigger",
            "how do I make the text bigger",
            "dark matter",
            "make the header dark",
            "make the button in the header bigger",
            "make it light and dark",
            "the text is too small",
            "day",
            "last night",
            "stop",
            "stop the server",
            "go up",
            "reduce the load time",
            "increase",
            "17",
            "more",
            "claude",
            "ask claude",
            "use claude to fix the tests",
            "change the claude file",
            "model",
            "no",
        ] {
            assert_eq!(changes(said), [], "{said:?}");
        }
    }

    #[test]
    fn at_code_its_size_comes_first_and_more_goes_on_with_the_last_number() {
        let now = Settings::default();
        assert_eq!(asked("bigger", &now, true, None), [code(16), text(16)]);
        assert_eq!(asked("more", &now, false, Some(Name::CodeSize)), [code(16)]);
        assert_eq!(
            asked("a bit less", &now, true, Some(Name::TextSize)),
            [text(14)]
        );
        assert_eq!(
            asked("even bigger", &now, false, Some(Name::CodeSize)),
            [code(16)]
        );
    }

    #[test]
    fn words_that_only_begin_a_sentence_show_it() {
        let shown = |said| asked(said, &Settings::default(), false, None);
        let show = |name| Meant::Show(Some(name));
        assert_eq!(shown(""), [Meant::Show(None)]);
        assert_eq!(shown("sett"), [Meant::Show(None)]);
        assert_eq!(shown("my settings"), [Meant::Show(None)]);
        assert_eq!(shown("what can I change here?"), [Meant::Show(None)]);
        assert_eq!(shown("make it da"), [show(Name::Appearance)]);
        assert_eq!(
            shown("mode"),
            [show(Name::Appearance), show(Name::Provider)]
        );
        assert_eq!(
            shown("font size"),
            [show(Name::TextSize), show(Name::CodeSize)]
        );
        assert_eq!(shown("claude"), [show(Name::Provider)]);
        assert_eq!(shown("long lines"), [show(Name::WrapLines)]);
        // Light and dark are the only colours there are.
        assert_eq!(shown("change the colours"), [show(Name::Appearance)]);
        assert_eq!(shown("text size 40"), [show(Name::TextSize)]);
        assert_eq!(
            shown("How do I change the text size?"),
            [show(Name::TextSize), show(Name::CodeSize)]
        );
        assert_eq!(shown("how to make it dark"), [show(Name::Appearance)]);
        assert_eq!(shown("where are the settings"), [Meant::Show(None)]);
        assert_eq!(shown("where is the code"), []);
        assert_eq!(shown("d"), []);
        assert_eq!(shown("terminal"), []);
        // What is offered as a change isn't there a second time.
        assert_eq!(shown("dark"), [dark()]);
    }

    #[test]
    fn a_line_says_what_is_now_before_anything_is_changed() {
        let now = Settings {
            text_size: 22,
            ..Settings::default()
        };
        let claude = ProviderStatus {
            id: ProviderId::Claude,
            label: "Claude".into(),
            maker: "Anthropic".into(),
            methods: Vec::new(),
            state: ProviderState::Disconnected,
        };
        let line = |said: &str| {
            let meant = asked(said, &now, false, None).remove(0);
            let offer = offer(meant, &now, std::slice::from_ref(&claude));
            (offer.label, offer.effect)
        };
        for (said, label, effect) in [
            (
                "dark",
                "AkashOS is dark",
                "It's light or dark like your computer now",
            ),
            ("code size 13", "Code size is 13", "It's 15 now"),
            ("code size 15", "Code size is 15", "It already is so"),
            ("text bigger", "Text size is 22", "That's the largest"),
            ("text size", "Text size is 22", "Anything from 12 to 22"),
            ("use claude", "Connect Claude", "Choose how to sign in."),
            (
                "no model",
                "AkashOS without a model answers what you ask",
                "It already is so",
            ),
            (
                "turn the volume up",
                "Change the volume",
                "AkashOS can't. The computer around it looks after that",
            ),
            (
                "settings",
                "Settings",
                "What you see, code, agents and memory",
            ),
        ] {
            assert_eq!(line(said), (label.into(), effect.into()), "{said:?}");
        }
    }
}
