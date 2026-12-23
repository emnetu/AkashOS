use akash_proto::*;
use serde_json::{from_value, json, to_value};

#[test]
fn every_setting_is_one_sentence() {
    use Setting::*;
    let sentences = [
        (
            Appearance(akash_proto::Appearance::Auto),
            "AkashOS is now light or dark like your computer",
        ),
        (
            Appearance(akash_proto::Appearance::Light),
            "AkashOS is now light",
        ),
        (Theme("akasha".into()), "The colours are now Akasha"),
        (
            Motion(MotionPreference::Auto),
            "Movement is now full or calm like your computer",
        ),
        (Motion(MotionPreference::Full), "Movement is now full"),
        (
            Provider(Some(ProviderId::Copilot)),
            "Copilot now answers what you ask",
        ),
        (
            Provider(None),
            "AkashOS without a model now answers what you ask",
        ),
        (TextSize(16), "Text size is now 16"),
        (CodeSize(14), "Code size is now 14"),
        (WrapLines(true), "Long lines now wrap"),
        (WrapLines(false), "Long lines now run on"),
    ];
    for (setting, sentence) in sentences {
        assert_eq!(setting.sentence("now"), sentence);
        assert_eq!(setting.sentence(""), sentence.replacen(" now", "", 1));
    }
}

#[test]
fn a_setting_is_found_by_its_name_and_changes_nothing_else() {
    let other = Settings {
        onboarded: true,
        name: Some("Mika".into()),
        appearance: Appearance::Dark,
        theme: "moss".into(),
        motion: MotionPreference::Calm,
        text_size: 18,
        code_size: 16,
        wrap_lines: false,
        provider: Some(ProviderId::Claude),
        chatgpt_plan_seen: true,
    };
    let mut settings = Settings::default();
    for (n, name) in SettingName::ALL.into_iter().enumerate() {
        let to = other.get(name);
        assert_eq!(to.name(), name);
        settings.set(to.clone());
        assert_eq!(settings.get(name), to);
        for later in &SettingName::ALL[n + 1..] {
            assert_eq!(settings.get(*later), Settings::default().get(*later));
        }
    }
    let expected = Settings {
        onboarded: false,
        name: None,
        chatgpt_plan_seen: false,
        ..other
    };
    assert_eq!(settings, expected);
}

#[test]
fn a_changed_setting_has_no_room_for_anything_else() {
    let change = ChangeSetting {
        to: Setting::TextSize(16),
        continues: Some(7),
    };
    let sent = json!({ "to": { "setting": "text_size", "value": 16 }, "continues": 7 });
    assert_eq!(to_value(&change).unwrap(), sent);
    assert_eq!(from_value::<ChangeSetting>(sent).unwrap(), change);
    for wrong in [
        json!({ "to": { "setting": "name", "value": "Mika" } }),
        json!({ "to": { "setting": "text_size", "value": "large" } }),
        json!({ "to": { "setting": "text_size", "value": 16 }, "by": "agent" }),
    ] {
        assert!(
            from_value::<ChangeSetting>(wrong.clone()).is_err(),
            "{wrong}"
        );
    }
}

#[test]
fn a_sentence_after_a_colon_starts_small_unless_it_starts_with_a_name() {
    assert_eq!(inside("Deleted Lease draft"), "deleted Lease draft");
    assert_eq!(inside("AkashOS is dark"), "AkashOS is dark");
    assert_eq!(inside(""), "");
}
