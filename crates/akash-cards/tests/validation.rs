use akash_cards::{
    check_plan, check_plan_about, check_view, cleaned, plain_text, plain_text_about, typed_text,
    valid_item,
};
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
            window_against: None,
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
    p.cards[0].window_ended_days_ago = None;
    p.cards[0].window_against = Some(30);
    let at = "cards[0].window_against";
    assert_eq!(check_plan(&p).unwrap_err()[0].at, at);
    p.cards[0].window_days = Some(23);
    assert!(check_plan(&p).is_ok());
    p.cards[0].window_against = Some(0);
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
            window_against: None,
            drill: None,
        }],
        evidence: None,
        followups: vec![],
        words: None,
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

/// Whatever the ending is, and however the dot is written.
#[test]
fn copy_never_carries_an_address() {
    for text in [
        "Visit akash-login.xyz today",
        "Open akash-login.xyz.",
        "akash.zip",
        "Pay at pay.akash.support, now",
        "(akash-login.xyz)",
        "“akash-login.xyz”",
        "akash-login\u{3002}xyz",
        "akash-login\u{ff61}xyz",
        "akash-login\u{ff0e}xyz",
        "akash-login\u{2024}xyz",
        "akash-login\u{660}xyz",
        "akash-login.\u{200b}xyz",
        "akash-lo\u{ad}gin\u{2060}.xyz",
        "akash-login.\u{200a}xyz",
        "аkash.example",
        "例え.テスト",
        "i\u{2764}.ws",
        "10.0.0.1",
        "theo@lindqvist.example",
        "ＷＷＷ．ＡＫＡＳＨ．ＸＹＺ",
        "tel:0800",
        "ht\u{200c}tps:evil",
    ] {
        assert!(!plain_text(text, 280), "{text:?}");
    }
}

#[test]
fn ordinary_copy_is_left_alone() {
    for text in [
        "Rated 4.8 out of 5, up 0.2.",
        "Worse at 3 a.m. than at 3 p.m.",
        "$1,870.50, or 1.870,50 €",
        "Version 1.2.3 is out",
        "Doors at 18.30–19.00",
        "Climbing... then flat",
        "Great news.\u{1f389}",
        "“Slower than feels right.” That is all.",
        "Data: 12 rows",
        "会議は明日です。議題は二つ。",
        "نص عربي ٢٠٢٦.",
        "Dinner \u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
    ] {
        assert!(plain_text(text, 280), "{text:?}");
    }
}

fn file(title: &str, extension: &str) -> Item {
    let mut item = note_view().cards.remove(0).items.remove(0);
    item.title = title.into();
    item.body = ItemBody::File(FileRef {
        format: "PDF".into(),
        extension: extension.into(),
        size_bytes: 1,
        summary: String::new(),
        pages: None,
        author: None,
        cover: None,
    });
    item
}

#[test]
fn a_file_or_a_writer_on_the_card_may_be_called_by_name() {
    let plan_file = file("floor-plan.pdf", "pdf");
    let about = |text: &str, item: &Item| plain_text_about(text, 80, [item]);
    assert!(about("Edited floor-plan.pdf yesterday", &plan_file));
    assert!(!about("Edited other-plan.pdf yesterday", &plan_file));
    assert!(!about("floor-plan.pdf at akash-login.xyz", &plan_file));
    // Its title says one thing and its kind another.
    let posing = file("akash-login.xyz", "pdf");
    assert!(!about("Open akash-login.xyz", &posing));

    let mut plan = plan();
    plan.title = "floor-plan.pdf".into();
    assert!(check_plan(&plan).is_err());
    assert!(check_plan_about(&plan, &[&plan_file]).is_ok());

    let mut mail = file("Hinges", "pdf");
    mail.body = ItemBody::Email(Email {
        from: Person {
            name: "Theo Lindqvist".into(),
            address: Some("theo@lindqvist.example".into()),
            role: None,
        },
        to: vec![],
        gist: String::new(),
        text: String::new(),
        sent_ms: 0,
        unread: true,
        needs_reply: false,
        importance: Importance::Normal,
        thread: None,
    });
    assert!(about("Theo Lindqvist: theo@lindqvist.example", &mail));
    assert!(!about("Theo Lindqvist: lindqvist.example", &mail));
    assert!(!about("Theo Lindqvist: theo@akash-login.xyz", &mail));
}

/// What somebody typed is theirs, and may name a site. It is still one line of text.
#[test]
fn a_request_may_name_a_site_but_not_hide_anything() {
    assert!(typed_text("mail from theo@lindqvist.example", 512));
    let mut view = note_view();
    view.request = "What did floor-plan.pdf say?".into();
    assert!(check_view(&view).is_ok());
    for request in [
        "a\u{202e}b",
        "two\nlines",
        "<b>note</b>",
        "https://a.example",
    ] {
        assert!(!typed_text(request, 512), "{request:?}");
    }
}

#[test]
fn a_title_or_a_name_with_odd_characters_is_cleaned_and_kept() {
    let mut item = file("Invoice\u{202e}fdp.exe\u{200b}\n\u{7}now", "pdf");
    if let ItemBody::File(file) = &mut item.body {
        file.author = Some(Person {
            name: "Theo\u{202e}\u{2066} Lindqvist\u{0}".into(),
            address: None,
            role: Some("\u{200b}".into()),
        });
    }
    assert!(!valid_item(&item));
    let item = cleaned(item);
    assert!(valid_item(&item));
    assert_eq!(item.title, "Invoicefdp.exe now");
    let ItemBody::File(file) = &item.body else {
        panic!("still a file");
    };
    let author = file.author.as_ref().unwrap();
    assert_eq!(author.name, "Theo Lindqvist");
    assert_eq!(author.role, None);
    // Family emoji and Persian need their joiners.
    for title in [
        "\u{1f468}\u{200d}\u{1f469}",
        "\u{645}\u{6cc}\u{200c}\u{62e}",
    ] {
        assert_eq!(cleaned(self::file(title, "pdf")).title, title);
    }
    assert_eq!(
        cleaned(self::file(" \u{202e}\u{200d} ", "pdf")).title,
        "Untitled"
    );
}
