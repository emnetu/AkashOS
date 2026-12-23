//! Todos, files and events.

use akash_proto::{Event, FileRef, Importance, ItemBody, Person, Todo};

use super::{Draft, dad, ines, kenji, noor, priya, saoirse, theo, today::Today, you};

const LAUNCH: &str = "Tokyo launch";
const STUDIO: &str = "Studio";
const HOME: &str = "Home";

fn todo(project: &str, id: &str, title: &str, written_ms: i64, detail: &str) -> Draft {
    let body = ItemBody::Todo(Todo {
        done: false,
        due_ms: None,
        priority: Importance::Normal,
        project: Some(project.into()),
        detail: (!detail.is_empty()).then(|| detail.into()),
    });
    Draft::new(id, title, written_ms, body)
}

impl Draft {
    fn todo(mut self, change: impl FnOnce(&mut Todo)) -> Self {
        if let ItemBody::Todo(todo) = &mut self.0.body {
            change(todo);
        }
        self
    }

    /// By the end of that day.
    fn due(self, today: &Today, day: i64) -> Self {
        self.todo(|todo| todo.due_ms = Some(today.at(day, 23, 59)))
    }

    fn done(self, at_ms: i64) -> Self {
        self.todo(|todo| todo.done = true).updated(at_ms)
    }
}

pub(super) fn todos(today: &Today) -> Vec<Draft> {
    vec![
        todo(
            LAUNCH,
            "todo-headcount",
            "Send Kenji the final headcount",
            today.past(-1, 19, 30),
            "86 yes, 14 quiet. Say 95 and keep the second room.",
        )
        .due(today, 0)
        .matters_now()
        .about(&["event-moth-launch"])
        .mentions(&["email-venue-headcount", "note-guest-list"]),
        todo(
            LAUNCH,
            "todo-press-images",
            "Pick three images for Slow Objects",
            today.past(-1, 16, 40),
            "One with the lamp off. At least 3000 px on the long side.",
        )
        .due(today, 0)
        .matters_now()
        .about(&["email-press-embargo"])
        .mentions(&["media-moth-04", "media-moth-05"]),
        todo(
            LAUNCH,
            "todo-table-plan",
            "Decide where the lamps stand",
            today.past(-6, 12, 10),
            "Six sockets, so start with the floor plan.",
        )
        .due(today, 2)
        .about(&["event-kura-setup"])
        .mentions(&["file-kura-floorplan"]),
        todo(
            LAUNCH,
            "todo-launch-talk",
            "Cut the opening words to two minutes",
            today.past(-3, 22, 6),
            "Read it out loud to Noor. If she looks at her phone, cut more.",
        )
        .due(today, 3)
        .about(&["note-launch-talk"]),
        todo(
            LAUNCH,
            "todo-pack-lamps",
            "Pack two lamps for hand luggage",
            today.past(-2, 22, 21),
            "",
        )
        .due(today, 4)
        .about(&["event-flight-tokyo"])
        .mentions(&["note-packing"]),
        todo(
            LAUNCH,
            "todo-invites",
            "Send the invitations",
            today.past(-31, 9, 30),
            "Mention the shoes.",
        )
        .due(today, -28)
        .done(today.past(-28, 17, 5))
        .about(&["event-moth-launch"])
        .mentions(&["note-guest-list"]),
        todo(
            LAUNCH,
            "todo-book-flights",
            "Book the flights",
            today.past(-29, 9, 32),
            "",
        )
        .due(today, -24)
        .done(today.past(-24, 13, 4))
        .about(&["event-flight-tokyo"])
        .mentions(&["email-flight-confirm"]),
        todo(
            LAUNCH,
            "todo-care-cards",
            "Print the care cards",
            today.past(-20, 10, 0),
            "",
        )
        .due(today, -15)
        .done(today.past(-16, 14, 20))
        .about(&["file-care-card"])
        .mentions(&["email-receipt-cards"]),
        todo(
            STUDIO,
            "todo-invoice-ines",
            "Pay Ines",
            today.past(-5, 22, 58),
            "Her invoice is at the bottom of the first email.",
        )
        .due(today, -3)
        .tags(&["invoice", "money"])
        .about(&["email-ines-picks-1"]),
        todo(
            STUDIO,
            "todo-second-foundry",
            "Find a second foundry",
            today.past(-7, 17, 50),
            "Before the next hundred, not during.",
        )
        .about(&["note-hinge-ideas"]),
        todo(
            STUDIO,
            "todo-owner-letters",
            "Write back to the first ten owners",
            today.past(-8, 12, 0),
            "By hand. Wanda first, and find her a longer cable.",
        )
        .due(today, 5)
        .about(&["email-owner-seven"]),
        todo(
            STUDIO,
            "todo-checkout-alert",
            "Get an alert when orders stop",
            today.past(-4, 10, 45),
            "",
        )
        .due(today, -3)
        .done(today.past(-4, 16, 30))
        .about(&["note-checkout"]),
        todo(
            HOME,
            "todo-call-dad",
            "Call Dad",
            today.past(-2, 8, 40),
            "He said no need. He meant tonight.",
        )
        .due(today, 0)
        .tags(&["family"])
        .about(&["email-dad-garden"]),
        todo(
            HOME,
            "todo-passport-photo",
            "Get a passport photo",
            today.past(-17, 18, 15),
            "For the renewal, after Tokyo. Not the booth at the station again.",
        )
        .due(today, -2),
        todo(
            HOME,
            "todo-dad-gift",
            "Buy the good secateurs",
            today.past(-8, 9, 41),
            "",
        )
        .due(today, 12)
        .tags(&["gift", "family"])
        .about(&["event-dad-birthday"])
        .mentions(&["note-dad-birthday"]),
        todo(
            HOME,
            "todo-plants",
            "Ask next door to water the plants",
            today.past(-7, 21, 35),
            "The fern likes to be ignored. Tell them that.",
        )
        .due(today, 5),
    ]
}

fn file(id: &str, title: &str, author: Person, edited_ms: i64, file: FileRef) -> Draft {
    let body = ItemBody::File(FileRef {
        author: Some(author),
        ..file
    });
    Draft::new(id, title, edited_ms, body)
}

/// Zero pages for formats that have none.
fn document(format: &str, extension: &str, size_kb: u64, pages: u32, summary: &str) -> FileRef {
    FileRef {
        format: format.into(),
        extension: extension.into(),
        size_bytes: size_kb * 1_000,
        summary: summary.into(),
        pages: (pages > 0).then_some(pages),
        author: None,
        cover: None,
    }
}

impl Draft {
    fn started(mut self, at_ms: i64) -> Self {
        self.0.created_ms = at_ms;
        self
    }

    fn cover(mut self, picture: &str) -> Self {
        if let ItemBody::File(file) = &mut self.0.body {
            file.cover = Some(picture.into());
        }
        self
    }
}

pub(super) fn files(today: &Today) -> Vec<Draft> {
    vec![
        file(
            "file-tokyo-deck",
            "Moth, Tokyo launch",
            you(),
            today.past(-2, 17, 12),
            document(
                "Keynote deck",
                "key",
                48_300,
                24,
                "24 slides for the launch at Kura Hall: the idea, the making, the evening and \
                 how to order.",
            ),
        )
        .started(today.past(-21, 9, 50))
        .cover("media-moth-01.webp")
        .tags(&["moth", "launch", "tokyo", "presentation"])
        .about(&["event-moth-launch"])
        .mentions(&["note-launch-talk"]),
        file(
            "file-studio-deck",
            "Small Hours, studio deck",
            you(),
            today.past(-70, 15, 40),
            document(
                "Keynote deck",
                "key",
                31_700,
                18,
                "Who we are and what we have made. For people who have never heard of us.",
            ),
        )
        .started(today.past(-88, 11, 0))
        .cover("media-study-01.webp")
        .tags(&["studio", "credentials", "presentation"]),
        file(
            "file-launch-budget",
            "Launch budget",
            noor(),
            today.past(-2, 17, 40),
            document(
                "Spreadsheet",
                "xlsx",
                86,
                0,
                "What the evening costs. $1,140 under if the lamps travel together, about \
                 $1,800 over if they don't.",
            ),
        )
        .started(today.past(-45, 10, 30))
        .tags(&["launch", "budget", "money"])
        .about(&["event-moth-launch"]),
        file(
            "file-kura-contract",
            "Kura Hall contract",
            kenji(),
            today.past(-34, 8, 5),
            document(
                "PDF",
                "pdf",
                412,
                11,
                "Both rooms from 17:00 to 22:00 on the night. Final numbers are due eight days \
                 before.",
            ),
        )
        .tags(&["venue", "contract", "launch"])
        .about(&["event-moth-launch"]),
        file(
            "file-kura-floorplan",
            "Kura Hall floor plan",
            kenji(),
            today.past(-33, 8, 30),
            document(
                "PDF",
                "pdf",
                1_940,
                2,
                "The main room for 80, the second room for 40, the doors, and all six sockets.",
            ),
        )
        .tags(&["venue", "launch"])
        .about(&["event-moth-launch", "event-kura-setup"]),
        file(
            "file-press-kit",
            "Moth press kit",
            you(),
            today.past(-4, 18, 25),
            document(
                "Zip folder",
                "zip",
                164_000,
                0,
                "The story in three lengths, sizes, price and pictures. For anyone who writes \
                 about the lamp.",
            ),
        )
        .started(today.past(-19, 14, 0))
        .tags(&["press", "moth"])
        .about(&["event-moth-launch"])
        .mentions(&["media-moth-01", "media-moth-05"]),
        file(
            "file-hinge-drawing",
            "Hinge drawing, revision F",
            theo(),
            today.past(-26, 21, 15),
            document(
                "Technical drawing",
                "pdf",
                730,
                3,
                "The brass hinge at full size: two positions, one pin, one screw.",
            ),
        )
        .tags(&["moth", "hinges", "brass"]),
        file(
            "file-care-card",
            "Moth care card",
            you(),
            today.past(-17, 16, 50),
            document(
                "PDF",
                "pdf",
                280,
                2,
                "How to dust paper, what to do with a dent, and when to leave it alone.",
            ),
        )
        .tags(&["moth", "print"]),
        file(
            "file-preorder-list",
            "Preorder list",
            noor(),
            today.past(-1, 18, 0),
            document(
                "Spreadsheet",
                "xlsx",
                148,
                0,
                "Everyone who has ordered a Moth, where it goes, and what they wrote in the \
                 message box.",
            ),
        )
        .started(today.past(-89, 9, 0))
        .tags(&["moth", "sales", "customers"])
        .about(&["metric-preorders"]),
        file(
            "file-brand-notes",
            "Small Hours, how we sound",
            you(),
            today.past(-52, 13, 35),
            document(
                "Document",
                "docx",
                95,
                6,
                "Brand notes. Our colours, our two typefaces, and mostly what to leave out.",
            ),
        )
        .tags(&["studio", "brand"]),
    ]
}

/// When something starts and ends, in local hours and minutes of a day.
type Hours = ((i64, i64), (i64, i64));

fn event(today: &Today, id: &str, title: &str, day: i64, hours: Hours, detail: &str) -> Draft {
    let ((from, from_minute), (to, to_minute)) = hours;
    let body = ItemBody::Event(Event {
        start_ms: today.at(day, from, from_minute),
        end_ms: today.at(day, to, to_minute),
        place: None,
        people: Vec::new(),
        detail: Some(detail.into()),
    });
    Draft::new(id, title, today.past(-30, 9, 0), body)
}

impl Draft {
    fn event(mut self, change: impl FnOnce(&mut Event)) -> Self {
        if let ItemBody::Event(event) = &mut self.0.body {
            change(event);
        }
        self
    }

    fn place(self, place: &str) -> Self {
        self.event(|event| event.place = Some(place.into()))
    }

    fn with(self, people: Vec<Person>) -> Self {
        self.event(|event| event.people = people)
    }
}

pub(super) fn events(today: &Today) -> Vec<Draft> {
    vec![
        event(
            today,
            "event-priya-coffee",
            "Coffee with Priya",
            -4,
            ((9, 0), (9, 45)),
            "Numbers, Kyoto, and whether we're sleeping.",
        )
        .with(vec![priya()])
        .place("The corner place")
        .mentions(&["metric-preorders"]),
        event(
            today,
            "event-noor-checkin",
            "Check-in with Noor",
            0,
            ((10, 0), (10, 30)),
            "Headcount, hinges, who carries what.",
        )
        .with(vec![noor()])
        .place("Studio")
        .mentions(&["todo-headcount", "email-brass-delay", "file-launch-budget"]),
        event(
            today,
            "event-theo-call",
            "Call with Theo",
            0,
            ((14, 30), (15, 0)),
            "Fly the 40 or wait for all 100. Decide before five.",
        )
        .updated(today.past(0, 7, 5))
        .with(vec![theo()])
        .about(&["email-brass-delay"])
        .mentions(&["file-hinge-drawing"]),
        event(
            today,
            "event-ines-prints",
            "Look at prints with Ines",
            1,
            ((16, 0), (17, 0)),
            "Two big ones for the hall. Bring the measurements.",
        )
        .with(vec![ines()])
        .place("Ines's studio")
        .mentions(&["media-moth-03", "media-moth-05"]),
        event(
            today,
            "event-dentist",
            "Dentist",
            2,
            ((9, 20), (10, 0)),
            "Check-up with Dr Amsel. Ten minutes early.",
        )
        .place("Harbour Lane Dental")
        .tags(&["health"]),
        event(
            today,
            "event-saoirse-call",
            "Call with Saoirse",
            3,
            ((11, 0), (11, 20)),
            "The quote, and which picture goes first.",
        )
        .with(vec![saoirse()])
        .about(&["email-press-embargo"])
        .mentions(&["note-press-quote"]),
        event(
            today,
            "event-evening-plan",
            "Walk through the evening",
            4,
            ((15, 0), (16, 0)),
            "Doors, talk, lights out, food. In that order.",
        )
        .with(vec![noor()])
        .place("Studio")
        .about(&["event-moth-launch"])
        .mentions(&["note-launch-talk"]),
        event(
            today,
            "event-flight-tokyo",
            "Flight to Tokyo",
            6,
            ((11, 40), (25, 30)),
            "TN 204, seat 31A. Two lamps in hand luggage.",
        )
        .with(vec![noor()])
        .tags(&["travel", "tokyo"])
        .mentions(&["email-flight-confirm", "note-packing"]),
        event(
            today,
            "event-kura-setup",
            "Set up at Kura Hall",
            8,
            ((10, 0), (17, 0)),
            "Lamps, long cables, no tape on the posts.",
        )
        .with(vec![noor(), kenji()])
        .place("Kura Hall, Tokyo")
        .tags(&["launch", "venue"])
        .mentions(&["file-kura-floorplan", "note-kura-visit"])
        .part_of("event-moth-launch"),
        event(
            today,
            "event-moth-launch",
            "Moth launch night",
            9,
            ((18, 30), (21, 0)),
            "Shoes off, lights down at seven, and then the lamps on their own.",
        )
        .with(vec![noor(), kenji(), theo(), ines(), saoirse()])
        .place("Kura Hall, Tokyo")
        .tags(&["launch", "tokyo", "moth"])
        .mentions(&["file-tokyo-deck", "note-launch-talk"]),
        event(
            today,
            "event-dinner",
            "Dinner, all of us",
            10,
            ((19, 0), (21, 30)),
            "No laptops. Kenji is choosing the place.",
        )
        .with(vec![noor(), kenji(), theo(), ines()])
        .place("Tokyo"),
        event(
            today,
            "event-flight-home",
            "Flight home",
            11,
            ((17, 5), (29, 45)),
            "TN 205. Something with a murder in it.",
        )
        .with(vec![noor()])
        .tags(&["travel"])
        .mentions(&["note-reading"]),
        event(
            today,
            "event-dad-birthday",
            "Dad's birthday lunch",
            14,
            ((13, 0), (16, 0)),
            "He knows. Act surprised that he's surprised.",
        )
        .with(vec![dad()])
        .place("Aunt Rosa's")
        .tags(&["family", "birthday"])
        .mentions(&["note-dad-birthday"]),
    ]
}
