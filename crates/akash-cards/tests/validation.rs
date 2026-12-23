use akash_cards::{check_plan, check_view};
use akash_proto::*;

fn plan() -> ViewPlan {
    ViewPlan {
        title: "Reading".into(),
        summary: None,
        layout: Layout::Focus,
        cards: vec![CardPlan {
            kind: CardKind::Note,
            variant: Some("page".into()),
            emphasis: Emphasis::Hero,
            title: None,
            note: None,
            items: vec!["note-one".into()],
            window_days: None,
            window_ended_days_ago: None,
            drill: Some(DrillTarget::Item {
                id: "note-one".into(),
            }),
        }],
        followups: vec!["More notes".into()],
    }
}

#[test]
fn checks_variants_counts_and_target_membership_before_lookup() {
    let mut p = plan();
    assert!(check_plan(&p).is_ok());
    p.cards[0].variant = Some("letter".into());
    assert_eq!(check_plan(&p).unwrap_err()[0].at, "cards[0].variant");
    p.cards[0].variant = Some("page".into());
    p.cards[0].items.push("note-two".into());
    assert_eq!(check_plan(&p).unwrap_err()[0].at, "cards[0].items");
    p.cards[0].variant = None;
    assert!(check_plan(&p).is_ok());
    p.cards[0].items[0] = "note-three".into();
    assert_eq!(check_plan(&p).unwrap_err()[0].at, "cards[0].drill.id");
    p.cards[0].drill = None;
    p.cards.push(p.cards[0].clone());
    assert_eq!(check_plan(&p).unwrap_err()[0].at, "cards[1].items[0]");
}

#[test]
fn rejects_non_text_copy_and_invalid_windows() {
    let mut p = plan();
    for value in [
        "  ",
        "<b>Note</b>",
        "A\nB",
        "\u{202e}hello",
        "hTtPs://site.example",
        "[open](x)",
        "JavaScript:open()",
        "www.site.example",
        "Open site.example/download",
        &"a".repeat(121),
    ] {
        p.followups = vec![value.to_owned()];
        assert_eq!(check_plan(&p).unwrap_err()[0].at, "followups[0]");
    }
    p.followups.clear();
    p.cards[0].window_days = Some(7);
    assert_eq!(check_plan(&p).unwrap_err()[0].at, "cards[0].window_days");
    p.cards[0].kind = CardKind::Chart;
    p.cards[0].variant = Some("bars".into());
    assert!(check_plan(&p).is_ok());
    for days in [0, u16::MAX] {
        p.cards[0].window_days = Some(days);
        assert!(check_plan(&p).is_err());
    }
    let at = "cards[0].window_ended_days_ago";
    p.cards[0].window_days = Some(1);
    p.cards[0].window_ended_days_ago = Some(1);
    assert!(check_plan(&p).is_ok());
    p.cards[0].window_ended_days_ago = Some(u16::MAX);
    assert_eq!(check_plan(&p).unwrap_err()[0].at, at);
    p.cards[0].window_days = None;
    p.cards[0].window_ended_days_ago = Some(1);
    assert_eq!(check_plan(&p).unwrap_err()[0].at, at);
}

fn note_view() -> ViewSpec {
    let item = Item {
        id: "note-one".into(),
        title: "The woods".into(),
        created_ms: 0,
        updated_ms: 0,
        tags: vec![],
        links: vec![],
        sample: false,
        body: ItemBody::Note(Note {
            text: "Pine\n\n- Oak".into(),
        }),
    };
    ViewSpec {
        version: VIEW_VERSION,
        id: "view-1".into(),
        request: "Find my notes".into(),
        title: "Notes".into(),
        summary: None,
        layout: Layout::Focus,
        cards: vec![Card {
            id: "c1".into(),
            kind: CardKind::Note,
            variant: "page".into(),
            emphasis: Emphasis::Hero,
            title: None,
            note: None,
            items: vec![item],
            window_days: None,
            window_ended_days_ago: None,
            drill: None,
        }],
        followups: vec![],
        provenance: Provenance::Local,
        created_ms: 0,
    }
}

#[test]
fn literal_angle_brackets_belong_to_source_titles_only() {
    let mut view = note_view();
    for title in ["Proofs <final>", "A > B"] {
        view.cards[0].items[0].title = title.into();
        assert!(check_view(&view).is_ok());
        view.cards[0].title = Some(title.into());
        assert_eq!(check_view(&view).unwrap_err()[0].at, "cards[0].title");
        view.cards[0].title = None;
        let mut p = plan();
        p.title = title.into();
        assert_eq!(check_plan(&p).unwrap_err()[0].at, "title");
    }
}

#[test]
fn checks_finished_view_independently_of_plan() {
    let mut view = note_view();
    assert!(check_view(&view).is_ok());
    view.cards[0].kind = CardKind::File;
    view.cards[0].variant = "preview".into();
    assert_eq!(check_view(&view).unwrap_err()[0].at, "cards[0].items[0]");
    view.cards[0].kind = CardKind::Note;
    view.cards[0].variant = "page".into();
    view.cards.push(view.cards[0].clone());
    assert_eq!(check_view(&view).unwrap_err()[0].at, "cards[1].id");
    view.cards.pop();
    view.cards[0].note = Some("file:///unrelated".into());
    assert_eq!(check_view(&view).unwrap_err()[0].at, "cards[0].note");
}

#[test]
fn real_titles_in_any_script_are_fine_and_disguised_ones_are_not() {
    let titled = |title: &str| {
        akash_cards::valid_item(&Item {
            id: "note-one".into(),
            title: title.into(),
            created_ms: 0,
            updated_ms: 0,
            tags: vec![],
            links: vec![],
            sample: false,
            body: ItemBody::Note(Note { text: "Hi".into() }),
        })
    };
    for title in [
        "Dinner \u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
        "\u{200f}\u{0634}\u{0643}\u{0631}\u{0627}",
        "\u{0645}\u{06cc}\u{200c}\u{062e}\u{0648}\u{0627}\u{0647}\u{0645}",
        "Proofs\t<final>",
    ] {
        assert!(titled(title), "{title:?}");
    }
    for title in ["", "two\nlines", "invoice\u{202e}fdp.exe"] {
        assert!(!titled(title), "{title:?}");
    }
}
