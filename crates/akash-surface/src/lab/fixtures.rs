//! Views for the lab, shaped exactly like the ones the service sends and made from the
//! real sample world as it stands on one Tuesday morning.

use akash_proto::*;

const HOUR: i64 = 3_600_000;
/// Tuesday 3 February 2026, 9:41.
pub const NOW: i64 = 1_770_076_800_000 + 9 * HOUR + 41 * 60_000;

/// Every item in the sample world, written out by `design/lab/build.py`.
pub struct World(Vec<Item>);

impl World {
    pub fn read(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json).map(Self)
    }

    fn pick(&self, ids: &[&str]) -> Vec<Item> {
        ids.iter()
            .map(|id| {
                self.0
                    .iter()
                    .find(|item| item.id.as_str() == *id)
                    .unwrap_or_else(|| panic!("the sample world has no {id}"))
                    .clone()
            })
            .collect()
    }

    /// The first `count` of a kind, repeated under new ids when there are not enough.
    fn some(&self, kind: ItemKind, count: usize) -> Vec<Item> {
        let all: Vec<_> = self.0.iter().filter(|item| item.kind() == kind).collect();
        (0..count)
            .map(|i| {
                let mut item = all[i % all.len()].clone();
                if i >= all.len() {
                    item.id = format!("{}-{}", item.id, i / all.len()).as_str().into();
                }
                item
            })
            .collect()
    }
}

#[derive(Clone)]
pub struct Entry {
    pub kind: &'static str,
    pub name: &'static str,
    pub view: ViewSpec,
}

fn card(kind: CardKind, variant: &str, items: Vec<Item>) -> Card {
    Card {
        id: format!("{kind:?}-{variant}").to_lowercase(),
        kind,
        variant: variant.into(),
        emphasis: Emphasis::Regular,
        title: None,
        note: None,
        items,
        window_days: None,
        window_ended_days_ago: None,
        window_against: None,
        drill: None,
    }
}

fn over(days: u16, card: Card) -> Card {
    Card {
        window_days: Some(days),
        ..card
    }
}

/// Days that ended before today.
fn ended(days_ago: u16, card: Card) -> Card {
    Card {
        window_ended_days_ago: Some(days_ago),
        ..card
    }
}

fn hero(card: Card) -> Card {
    Card {
        emphasis: Emphasis::Hero,
        ..card
    }
}

fn quiet(card: Card) -> Card {
    Card {
        emphasis: Emphasis::Quiet,
        ..card
    }
}

fn titled(title: &str, note: &str, card: Card) -> Card {
    Card {
        title: Some(title.into()),
        note: (!note.is_empty()).then(|| note.into()),
        ..card
    }
}

fn answer(variant: &str, text: &str) -> Card {
    Card {
        note: Some(text.into()),
        ..card(CardKind::Answer, variant, vec![])
    }
}

fn view(id: &str, title: &str, said: &str, cards: Vec<Card>, next: &[&str]) -> ViewSpec {
    ViewSpec {
        version: VIEW_VERSION,
        id: id.into(),
        request: title.into(),
        title: title.into(),
        summary: (!said.is_empty()).then(|| said.into()),
        layout: Layout::Focus,
        cards,
        evidence: None,
        followups: next.iter().map(|s| (*s).into()).collect(),
        words: None,
        provenance: Provenance::Local,
        created_ms: NOW,
    }
}

fn laid(layout: Layout, view: ViewSpec) -> ViewSpec {
    ViewSpec { layout, ..view }
}

/// The way an item looks when somebody opened it.
fn opened(view: ViewSpec) -> ViewSpec {
    ViewSpec {
        request: format!("Open {}", view.title),
        ..view
    }
}

/// In words the service would not find by itself.
fn composed(view: ViewSpec) -> ViewSpec {
    ViewSpec {
        provenance: Provenance::Model {
            provider: ProviderId::Claude,
            model: "a model".into(),
        },
        ..view
    }
}

const REPLIES: [&str; 3] = [
    "email-venue-headcount",
    "email-brass-delay",
    "email-press-embargo",
];

/// Everything the lab shows.
pub fn all(world: &World) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut add = |kind, name, view| out.push(Entry { kind, name, view });

    let mail = |variant, items| vec![hero(card(CardKind::Email, variant, items))];
    add(
        "email",
        "digest of three",
        view(
            "e-digest-3",
            "Mail that needs a reply",
            "Kenji needs a headcount by tomorrow evening",
            mail("digest", world.pick(&REPLIES)),
            &["Who is coming so far?", "What would air freight cost?"],
        ),
    );
    add(
        "email",
        "digest under its own gist",
        view(
            "e-digest-said",
            "Waiting for a reply",
            "Kenji needs the headcount by tomorrow evening, or you lose the second room. The most urgent of three \
             emails waiting for a reply.",
            mail("digest", world.pick(&REPLIES)),
            &[],
        ),
    );
    add(
        "email",
        "letter",
        opened(view(
            "e-letter",
            "Final headcount for Kura Hall",
            "Kenji needs the headcount by tomorrow evening, or you lose the second room. Kenji wrote today at 01:41 and is waiting for a reply.",
            mail("letter", world.pick(&REPLIES[..1])),
            &["Who is coming so far?"],
        )),
    );
    add(
        "email",
        "letter, asked for",
        view(
            "e-letter-asked",
            "Hinges are late, need a yes or no",
            "Theo's brass hinges are four days late. Fly the 40 finished lamps, or wait? Theo wrote today at 00:52 \
             and is waiting for a reply.",
            mail("letter", world.pick(&REPLIES[1..2])),
            &[],
        ),
    );
    add(
        "email",
        "letter of six words",
        opened(view(
            "e-letter-short",
            "Re: moth picks",
            "",
            mail("letter", world.pick(&["email-ines-picks-reply"])),
            &[],
        )),
    );
    add(
        "email",
        "inbox of twelve",
        view(
            "e-inbox-12",
            "This week's mail",
            "",
            mail("inbox", world.some(ItemKind::Email, 12)),
            &["Just the ones about Tokyo"],
        ),
    );
    add(
        "email",
        "digest of one",
        view(
            "e-digest-1",
            "One message",
            "",
            mail("digest", world.pick(&["email-investor-note"])),
            &[],
        ),
    );
    add(
        "email",
        "digest of two",
        view(
            "e-digest-2",
            "Unread this morning",
            "",
            mail("digest", world.pick(&REPLIES[..2])),
            &[],
        ),
    );
    add(
        "email",
        "digest of eight",
        view(
            "e-digest-8",
            "Since you last looked",
            "",
            mail("digest", world.some(ItemKind::Email, 8)),
            &[],
        ),
    );
    add(
        "email",
        "inbox of one",
        view(
            "e-inbox-1",
            "From Dad",
            "",
            mail("inbox", world.pick(&["email-dad-garden"])),
            &[],
        ),
    );
    add(
        "email",
        "inbox of thirty-two",
        view(
            "e-inbox-32",
            "All of it",
            "",
            mail("inbox", world.some(ItemKind::Email, 32)),
            &[],
        ),
    );

    add(
        "answer",
        "headline",
        composed(view(
            "a-headline",
            "How many people are coming?",
            "",
            vec![hero(answer(
                "headline",
                "Tell Kenji 110. Ninety-six have said yes and fourteen are a maybe.",
            ))],
            &["Give Kenji the number", "Who hasn't answered?"],
        )),
    );
    add(
        "answer",
        "headline, as short as they come",
        composed(view(
            "a-headline-short",
            "Did the thousandth order come in?",
            "",
            vec![hero(answer("headline", "Yes, on Saturday."))],
            &[],
        )),
    );
    add(
        "answer",
        "brief",
        composed(view(
            "a-brief",
            "What happened to checkout?",
            "",
            vec![hero(answer(
                "brief",
                "Card payments failed for about 40 hours from last Wednesday night. Seven orders came in on a day that \
                 should have had thirty. Tillfern fixed it on Friday and nobody was charged twice, but 41 people saw \
                 a white page and haven't heard from you.",
            ))],
            &["Who are the 41 people?"],
        )),
    );

    let todo = |variant, items| vec![hero(card(CardKind::Todo, variant, items))];
    add(
        "todo",
        "checklist of today",
        view(
            "t-list-5",
            "Today",
            "Three things before six, and Ines has waited long enough",
            todo(
                "checklist",
                world.pick(&[
                    "todo-invoice-ines",
                    "todo-passport-photo",
                    "todo-press-images",
                    "todo-headcount",
                    "todo-call-dad",
                ]),
            ),
            &["What's due this week?"],
        ),
    );
    add(
        "todo",
        "checklist of one",
        view(
            "t-list-1",
            "Call Dad",
            "",
            todo("checklist", world.pick(&["todo-call-dad"])),
            &[],
        ),
    );
    add(
        "todo",
        "checklist of twenty-four",
        view(
            "t-list-24",
            "Everything",
            "",
            todo("checklist", world.some(ItemKind::Todo, 24)),
            &[],
        ),
    );
    add(
        "todo",
        "grouped by project",
        view(
            "t-grouped",
            "What's left to do",
            "Thirteen things, and two of them are late",
            todo("grouped", world.some(ItemKind::Todo, 16)),
            &["Only what Tokyo needs"],
        ),
    );
    add(
        "todo",
        "grouped by when, inside one project",
        view(
            "t-grouped-due",
            "What Tokyo still needs",
            "",
            todo(
                "grouped",
                world.pick(&[
                    "todo-passport-photo",
                    "todo-press-images",
                    "todo-headcount",
                    "todo-dusk-slide",
                    "todo-talk-aloud",
                    "todo-pack",
                    "todo-book-flights",
                    "todo-sign-contract",
                ]),
            ),
            &[],
        ),
    );
    add(
        "todo",
        "task",
        view(
            "t-task",
            "Pay Ines's invoice",
            "",
            todo("task", world.pick(&["todo-invoice-ines"])),
            &["Show me the photos she took"],
        ),
    );
    add(
        "todo",
        "task, done",
        view(
            "t-task-done",
            "Choose the final six",
            "",
            todo("task", world.pick(&["todo-final-six"])),
            &[],
        ),
    );

    let note = |variant, items| vec![hero(card(CardKind::Note, variant, items))];
    add(
        "note",
        "stack of ten",
        view(
            "n-stack-10",
            "Your notes",
            "",
            note("stack", world.some(ItemKind::Note, 10)),
            &["Only the ones about Tokyo"],
        ),
    );
    add(
        "note",
        "stack of three",
        view(
            "n-stack-3",
            "Notes on the talk",
            "You changed the opening words last night",
            note(
                "stack",
                world.pick(&["note-launch-talk", "note-moth-names", "note-three-am"]),
            ),
            &[],
        ),
    );
    add(
        "note",
        "stack of one",
        view(
            "n-stack-1",
            "Hinge ideas",
            "",
            note("stack", world.pick(&["note-hinge-ideas"])),
            &[],
        ),
    );
    add(
        "note",
        "page, a talk",
        opened(view(
            "n-page",
            "Opening words for the night",
            "",
            note("page", world.pick(&["note-launch-talk"])),
            &["Read it to me in order of what matters"],
        )),
    );
    add(
        "note",
        "page, a list",
        view(
            "n-page-list",
            "Packing for Tokyo",
            "",
            note("page", world.pick(&["note-packing"])),
            &[],
        ),
    );
    add(
        "note",
        "page, asked for",
        view(
            "n-page-hinge",
            "Hinge ideas",
            "Wanted: a hinge that stays where you leave it, like a book that's been read too often. From \
             “Hinge ideas”, written on 13 January.",
            note("page", world.pick(&["note-hinge-ideas"])),
            &[],
        ),
    );
    add(
        "note",
        "page, a sum",
        composed(view(
            "n-page-sum",
            "What do we make on a lamp?",
            "$114 on every lamp. Making one costs $97, posting it $22 and the card fees are $7.",
            note("page", world.pick(&["note-pricing"])),
            &[],
        )),
    );

    let file = |variant, items| vec![hero(card(CardKind::File, variant, items))];
    add(
        "file",
        "list of ten",
        view(
            "f-list-10",
            "Files, newest first",
            "",
            file("list", world.some(ItemKind::File, 10)),
            &["Which of these does Kenji need?"],
        ),
    );
    add(
        "file",
        "list of one",
        view(
            "f-list-1",
            "The hinge",
            "",
            file("list", world.pick(&["file-hinge-drawing"])),
            &[],
        ),
    );
    add(
        "file",
        "covers",
        view(
            "f-covers-8",
            "Everything for Tokyo",
            "",
            file("covers", world.some(ItemKind::File, 8)),
            &[],
        ),
    );
    add(
        "file",
        "covers of two",
        view(
            "f-covers-2",
            "Both decks",
            "The Tokyo one still needs slide 17",
            file(
                "covers",
                world.pick(&["file-tokyo-deck", "file-studio-deck"]),
            ),
            &[],
        ),
    );
    add(
        "file",
        "preview",
        view(
            "f-preview",
            "Moth, Tokyo launch",
            "",
            file("preview", world.pick(&["file-tokyo-deck"])),
            &["What is on slide 17?"],
        ),
    );
    add(
        "file",
        "preview without a cover",
        view(
            "f-preview-bare",
            "Kura Hall contract",
            "",
            file("preview", world.pick(&["file-kura-contract"])),
            &["What does clause 6 say?"],
        ),
    );

    let media = |variant, items| vec![hero(card(CardKind::Media, variant, items))];
    const SHOTS: [&str; 6] = [
        "media-moth-05",
        "media-moth-01",
        "media-moth-02",
        "media-moth-03",
        "media-moth-04",
        "media-moth-06",
    ];
    add(
        "media",
        "grid of six",
        view(
            "m-grid-6",
            "Moth, final shots",
            "",
            media("grid", world.pick(&SHOTS)),
            &["Which one is for Slow Objects?"],
        ),
    );
    add(
        "media",
        "grid of eighteen",
        view(
            "m-grid-18",
            "Every picture",
            "",
            media("grid", world.some(ItemKind::Media, 18)),
            &[],
        ),
    );
    add(
        "media",
        "grid of one",
        view(
            "m-grid-1",
            "The sea",
            "",
            media("grid", world.pick(&["media-kamakura-01"])),
            &[],
        ),
    );
    add(
        "media",
        "filmstrip of six",
        view(
            "m-film-6",
            "The final six",
            "Ines kept number 4, with the lamp off",
            media("filmstrip", world.pick(&SHOTS)),
            &[],
        ),
    );
    add(
        "media",
        "filmstrip of two",
        view(
            "m-film-2",
            "Two of the hall",
            "",
            media("filmstrip", world.pick(&["media-kura-02", "media-kura-04"])),
            &[],
        ),
    );
    add(
        "media",
        "lightbox, wide",
        view(
            "m-light-wide",
            "Kura Hall, long shadows",
            "",
            media("lightbox", world.pick(&["media-kura-02"])),
            &["What else is from that day?"],
        ),
    );
    add(
        "media",
        "lightbox, tall",
        view(
            "m-light-tall",
            "Moth in the window at dusk",
            "",
            media("lightbox", world.pick(&["media-moth-05"])),
            &[],
        ),
    );

    let agenda = |variant, items| vec![hero(card(CardKind::Agenda, variant, items))];
    add(
        "agenda",
        "timeline of today",
        view(
            "g-today",
            "Today",
            "Check-in with Noor is today at 10:00, in 19 minutes. The next of two events today.",
            agenda(
                "timeline",
                world.pick(&["event-noor-checkin", "event-theo-call"]),
            ),
            &["What about tomorrow?"],
        ),
    );
    add(
        "agenda",
        "timeline over two weeks",
        view(
            "g-timeline-10",
            "Everything that's coming",
            "",
            agenda("timeline", world.some(ItemKind::Event, 10)),
            &[],
        ),
    );
    add(
        "agenda",
        "week",
        composed(view(
            "g-week",
            "This week",
            "Two calls today, the printer tomorrow, and you fly on Monday",
            agenda("week", world.some(ItemKind::Event, 6)),
            &["When do I leave for Tokyo?"],
        )),
    );
    add(
        "agenda",
        "week, over two weeks",
        view(
            "g-week-10",
            "The next two weeks",
            "",
            agenda("week", world.some(ItemKind::Event, 10)),
            &[],
        ),
    );
    add(
        "agenda",
        "event",
        view(
            "g-event",
            "Moth launch at Kura Hall",
            "Moth launch at Kura Hall is on Thursday 12 February at 18:30, in 9 days. Doors at 18:30. Talk at 19:00, then Kenji turns the hall lights off.",
            agenda("event", world.pick(&["event-moth-launch"])),
            &["Who is coming?", "What is still left to do?"],
        ),
    );
    add(
        "agenda",
        "event, small",
        view(
            "g-event-small",
            "Dentist",
            "",
            agenda("event", world.pick(&["event-dentist"])),
            &[],
        ),
    );
    add(
        "agenda",
        "event, asked about",
        view(
            "g-event-who",
            "Moth launch at Kura Hall",
            "With Noor, Theo, Ines, Kenji and Saoirse. Moth launch at Kura Hall is on Thursday 12 February at \
             18:30, in 9 days.",
            agenda("event", world.pick(&["event-moth-launch"])),
            &[],
        ),
    );
    add(
        "agenda",
        "event of today",
        opened(view(
            "g-event-today",
            "Call with Theo",
            "",
            agenda("event", world.pick(&["event-theo-call"])),
            &[],
        )),
    );
    let mut on = world.pick(&["event-noor-checkin"]);
    if let ItemBody::Event(event) = &mut on[0].body {
        (event.start_ms, event.end_ms) = (NOW - HOUR / 3, NOW + HOUR / 4);
    }
    add(
        "agenda",
        "event that is on now",
        opened(view(
            "g-event-on",
            "Check-in with Noor",
            "",
            agenda("event", on),
            &[],
        )),
    );

    let metric = |variant, days, ids: &[&str]| {
        vec![hero(over(
            days,
            card(CardKind::Metric, variant, world.pick(ids)),
        ))]
    };
    add(
        "metric",
        "stat, a total",
        view(
            "k-stat",
            "Moth preorders",
            "621 Moth preorders in the last 30 days so far. Over the 29 finished days, up 93% on the same days 30 days earlier.",
            metric("stat", 30, &["metric-preorders"]),
            &["What happened in the middle?"],
        ),
    );
    add(
        "metric",
        "stat, going the wrong way",
        view(
            "k-stat-sleep",
            "Sleep this week",
            "",
            metric("stat", 7, &["metric-sleep"]),
            &[],
        ),
    );
    add(
        "metric",
        "stat, days that are over",
        view(
            "k-stat-past",
            "Preorder revenue",
            "$42,480 of preorder revenue last week, 26 January to 1 February. Down 3% on the week before.",
            vec![hero(ended(
                2,
                over(
                    7,
                    card(CardKind::Metric, "stat", world.pick(&["metric-revenue"])),
                ),
            ))],
            &[],
        ),
    );
    add(
        "metric",
        "strip of four",
        composed(view(
            "k-strip-4",
            "How Moth is doing",
            "A slower week than the last one. Orders are down 7% and visits 14%, but as many visitors as ever buy a lamp.",
            metric(
                "strip",
                7,
                &[
                    "metric-preorders",
                    "metric-revenue",
                    "metric-visits",
                    "metric-conversion",
                ],
            ),
            &["Compare it with last month"],
        )),
    );
    add(
        "metric",
        "strip of eight",
        view(
            "k-strip-8",
            "Every number",
            "",
            metric(
                "strip",
                30,
                &[
                    "metric-preorders",
                    "metric-revenue",
                    "metric-visits",
                    "metric-conversion",
                    "metric-subscribers",
                    "metric-sleep",
                    "metric-focus",
                    "metric-rating",
                ],
            ),
            &[],
        ),
    );
    add(
        "metric",
        "strip of two",
        view(
            "k-strip-2",
            "You, this week",
            "",
            metric("strip", 7, &["metric-sleep", "metric-focus"]),
            &[],
        ),
    );
    add(
        "metric",
        "goal, missed",
        view(
            "k-goal",
            "Sleep",
            "6 h 10 min of sleep a night in the last 7 days, 1 h 20 min short of your 7 h 30 min goal. Over the six finished nights, down 1 h 1 min on the same nights the week before.",
            metric("goal", 7, &["metric-sleep"]),
            &["What changed ten days ago?"],
        ),
    );
    add(
        "metric",
        "goal, one day",
        view(
            "k-goal-day",
            "Focus yesterday",
            "",
            vec![hero(ended(
                1,
                over(
                    1,
                    card(CardKind::Metric, "goal", world.pick(&["metric-focus"])),
                ),
            ))],
            &[],
        ),
    );

    let chart = |variant, days, ids: &[&str]| {
        vec![hero(over(
            days,
            card(CardKind::Chart, variant, world.pick(ids)),
        ))]
    };
    add(
        "chart",
        "line over ninety days",
        composed(view(
            "c-line",
            "Preorders since November",
            "Climbing since November. The best day was the one Slow Objects linked to it.",
            chart("line", 90, &["metric-preorders"]),
            &["What happened on the best day?"],
        )),
    );
    add(
        "chart",
        "line that falls",
        view(
            "c-line-sleep",
            "Sleep this month",
            "",
            chart("line", 30, &["metric-sleep"]),
            &[],
        ),
    );
    add(
        "chart",
        "line with its own words",
        view(
            "c-line-said",
            "Moth preorders",
            "1,126 Moth preorders in the last 90 days so far. Climbing. The best day was 55 orders, when Slow \
             Objects linked to it.",
            chart("line", 90, &["metric-preorders"]),
            &["What happened on the best day?"],
        ),
    );
    add(
        "chart",
        "bars over two weeks",
        composed(view(
            "c-bars",
            "Preorders, day by day",
            "Checkout broke for two days in the middle",
            chart("bars", 14, &["metric-preorders"]),
            &[],
        )),
    );
    add(
        "chart",
        "bars over ninety days",
        view(
            "c-bars-90",
            "Revenue, day by day",
            "",
            chart("bars", 90, &["metric-revenue"]),
            &[],
        ),
    );
    add(
        "chart",
        "compare two",
        view(
            "c-compare-2",
            "Site visits and Moth preorders",
            "Site visits up 103% and Moth preorders up 93%. Over the 29 finished days, compared with the same days 30 days earlier. 25,082 site visits and 621 Moth preorders in the last 30 days so far.",
            chart("compare", 30, &["metric-visits", "metric-preorders"]),
            &[],
        ),
    );
    add(
        "chart",
        "compare four",
        view(
            "c-compare-4",
            "Is the newsletter selling lamps?",
            "",
            chart(
                "compare",
                90,
                &[
                    "metric-visits",
                    "metric-conversion",
                    "metric-preorders",
                    "metric-subscribers",
                ],
            ),
            &[],
        ),
    );

    let day = vec![
        hero(titled(
            "On the calendar",
            "",
            card(
                CardKind::Agenda,
                "timeline",
                world.pick(&["event-noor-checkin", "event-theo-call"]),
            ),
        )),
        titled(
            "Before six",
            "",
            card(
                CardKind::Todo,
                "checklist",
                world.pick(&["todo-press-images", "todo-headcount", "todo-call-dad"]),
            ),
        ),
        quiet(titled(
            "Still waiting for you",
            "",
            card(CardKind::Email, "inbox", world.pick(&REPLIES)),
        )),
    ];
    add(
        "together",
        "a day, on a board",
        composed(laid(
            Layout::Board,
            view(
                "w-day",
                "What does today look like?",
                "Two calls, and a number Kenji needs before you sleep",
                day,
                &["Draft the reply to Kenji", "What can wait?"],
            ),
        )),
    );
    add(
        "together",
        "a split",
        composed(laid(
            Layout::Split,
            view(
                "w-moth",
                "How is Moth doing?",
                "Preorders nearly doubled in a month",
                vec![
                    hero(over(
                        90,
                        card(CardKind::Chart, "line", world.pick(&["metric-preorders"])),
                    )),
                    over(
                        30,
                        card(
                            CardKind::Metric,
                            "strip",
                            world.pick(&["metric-revenue", "metric-visits"]),
                        ),
                    ),
                    quiet(card(
                        CardKind::Email,
                        "digest",
                        world.pick(&["email-investor-note"]),
                    )),
                ],
                &["What happened on the best day?"],
            ),
        )),
    );
    add(
        "together",
        "a column",
        composed(laid(
            Layout::Column,
            view(
                "w-launch",
                "Where are we with the launch?",
                "",
                vec![
                    hero(answer(
                        "brief",
                        "Nine days to go and the room is yours, as long as Kenji hears from you tomorrow. The hinges are the only \
                         thing that could still move.",
                    )),
                    titled(
                        "What it hangs on",
                        "",
                        card(CardKind::Email, "digest", world.pick(&REPLIES[..2])),
                    ),
                    titled(
                        "Left to do",
                        "",
                        card(
                            CardKind::Todo,
                            "checklist",
                            world.pick(&[
                                "todo-press-images",
                                "todo-headcount",
                                "todo-dusk-slide",
                                "todo-pack",
                            ]),
                        ),
                    ),
                ],
                &["Show me the hall"],
            ),
        )),
    );
    add(
        "together",
        "a gallery",
        composed(laid(
            Layout::Gallery,
            view(
                "w-hall",
                "Show me Kura Hall",
                "Long shadows by half past four",
                vec![
                    hero(card(
                        CardKind::Media,
                        "grid",
                        world.pick(&[
                            "media-kura-01",
                            "media-kura-02",
                            "media-kura-03",
                            "media-kura-04",
                        ]),
                    )),
                    quiet(card(
                        CardKind::Note,
                        "stack",
                        world.pick(&["note-kura-visit"]),
                    )),
                    quiet(card(
                        CardKind::File,
                        "list",
                        world.pick(&["file-kura-floorplan", "file-kura-contract"]),
                    )),
                ],
                &["Is the second room big enough?"],
            ),
        )),
    );
    add(
        "together",
        "what goes with Theo's letter",
        laid(
            Layout::Board,
            view(
                "w-hinges",
                "Related to Hinges are late, need a yes or no",
                "Setup at Kura Hall is on Wednesday 11 February at 09:00, in 8 days. Three events, one file, one \
                 note and three emails.",
                vec![
                    hero(titled(
                        "Coming up",
                        "",
                        card(
                            CardKind::Agenda,
                            "week",
                            world.pick(&[
                                "event-theo-call",
                                "event-kura-setup",
                                "event-moth-launch",
                            ]),
                        ),
                    )),
                    card(
                        CardKind::File,
                        "preview",
                        world.pick(&["file-hinge-drawing"]),
                    ),
                    quiet(card(
                        CardKind::Note,
                        "page",
                        world.pick(&["note-hinge-ideas"]),
                    )),
                    quiet(titled(
                        "From Tern Freight and Theo",
                        "",
                        card(
                            CardKind::Email,
                            "digest",
                            world.pick(&[
                                "email-freight-quote",
                                "email-hinge-samples",
                                "email-theo-headlights",
                            ]),
                        ),
                    )),
                ],
                &[],
            ),
        ),
    );
    add(
        "together",
        "what goes with the preorders",
        laid(
            Layout::Board,
            view(
                "w-orders",
                "Related to Moth preorders",
                "Five emails, four files, one number and five photos.",
                vec![
                    hero(titled(
                        "Inbox",
                        "",
                        card(
                            CardKind::Email,
                            "digest",
                            world.pick(&[
                                "email-slow-objects-letter",
                                "email-checkout-broken",
                                "email-investor-note",
                                "email-noor-thousand",
                                "email-ines-picks",
                            ]),
                        ),
                    )),
                    titled(
                        "Files",
                        "",
                        card(
                            CardKind::File,
                            "list",
                            world.pick(&[
                                "file-preorder-list",
                                "file-care-card",
                                "file-press-kit",
                                "file-tokyo-deck",
                            ]),
                        ),
                    ),
                    quiet(over(
                        30,
                        card(CardKind::Metric, "stat", world.pick(&["metric-revenue"])),
                    )),
                    quiet(titled(
                        "Moth, final shots",
                        "",
                        card(CardKind::Media, "filmstrip", world.pick(&SHOTS[..5])),
                    )),
                ],
                &[],
            ),
        ),
    );
    add(
        "together",
        "everything about the hall",
        laid(
            Layout::Board,
            view(
                "w-kura",
                "Kura Hall",
                "Kenji needs the headcount by tomorrow evening, or you lose the second room. One email to answer, \
                 two events, one overdue task and four photos.",
                vec![
                    hero(card(
                        CardKind::Email,
                        "letter",
                        world.pick(&["email-venue-headcount"]),
                    )),
                    titled(
                        "Coming up",
                        "",
                        card(
                            CardKind::Agenda,
                            "timeline",
                            world.pick(&["event-kura-setup", "event-moth-launch"]),
                        ),
                    ),
                    quiet(card(
                        CardKind::Todo,
                        "task",
                        world.pick(&["todo-passport-photo"]),
                    )),
                    quiet(titled(
                        "Kura Hall visit",
                        "",
                        card(
                            CardKind::Media,
                            "filmstrip",
                            world.pick(&[
                                "media-kura-03",
                                "media-kura-01",
                                "media-kura-04",
                                "media-kura-02",
                            ]),
                        ),
                    )),
                ],
                &[],
            ),
        ),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_lab_view_is_one_the_surface_would_accept() {
        let world = World::read(include_str!("../../assets/lab/world.json")).unwrap();
        for Entry { name, view, .. } in all(&world) {
            akash_cards::check_view(&view).unwrap_or_else(|faults| panic!("{name}: {faults:?}"));
        }
    }
}
