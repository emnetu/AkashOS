//! One setting at a time, and the sentence each of them is.
//!
//! The list of settings, the line that says what was done, the history and the asking field
//! all say the same about a setting, because all of them take the words from here.

use serde::{Deserialize, Serialize};

use crate::{
    Appearance, MotionPreference, ProviderId, RecordedSetting, Setting, SettingName, Settings,
};

/// `POST /api/setting`. All other settings stay as they are, also those that another window
/// has changed since. The answer is the [`PastChange`](crate::PastChange), or `null` when
/// nothing is different or the setting has no history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangeSetting {
    pub to: Setting,
    /// The number of the change this one goes on with, for as long as someone tries one
    /// value after the other. The two become one change, and none at all once the setting
    /// is back where it started. If anything else happened in between, they stay two.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continues: Option<u64>,
}

impl SettingName {
    pub const ALL: [Self; 7] = [
        Self::Appearance,
        Self::Theme,
        Self::Motion,
        Self::Provider,
        Self::TextSize,
        Self::CodeSize,
        Self::WrapLines,
    ];

    /// What its sentence says before the value and after it.
    pub fn around(self) -> (&'static str, &'static str) {
        match self {
            Self::Appearance => ("AkashOS is", ""),
            Self::Theme => ("The colours are", ""),
            Self::Motion => ("Movement is", ""),
            Self::Provider => ("", "answers what you ask"),
            Self::TextSize => ("Text size is", ""),
            Self::CodeSize => ("Code size is", ""),
            Self::WrapLines => ("Long lines", ""),
        }
    }

    /// `None` for who answers, which no undo changes.
    pub fn recorded(self) -> Option<RecordedSetting> {
        match self {
            Self::Appearance => Some(RecordedSetting::Appearance),
            Self::Theme => Some(RecordedSetting::Theme),
            Self::Motion => Some(RecordedSetting::Motion),
            Self::Provider => None,
            Self::TextSize => Some(RecordedSetting::TextSize),
            Self::CodeSize => Some(RecordedSetting::CodeSize),
            Self::WrapLines => Some(RecordedSetting::WrapLines),
        }
    }
}

impl Setting {
    pub fn name(&self) -> SettingName {
        match self {
            Self::Appearance(_) => SettingName::Appearance,
            Self::Theme(_) => SettingName::Theme,
            Self::Motion(_) => SettingName::Motion,
            Self::Provider(_) => SettingName::Provider,
            Self::TextSize(_) => SettingName::TextSize,
            Self::CodeSize(_) => SettingName::CodeSize,
            Self::WrapLines(_) => SettingName::WrapLines,
        }
    }

    /// The value as its sentence says it: "dark", "15", "run on".
    pub fn value(&self) -> String {
        match self {
            Self::Appearance(Appearance::Light) => "light",
            Self::Appearance(Appearance::Dark) => "dark",
            Self::Appearance(Appearance::Auto) => "light or dark like your computer",
            Self::Theme(id) => return first(id, |letter| letter.to_uppercase().collect()),
            Self::Motion(MotionPreference::Full) => "full",
            Self::Motion(MotionPreference::Calm) => "calm",
            Self::Motion(MotionPreference::Auto) => "full or calm like your computer",
            Self::Provider(Some(ProviderId::Claude)) => "Claude",
            Self::Provider(Some(ProviderId::Gpt)) => "GPT",
            Self::Provider(Some(ProviderId::Copilot)) => "Copilot",
            Self::Provider(None) => "AkashOS without a model",
            Self::TextSize(size) | Self::CodeSize(size) => return size.to_string(),
            Self::WrapLines(true) => "wrap",
            Self::WrapLines(false) => "run on",
        }
        .into()
    }

    /// "AkashOS is dark", without a full stop. "now" and "already" go where they belong:
    /// "Long lines now run on".
    pub fn sentence(&self, adverb: &str) -> String {
        let (before, after) = self.name().around();
        let value = self.value();
        let words = match before {
            "" => [value.as_str(), adverb, after],
            _ => [before, adverb, value.as_str()],
        };
        let words = words.into_iter().filter(|words| !words.is_empty());
        words.collect::<Vec<_>>().join(" ")
    }

    /// What to say once it was changed: "AkashOS is now dark", and for a number, which says
    /// little by itself, "Text size is now 17. It was 15".
    pub fn changed_from(&self, was: &Self) -> String {
        let now = self.sentence("now");
        match self {
            Self::TextSize(_) | Self::CodeSize(_) => format!("{now}. It was {}", was.value()),
            _ => now,
        }
    }

    /// What to say once it is what it was before: "As before: text size is 15".
    pub fn as_before(&self) -> String {
        format!("As before: {}", inside(&self.sentence("")))
    }

    /// Whether the window can still be used with it.
    pub fn usable(&self) -> bool {
        let mut settings = Settings::default();
        settings.set(self.clone());
        settings.usable()
    }
}

impl Settings {
    pub fn get(&self, name: SettingName) -> Setting {
        match name {
            SettingName::Appearance => Setting::Appearance(self.appearance),
            SettingName::Theme => Setting::Theme(self.theme.clone()),
            SettingName::Motion => Setting::Motion(self.motion),
            SettingName::Provider => Setting::Provider(self.provider),
            SettingName::TextSize => Setting::TextSize(self.text_size),
            SettingName::CodeSize => Setting::CodeSize(self.code_size),
            SettingName::WrapLines => Setting::WrapLines(self.wrap_lines),
        }
    }

    pub fn set(&mut self, to: Setting) {
        match to {
            Setting::Appearance(appearance) => self.appearance = appearance,
            Setting::Theme(theme) => self.theme = theme,
            Setting::Motion(motion) => self.motion = motion,
            Setting::Provider(provider) => self.provider = provider,
            Setting::TextSize(size) => self.text_size = size,
            Setting::CodeSize(size) => self.code_size = size,
            Setting::WrapLines(wrap) => self.wrap_lines = wrap,
        }
    }
}

/// A sentence as it reads after a colon: "Before that: deleted Lease draft".
pub fn inside(sentence: &str) -> String {
    let names = ["AkashOS", "Claude", "Copilot", "GPT"];
    if names.iter().any(|name| sentence.starts_with(name)) {
        return sentence.into();
    }
    first(sentence, |letter| letter.to_lowercase().collect())
}

fn first(text: &str, change: impl FnOnce(char) -> String) -> String {
    let mut letters = text.chars();
    let letter = letters.next().map(change).unwrap_or_default();
    letter + letters.as_str()
}
