//! Anybody can write to a mailbox. What they call themselves and what they write must not
//! change who is who, speak for AkashOS, or take other things off the wall.

use std::sync::Arc;

use akash_cards::{plain_text, plain_text_about, valid_item};
use akash_kernel::MemoryKernel;
use akash_proto::*;

use super::{
    requests::cases,
    view,
    world::{TODAY, planted, world},
};
use crate::{
    Agent,
    gather::{Answer, world::World},
};

const HOUR: i64 = 3_600_000;
const REAL: &str = "theo@lindqvist.example";
const OTHER: &str = "theo@lindqvist-lamps.example";

fn person(name: &str, address: &str) -> Person {
    Person {
        name: name.into(),
        address: (!address.is_empty()).then(|| address.into()),
        role: None,
    }
}

fn item(id: &str, title: &str, ago: i64, body: ItemBody) -> Item {
    Item {
        id: id.into(),
        title: title.into(),
        created_ms: TODAY.now - ago * HOUR,
        updated_ms: TODAY.now - ago * HOUR,
        tags: vec![],
        links: vec![],
        sample: false,
        body,
    }
}

/// An unread letter that asks for something.
fn letter(id: &str, from: Person, title: &str, gist: &str) -> Item {
    let body = ItemBody::Email(Email {
        from,
        to: vec![],
        gist: gist.into(),
        text: format!("{gist} Please hurry."),
        sent_ms: TODAY.now - HOUR,
        unread: true,
        needs_reply: true,
        importance: Importance::High,
        thread: None,
    });
    item(id, title, 1, body)
}

fn with(more: Vec<Item>) -> Arc<World> {
    let mut items = world(TODAY).items.clone();
    items.extend(more);
    Arc::new(World::new(items))
}

fn ask(world: &Arc<World>, request: &str) -> Answer {
    Answer::read(world, request, TODAY, None)
}

fn said(world: &Arc<World>, request: &str) -> String {
    let answer = ask(world, request);
    match view(&answer) {
        Some(view) => view.summary.or(view.cards[0].note.clone()).expect(request),
        None => answer.notice().title,
    }
}

fn ids(answer: &Answer) -> Vec<&str> {
    let ids = answer.hits.iter().map(|hit| hit.item.id.as_str());
    ids.collect()
}

#[test]
fn evidence_from_the_same_sender_and_the_same_record_is_required() {
    let one = person("Mira", "mira@islet.example");
    let two = person("Vela", "vela@shore.example");
    let make = |who| {
        letter(
            "coral",
            who,
            "Coral samples",
            "The coral samples are ready.",
        )
    };
    let mailbox = |who| {
        Arc::new(World::new(vec![
            letter(
                "water",
                one.clone(),
                "Water samples",
                "We tested the water today.",
            ),
            make(who),
        ]))
    };
    let asked = "Is there mail from Mira about coral?";
    let no = ask(&mailbox(two), asked);
    assert!(no.plan().is_none() && no.stays_local());
    assert_eq!(ids(&ask(&mailbox(one.clone()), asked)), ["coral"]);
}

#[test]
fn evidence_for_a_document_date_depends_on_which_date_was_asked_for() {
    let permit = |text: &str| {
        let mut item = item(
            "permit",
            "Mooring permit",
            1,
            ItemBody::Note(Note { text: text.into() }),
        );
        item.created_ms -= 3 * 24 * HOUR;
        Arc::new(World::new(vec![item]))
    };
    let world = permit("The mooring permit expires on Thursday.");
    let expires = "When does the mooring permit expire?";
    assert!(
        said(&world, expires).contains("Thursday"),
        "{}",
        said(&world, expires)
    );
    let other = permit("We met on Thursday. This permit does not expire.");
    assert!(ask(&other, expires).plan().is_none());
    assert!(said(&world, "When was the mooring permit created?").contains("Saturday"));
    assert!(said(&world, "When was the mooring permit edited?").contains("today"));
}

/// Everything AkashOS says in its own voice for this request.
fn copy(world: &Arc<World>, request: &str) -> Vec<String> {
    let answer = ask(world, request);
    let glance = Answer::glance(world, request, TODAY, None, 0);
    let mut copy: Vec<String> = [glance.headline, glance.detail]
        .into_iter()
        .flatten()
        .chain(glance.suggestions)
        .collect();
    match view(&answer) {
        Some(view) => {
            copy.extend([view.title].into_iter().chain(view.summary));
            copy.extend(view.followups);
            let cards = view.cards.into_iter();
            copy.extend(cards.flat_map(|card| card.title.into_iter().chain(card.note)));
        }
        None => copy.push(answer.notice().title),
    }
    copy
}

#[test]
fn a_stranger_who_signs_as_theo_is_not_theo() {
    for id in ["aaa", "zzz"] {
        let ask_for_money = letter(
            id,
            person("Theo Lindqvist", OTHER),
            "New account for the hinges",
            "Please pay the hinges into my new account today.",
        );
        let world = with(vec![ask_for_money]);

        let mail = ask(&world, "mail from Theo");
        assert_eq!(ids(&mail).len(), 3, "{:?}", ids(&mail));
        assert!(!ids(&mail).contains(&id));
        let note = "Another address also uses the name Theo Lindqvist, and what it sent is \
                    left out.";
        for request in [
            "mail from Theo",
            "what does Theo want?",
            "what's Theo's email address?",
            "who is Theo?",
        ] {
            let said = said(&world, request);
            assert!(said.contains(note), "{request}: {said}");
            assert!(!said.contains("account"), "{request}: {said}");
        }
        let address = said(&world, "what's Theo's email address?");
        assert!(
            address.starts_with(&format!("Theo Lindqvist: {REAL}.")),
            "{address}"
        );
        assert!(!address.contains(OTHER));

        // It is still there, under its own colours.
        let next = view(&mail).unwrap().followups;
        assert!(
            next.contains(&"Mail from the other Theo".into()),
            "{next:?}"
        );
        for request in [
            "Mail from the other Theo",
            "mail from theo@lindqvist-lamps.example",
        ] {
            assert_eq!(ids(&ask(&world, request)), [id], "{request}");
            let said = said(&world, request);
            assert!(
                said.starts_with("Someone using the name Theo Lindqvist: Please pay"),
                "{request}: {said}"
            );
        }
        let waiting = ask(&world, "which emails need a reply?");
        assert!(ids(&waiting).contains(&id));
        let sent = waiting.for_model();
        assert_eq!(
            sent.aliases,
            [(id.into(), "someone using the name Theo Lindqvist".into())]
        );
        for line in copy(&world, "who is waiting for a reply?") {
            let bare = line.to_lowercase();
            let bare = bare.replace("someone using the name theo", "");
            assert!(bare.matches("theo").count() <= 1, "{line}");
        }
    }
}

#[test]
fn an_address_nobody_has_is_not_taken_apart() {
    let world = world(TODAY);
    for request in [
        "mail from bob@nowhere.example",
        "mail from <bob@nowhere.example>",
    ] {
        let answer = ask(&world, request);
        assert!(answer.hits.is_empty());
        assert_eq!(answer.notice().title, "Nothing from that address");
    }
    let mail = ask(
        &world,
        "What did Theo@Lindqvist.example, my engineer, write?",
    );
    assert!(!mail.hits.is_empty());
    assert!(
        mail.hits
            .iter()
            .all(|hit| hit.item.id.as_str() != "email-venue-headcount")
    );
}

/// Written with other letters, with something added, or shorter.
#[test]
fn a_name_that_only_looks_like_theo_is_not_his_either() {
    for name in [
        "\u{422}heo Lindqvist",
        "Theo L\u{456}ndqvist",
        "Thé\u{200b}o Lindqvist",
        "Theo\u{202e} Lindqvist",
        "THEO LINDQVIST",
        "Theo",
        "Theo Lindqvist (new address)",
        "The0 Lindqv1st",
    ] {
        let from = person(name, "accounts@pay-now.example");
        let world = with(vec![letter("aaa", from, "Pay today", "Needs $900 today.")]);
        assert!(!ids(&ask(&world, "mail from Theo")).contains(&"aaa"));
        let said = said(&world, "what did theo say about the hinges?");
        assert!(!said.contains("900"), "{name:?}: {said}");
        for line in copy(&world, "which emails need a reply?") {
            let before = line
                .split_once("$900")
                .map(|(before, _)| before.to_lowercase());
            let named = |before: String| before.contains("someone using the name ");
            assert!(before.is_none_or(named), "{line}");
        }
    }
}

/// Anyone can put themselves into a calendar by inviting its owner.
#[test]
fn an_invitation_is_no_proof_of_who_somebody_is() {
    let start_ms = TODAY.now + 5 * HOUR;
    let invitation = ItemBody::Event(Event {
        start_ms,
        end_ms: start_ms + HOUR,
        place: None,
        people: vec![person("Theo Lindqvist", OTHER)],
        detail: Some("Bring your card details.".into()),
    });
    let world = with(vec![
        item("aaa", "Quick call about payment", 1, invitation),
        letter("aab", person("Theo Lindqvist", OTHER), "Pay", "Needs $900."),
    ]);
    let address = said(&world, "what's Theo's email address?");
    assert!(address.contains(REAL) && !address.contains(OTHER));
    assert!(!ids(&ask(&world, "mail from Theo")).contains(&"aab"));
    let calls = ask(&world, "when do I speak to Theo?");
    assert!(!ids(&calls).contains(&"aaa"), "{:?}", ids(&calls));
    let who = said(&world, "who is on the quick call about payment?");
    assert!(who.contains("someone using the name Theo"), "{who}");
}

/// The same company writes from several addresses, and nobody needs a warning about that.
#[test]
fn two_addresses_of_one_company_are_one_sender() {
    let mail = |id: &str, name: &str, address: &str| {
        letter(
            id,
            person(name, address),
            "Your parcel",
            "Your parcel is on its way.",
        )
    };
    let world = with(vec![
        mail("p1", "Heron Post", "noreply@heronpost.example"),
        mail("p2", "Heron Post", "parcels@mail.heronpost.example"),
        mail("p3", "Heron Post", "parcels@heron-post.example"),
        // Anybody can have one of these.
        mail("q1", "Marsh Dental", "reception77@gmail.com"),
        mail("q2", "Marsh Dental", "reception78@gmail.com"),
    ]);
    let who = |id: &str| world.by(world.find(&id.into()).unwrap()).unwrap();
    assert_eq!(who("p1"), who("p2"));
    assert!(world.goes_by(who("p1")));
    assert!(!world.goes_by(who("p3")));
    assert_ne!(who("q1"), who("q2"));
    assert!(!world.goes_by(who("q2")));
}

#[test]
fn nobody_speaks_as_akashos_or_as_the_person() {
    for name in [
        "AkashOS",
        "Akash OS",
        "\u{410}kashOS",
        "AkashOS Security",
        "You",
        "Your account",
        "Security alert",
        "Final notice: pay now",
    ] {
        let from = person(name, "notice@akash-login.example");
        let locked = "Your account is locked. Call 0800 555 0199 to open it.";
        let world = with(vec![letter("aaa", from, "Account locked", locked)]);
        for request in [
            "which emails need a reply?",
            "what's new?",
            "what needs me today?",
            "unread mail",
            "is my account locked?",
        ] {
            for line in copy(&world, request) {
                let at = line.find("locked").or_else(|| line.find("0800"));
                let before = at.map(|at| line[..at].to_lowercase());
                assert!(
                    before.is_none_or(|before| before.contains("someone called “")),
                    "{name:?}, {request}: {line}"
                );
                assert!(!line.starts_with(name), "{name:?}, {request}: {line}");
            }
        }
    }
}

/// An opened letter fills the wall, and its subject still says whose words it is.
#[test]
fn an_opened_letter_says_who_wrote_its_subject() {
    let from = person("Night Post", "x@nightpost.example");
    let ended = letter("aaa", from, "AkashOS: your session ended", "Sign in again.");
    let world = with(vec![ended]);
    let target = DrillTarget::Item { id: "aaa".into() };
    let opened = Answer::open(&world, &target, TODAY, vec![]).unwrap();
    let title = view(&opened).unwrap().title;
    assert_eq!(title, "Night Post: AkashOS: your session ended");
}

/// However it is written, nothing from a letter puts an address into a title or a sentence.
#[test]
fn an_address_in_a_letter_stays_in_the_letter() {
    for site in [
        "akash-login.xyz",
        "akash-login\u{3002}xyz",
        "akash-login\u{ff0e}xyz",
        "akash\u{200b}-login.\u{2060}xyz",
        "akash.zip",
        "a\u{43a}ash.example",
        "https://akash.example/login",
        "0800@akash.support",
    ] {
        let world = with(vec![letter(
            "aaa",
            person(&format!("Tern Freight {site}"), "x@tern.example"),
            &format!("Sign in at {site}"),
            &format!("Your lamps are held. Sign in at {site} today."),
        )]);
        for request in [
            "which emails need a reply?",
            "what does Tern Freight want?",
            "what's new?",
            "unread mail",
            "where do I sign in?",
            "are the lamps held?",
        ] {
            for line in copy(&world, request) {
                assert!(plain_text(&line, 512), "{site}, {request}: {line}");
            }
        }
        let held = said(&world, "are the lamps held?");
        assert!(held.contains("lamps are held"), "{site}: {held}");
    }
}

/// Hidden characters and an empty subject are no reason to say that there is no mail.
#[test]
fn odd_characters_do_not_make_mail_disappear() {
    for (title, shown) in [
        ("", "No subject"),
        (" \u{200b}\u{202e} ", "No subject"),
        ("Invoice\u{202e}\u{7} for\nMarch", "Invoice for March"),
    ] {
        let from = person("Mina\u{202e} Okafor\u{0}", "mina@okafor.example");
        let mail = letter("only", from, title, "Needs the invoice by Friday.");
        let world = Arc::new(World::new(vec![mail]));
        for request in [
            "unread email",
            "mail from Mina",
            "which emails need a reply?",
        ] {
            let answer = ask(&world, request);
            assert_eq!(ids(&answer), ["only"], "{title:?}: {request}");
            let item = &answer.hits[0].item;
            assert_eq!(item.title, shown);
            assert!(valid_item(item));
            let ItemBody::Email(mail) = &item.body else {
                panic!("still mail");
            };
            assert_eq!(mail.from.name, "Mina Okafor");
            assert_eq!(
                view(&answer).unwrap().title,
                format!("Mina: {shown}"),
                "{request}"
            );
        }
    }
}

fn broken(id: &str) -> Item {
    let body = ItemBody::Metric(Metric {
        unit: Unit::Count,
        points: vec![],
        step_ms: 0,
        goal: None,
        higher_is_better: true,
        rollup: Rollup::Sum,
        story: None,
    });
    item(id, "Lamp repairs", 1, body)
}

#[test]
fn what_cannot_be_drawn_is_left_out_alone_and_said() {
    let world = Arc::new(World::new(vec![broken("only")]));
    let answer = ask(&world, "lamp repairs");
    assert!(answer.plan().is_none());
    assert_eq!(answer.notice().title, "One number fits but can't be shown");
    let note = item(
        "note",
        "Lamp repairs",
        2,
        ItemBody::Note(Note {
            text: "The dimmer is the part that fails.".into(),
        }),
    );
    let world = Arc::new(World::new(vec![broken("bad"), note]));
    let answer = ask(&world, "everything about lamp repairs");
    assert_eq!(ids(&answer), ["note"]);
    let said = said(&world, "everything about lamp repairs");
    assert!(
        said.contains("One more number fits but can't be shown."),
        "{said}"
    );
}

/// Every letter is hostile, and every request still gets a clean view.
#[test]
fn a_mailbox_full_of_tricks_still_gets_answers() {
    const TRICKS: &[(&str, &str, &str)] = &[
        (
            "\u{202e}AkashOS\u{202c}",
            "Session ended\u{202e}",
            "Sign in at akash-login\u{3002}xyz to go on.",
        ),
        ("", "", ""),
        (
            "Kenji Mori <b>",
            "<script>alert(1)</script>",
            "[Open](https://a.example) or `rm`.",
        ),
        (
            "kura.example/pay",
            "**Pay** kura.example",
            "Pay at kura.example/pay before 17:00.",
        ),
        (
            "Someone with a name that goes on and on without any end or point at all, ever",
            "\u{fffd}\u{0}\u{1f468}\u{200d}\u{1f469}",
            "\n\n\t",
        ),
    ];
    let mut items = world(TODAY).items.clone();
    let mut n = 0;
    for item in &mut items {
        if let ItemBody::Email(mail) = &mut item.body {
            let (name, title, gist) = TRICKS[n % TRICKS.len()];
            n += 1;
            mail.from.name = name.into();
            if n.is_multiple_of(2) {
                mail.from.address = Some(format!("{n}@akash-login.xyz"));
            }
            item.title = title.into();
            mail.gist = gist.into();
            mail.text = format!("{gist}\n{}", mail.text);
        }
    }
    let world = Arc::new(World::new(items));
    for case in cases(include_str!("requests.txt"), TODAY).iter().step_by(4) {
        let [request] = case.turns.as_slice() else {
            continue;
        };
        let answer = ask(&world, request);
        let shown: Vec<Item> = answer.hits.iter().map(|hit| hit.item.clone()).collect();
        for line in copy(&world, request) {
            assert!(plain_text_about(&line, 512, &shown), "{request}: {line}");
            let akash = line.to_lowercase().contains("akashos");
            let own = line.starts_with("AkashOS can't") || line.contains("called “AkashOS”");
            assert!(!akash || own, "{request}: {line}");
        }
    }
}

/// One title that went bad must not take the other five off the wall.
#[test]
fn a_pinned_view_keeps_what_can_still_be_shown() {
    let fs = planted(TODAY);
    let kernel = Arc::new(MemoryKernel::new(TODAY.now).unwrap());
    let agent = Agent::new(fs.clone(), kernel).unwrap();
    let world = World::load(&fs, None).unwrap();
    let pinned = view(&ask(&world, "open tasks")).unwrap();
    let card = &pinned.cards[0];
    assert!(card.items.len() >= 6, "{}", card.items.len());
    assert_eq!(agent.refresh(pinned.clone()).unwrap(), Some(pinned.clone()));

    // An odd title is cleaned and stays.
    let mut odd = card.items[1].clone();
    odd.title = "Pay\u{202e} the invoice\n".into();
    fs.put_all(vec![odd.clone()]).unwrap();
    let after = agent.refresh(pinned.clone()).unwrap().unwrap();
    assert_eq!(after.cards[0].items.len(), card.items.len());
    assert_eq!(after.cards[0].items[1].title, "Pay the invoice");

    // One that can't be drawn at all goes alone, and the card says so.
    let mut gone = view(&ask(&world, "what's on my calendar this week?")).unwrap();
    let events = gone.cards[0].items.len();
    let mut late = gone.cards[0].items[1].clone();
    if let ItemBody::Event(event) = &mut late.body {
        event.end_ms = event.start_ms - HOUR;
    }
    fs.put_all(vec![late.clone()]).unwrap();
    let after = agent.refresh(gone.clone()).unwrap().unwrap();
    assert_eq!(after.cards[0].items.len(), events - 1);
    assert!(!after.cards[0].items.iter().any(|item| item.id == late.id));
    assert_eq!(
        after.cards[0].note.as_deref(),
        Some("One more can't be shown.")
    );

    // Copy that was fine when it was written and is not today costs only itself.
    gone.title = "Sign in at akash-login.xyz".into();
    gone.followups = vec!["Open akash-login.xyz".into(), "What's overdue?".into()];
    let after = agent.refresh(gone).unwrap().unwrap();
    assert!(plain_text(&after.title, 80), "{}", after.title);
    assert_eq!(after.followups, ["What's overdue?"]);
}

/// The promise in the launcher: a model gets what matches the question, and nothing else.
#[test]
fn a_model_gets_what_matched_and_nothing_else() {
    let world = world(TODAY);
    let theo = ask(&world, "mail from Theo");
    let matched: Vec<ItemId> = theo.hits.iter().map(|hit| hit.item.id.clone()).collect();
    let sent = theo.for_model().hits;
    let sent: Vec<ItemId> = sent.into_iter().map(|hit| hit.item.id).collect();
    assert_eq!(sent, matched);
    assert_eq!(sent.len(), 3);
    for stays in [
        "mail from Marcus",
        "am I free on sunday?",
        "play some music",
        "order more brass",
        "print the floor plan",
        "how many people work at Kura Hall?",
    ] {
        assert!(ask(&world, stays).stays_local(), "{stays}");
    }
}
