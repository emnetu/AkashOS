use akash_proto::{ItemBody, Note};

use super::{Draft, prose, today::Today, visit};

fn note(id: &str, title: &str, written_ms: i64, text: &str) -> Draft {
    let body = ItemBody::Note(Note { text: prose(text) });
    Draft::new(id, title, written_ms, body)
}

pub(super) fn all(today: &Today) -> Vec<Draft> {
    vec![
        note(
            "note-launch-talk",
            "Opening words for Kura Hall",
            today.past(-11, 21, 10),
            "Thank you for taking off your shoes.

            I want to start with something small. When I was a child my dad would come in
            from the garden and turn on the kitchen light, and the evening would stop. Every
            time. One click and it was just night.

            Moth doesn't do that. It watches the window. When the day goes, it goes too, a
            little slower, so you can finish your sentence.

            It is paper, brass and a lot of patience, most of it Theo's.

            In a moment we'll turn everything off. Give it a minute. Your eyes will do the
            rest.

            - cut this to two minutes
            - thank Kenji by name, and the floor
            - don't explain the sensor. nobody has ever been moved by a sensor",
        )
        .updated(today.past(-3, 22, 5))
        .tags(&["launch", "talk", "speech"])
        .about(&["event-moth-launch"])
        .mentions(&["file-tokyo-deck", "todo-launch-talk"]),
        note(
            "note-hinge-ideas",
            "Hinge, what next",
            today.past(-25, 16, 30),
            "Rev F works but it squeaks below about 5 degrees. Theo says nobody keeps a lamp
            in a fridge.

            - softer brass on the pin, so it wears in instead of wearing out
            - two positions you can feel, not three
            - hide the screw or be proud of it. proud, I think
            - ask the foundry about leaving the cast skin on. it looks like bark

            For the next batch: a second foundry. One supplier is no supplier.",
        )
        .updated(today.past(-7, 17, 45))
        .tags(&["moth", "hinges", "ideas"])
        .about(&["file-hinge-drawing"])
        .mentions(&["todo-second-foundry"]),
        note(
            "note-kura-visit",
            "Kura Hall, first visit",
            today.past(visit(today), 19, 20),
            "Kenji met us at the gate with umbrellas, one each, already open.

            - old storehouse, timber frame, smells of cedar and rain
            - main room takes 80 standing. The second room takes 40 more and is darker,
            better for the lamp
            - only six sockets. bring long cables in a colour that isn't orange
            - light comes in low from the west until about six and walks along the floor
            - no tape on the posts. fishing line is fine

            Put one lamp at the end of the corridor, alone, already on. Let people find it.",
        )
        .tags(&["venue", "tokyo", "launch"])
        .about(&["event-moth-launch"])
        .mentions(&[
            "media-kura-01",
            "media-kura-02",
            "media-kura-03",
            "media-kura-04",
            "file-kura-floorplan",
        ]),
        note(
            "note-pricing",
            "Why 240",
            today.past(-48, 11, 15),
            "Paper 18, brass 31, electronics 44, hands 52, box and cards 9. So 154 before
            anyone eats.

            At 240 we keep 86 a lamp. At 320 we'd keep more and sell to people who don't turn
            lamps on.

            Priya asked if it's too cheap. Maybe. But I want my dad to think it's expensive
            and buy it anyway.

            Hold 240 through the first thousand. Then look again, honestly.",
        )
        .tags(&["moth", "price", "money"])
        .about(&["metric-revenue"]),
        note(
            "note-dad-birthday",
            "Dad's birthday",
            today.past(-13, 20, 0),
            &format!(
                "Lunch on {lunch}, one o'clock. He knows. He's pretending he doesn't.

                - good secateurs. he keeps borrowing next door's
                - lemon cake, not chocolate. he says he likes chocolate. he doesn't
                - ask Aunt Rosa for the photo of him with the marrow

                Call him before the trip. Not from the airport.",
                lunch = today.date(14),
            ),
        )
        .updated(today.past(-8, 9, 40))
        .tags(&["family", "birthday", "gift"])
        .about(&["event-dad-birthday"])
        .mentions(&["todo-dad-gift", "todo-call-dad"]),
        note(
            "note-reading",
            "To read, honestly this time",
            today.past(-37, 22, 50),
            "- A Short History of Dusk. halfway, slow in the good way
            - The Borrowed Window. for the train, Ines says skip chapter four
            - Paper Remembers. reread the folding part before the next shade
            - something with a murder in it, for the flight",
        )
        .updated(today.past(-10, 23, 15))
        .tags(&["books", "reading"]),
        note(
            "note-guest-list",
            "Who's coming",
            today.past(-22, 15, 0),
            "Yes so far: 86, with us two.

            No answer yet: 14. Half of those will come and not say so.

            Kura Hall's main room stops at 80, so we need the second room. Tell Kenji 95?

            - Saoirse plus one
            - Priya, if she can move the board meeting
            - six from the paper mill. they are bringing their own slippers
            - the neighbour who kept taking in our parcels",
        )
        .updated(today.past(-1, 19, 25))
        .tags(&["launch", "guests"])
        .about(&["event-moth-launch"])
        .mentions(&["todo-headcount"]),
        note(
            "note-packing",
            "Packing for Tokyo",
            today.past(-7, 21, 30),
            "- two lamps in hand luggage, in case the rest don't make it
            - spare hinges, the small screwdriver, the smaller screwdriver
            - long cables, any colour but orange
            - socks without holes. everyone will see them
            - care cards, 150
            - the talk, printed. phones die",
        )
        .updated(today.past(-2, 22, 20))
        .tags(&["travel", "tokyo", "launch"])
        .about(&["event-flight-tokyo"])
        .mentions(&["file-care-card", "note-launch-talk"]),
        note(
            "note-checkout",
            "What broke in checkout",
            today.past(-4, 10, 30),
            &format!(
                "Two days, {first} and {second}. The form refused any address with an apartment
                number or a slash in it.

                About 40 orders lost. Eleven came back after Noor wrote to them.

                We found out from a customer, not from an alert. That's the part to fix.

                From now on, test every release with the ugliest address we know.",
                first = today.weekday_name(-6),
                second = today.weekday_name(-5),
            ),
        )
        .tags(&["checkout", "website"])
        .about(&["metric-conversion"])
        .mentions(&["todo-checkout-alert"])
        .follows("email-checkout-fixed"),
        note(
            "note-press-quote",
            "A line for Saoirse",
            today.past(-1, 20, 45),
            r#"Trying to say it the way I said it on the phone.

            - "Most lamps end the day. We wanted one that goes along with it."
            - "You shouldn't notice it changing. You should notice that you're calm."
            - "It's paper and brass, and it pays attention to the window."

            First one. Maybe the first and the third. Not the second, it sounds like a spa."#,
        )
        .tags(&["press", "quote", "moth"])
        .about(&["email-press-embargo"]),
        note(
            "note-after-moth",
            "After Moth",
            today.past(-14, 23, 40),
            "Not yet, but:

            - a smaller one, for a shelf. call it Midge?
            - a clock that only knows morning, afternoon and evening
            - repairs as a product. send us your broken lamp, any lamp
            - a month off. write that one down properly",
        )
        .tags(&["ideas"]),
    ]
}
