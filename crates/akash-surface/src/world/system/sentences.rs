//! The settings as sentences: in which order they stand, what each of them can be, and
//! what people call it. Nothing here knows the window.

use akash_proto::{
    Appearance, MotionPreference, ProviderId, ProviderStatus, Setting, SettingName, Settings,
};

use super::connect;

/// What can be changed, below its heading. Only a setting that does something has a
/// sentence, and the world has one set of colours so far.
pub const GROUPS: &[(&str, &[SettingName])] = &[
    (
        "What you see",
        &[
            SettingName::Appearance,
            SettingName::TextSize,
            SettingName::Motion,
        ],
    ),
    ("Code", &[SettingName::CodeSize, SettingName::WrapLines]),
    ("Agents", &[SettingName::Provider]),
];

pub fn all() -> impl Iterator<Item = SettingName> {
    GROUPS.iter().flat_map(|(_, names)| names.iter().copied())
}

/// What to call a setting that can't be changed here yet.
pub fn missing(name: SettingName) -> Option<&'static str> {
    match name {
        SettingName::Theme => Some("change the colours"),
        _ => None,
    }
}

/// Everything a setting can be, in the order in which it is offered.
pub fn choices(name: SettingName) -> Vec<Setting> {
    use {Appearance as A, MotionPreference as M, ProviderId as P};
    match name {
        SettingName::Appearance => [A::Light, A::Dark, A::Auto].map(Setting::Appearance).into(),
        SettingName::Theme => vec![Settings::default().get(name)],
        SettingName::Motion => [M::Full, M::Calm, M::Auto].map(Setting::Motion).into(),
        SettingName::Provider => [Some(P::Gpt), Some(P::Claude), Some(P::Copilot), None]
            .map(Setting::Provider)
            .into(),
        SettingName::TextSize => Settings::TEXT_SIZES.map(Setting::TextSize).collect(),
        SettingName::CodeSize => Settings::CODE_SIZES.map(Setting::CodeSize).collect(),
        SettingName::WrapLines => [true, false].map(Setting::WrapLines).into(),
    }
}

/// Those of them that can be chosen now. Of who may answer, that is who is connected, and
/// the way without a model. Who is chosen already is there too, connected or not.
pub fn offered(now: &Setting, providers: &[ProviderStatus]) -> Vec<Setting> {
    let is_there = |choice: &Setting| match choice {
        Setting::Provider(Some(id)) => choice == now || connect::model(providers, *id).is_some(),
        _ => true,
    };
    choices(now.name()).into_iter().filter(is_there).collect()
}

/// A number is turned up and down. Of everything else, all choices are there to press.
pub fn is_number(name: SettingName) -> bool {
    matches!(name, SettingName::TextSize | SettingName::CodeSize)
}

/// How far it goes: "Text size goes from 12 to 22."
pub fn range(name: SettingName) -> String {
    let choices = choices(name);
    let end = |choice: Option<&Setting>| choice.map(Setting::value).unwrap_or_default();
    let (least, most) = (end(choices.first()), end(choices.last()));
    let what = name.around().0.trim_end_matches(" is");
    format!("{what} goes from {least} to {most}.")
}

/// The next choice, or the one before. At its ends a setting stays what it is.
pub fn step(from: &Setting, by: isize) -> Setting {
    step_among(&choices(from.name()), from, by)
}

pub fn step_among(choices: &[Setting], from: &Setting, by: isize) -> Setting {
    let at = choices.iter().position(|choice| choice == from);
    let to = at.unwrap_or_default().saturating_add_signed(by);
    let to = choices.get(to).or(choices.last());
    to.unwrap_or(from).clone()
}

/// Whether it is no longer what AkashOS comes with.
pub fn is_changed(name: SettingName, settings: &Settings) -> bool {
    settings.get(name) != Settings::default().get(name)
}

/// The words that find it in the asking field.
pub fn called(name: SettingName) -> &'static str {
    match name {
        SettingName::Appearance => {
            "dark light mode theme night bright appearance colours colors look style"
        }
        SettingName::Theme => "",
        SettingName::TextSize => "text size font letters bigger smaller zoom scale",
        SettingName::Motion => "movement motion animations transitions calm",
        SettingName::CodeSize => "code size font text bigger smaller zoom",
        SettingName::Provider => "model provider ai answers gpt codex claude copilot",
        SettingName::WrapLines => "long lines word wrap wrapping break",
    }
}

/// Why the one who should answer can't.
pub fn silent(id: Option<ProviderId>, providers: &[ProviderStatus]) -> Option<String> {
    if connect::model(providers, id?).is_some() {
        return None;
    }
    let name = Setting::Provider(id).value();
    Some(format!(
        "Connect {name} first. Until then, AkashOS answers on this computer, without a model."
    ))
}

#[cfg(test)]
mod tests {
    use akash_proto::{ConnectMethod, ProviderState};

    use super::*;

    #[test]
    fn every_setting_has_a_sentence_or_says_that_it_cannot_be_changed_yet() {
        for name in SettingName::ALL {
            let shown = all().filter(|other| *other == name).count();
            assert_eq!(shown, usize::from(missing(name).is_none()), "{name:?}");
        }
    }

    #[test]
    fn what_a_setting_comes_as_is_one_of_its_choices_and_all_of_them_can_be_used() {
        for name in SettingName::ALL {
            let choices = choices(name);
            assert!(
                choices.contains(&Settings::default().get(name)),
                "{name:?} doesn't offer what it comes as"
            );
            assert!(choices.iter().all(Setting::usable), "{name:?}");
        }
    }

    #[test]
    fn only_who_is_connected_can_be_chosen_to_answer_besides_who_is_chosen_already() {
        let status = |id, state| ProviderStatus {
            id,
            label: String::new(),
            maker: String::new(),
            methods: Vec::new(),
            state,
        };
        let connected = ProviderState::Connected {
            model: "Example".into(),
            account: None,
            method: ConnectMethod::SignIn,
        };
        let all = [
            status(ProviderId::Copilot, connected),
            status(ProviderId::Gpt, ProviderState::Disconnected),
        ];
        let [copilot, claude, nobody] =
            [Some(ProviderId::Copilot), Some(ProviderId::Claude), None].map(Setting::Provider);
        for (now, choices) in [
            (&nobody, vec![copilot.clone(), nobody.clone()]),
            (
                &claude,
                vec![claude.clone(), copilot.clone(), nobody.clone()],
            ),
        ] {
            assert_eq!(offered(now, &all), choices, "{now:?}");
        }
        assert_eq!(offered(&nobody, &[]), std::slice::from_ref(&nobody));
        let light = Setting::Appearance(Appearance::Light);
        assert_eq!(offered(&light, &[]), choices(SettingName::Appearance));
    }

    #[test]
    fn a_step_goes_to_the_next_choice_and_stops_at_the_ends() {
        use Setting::{Motion, TextSize};
        for (from, by, to) in [
            (TextSize(15), 1, TextSize(16)),
            (TextSize(15), -1, TextSize(14)),
            (TextSize(22), 1, TextSize(22)),
            (TextSize(12), -1, TextSize(12)),
            (
                Motion(MotionPreference::Full),
                1,
                Motion(MotionPreference::Calm),
            ),
            (
                Motion(MotionPreference::Auto),
                1,
                Motion(MotionPreference::Auto),
            ),
            (
                Motion(MotionPreference::Full),
                -1,
                Motion(MotionPreference::Full),
            ),
        ] {
            assert_eq!(step(&from, by), to, "{by} from {from:?}");
        }
    }
}
