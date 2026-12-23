use akash_proto::{Email, Importance, ItemBody, Person};

use super::{
    Draft, dad, ines, kenji, metrics, noor, person, priya, prose, saoirse, theo,
    today::{FRIDAY, Today},
    visit, you,
};

const FINAL_SHOTS: [&str; 6] = [
    "media-moth-01",
    "media-moth-02",
    "media-moth-03",
    "media-moth-04",
    "media-moth-05",
    "media-moth-06",
];

pub(super) fn all(today: &Today) -> Vec<Draft> {
    let mut mail = pressing(today);
    mail.extend(studio(today));
    mail.extend(family(today));
    mail.extend(quiet(today));
    mail
}

fn mail(id: &str, subject: &str, from: Person, sent_ms: i64, gist: &str, text: &str) -> Draft {
    let body = ItemBody::Email(Email {
        from,
        to: vec![you()],
        gist: gist.into(),
        text: prose(text),
        sent_ms,
        unread: false,
        needs_reply: false,
        importance: Importance::Normal,
        thread: None,
    });
    Draft::new(id, subject, sent_ms, body)
}

/// The four that matter now.
fn pressing(today: &Today) -> Vec<Draft> {
    let friday = if today.weekday(-1) == FRIDAY {
        "next Friday"
    } else {
        "Friday"
    };
    vec![
        mail(
            "email-venue-headcount",
            "Final headcount for the second room",
            kenji(),
            today.past(0, 6, 40),
            "Kenji needs the final headcount by tomorrow at 18:00, or he has to release \
             the second room.",
            "Hello,

            The hall is asking me for your final number. With up to 80 guests we are
            comfortable in the main room. Above 80 we need the second room as well, and I
            am holding it for you until tomorrow at 18:00. After that it goes back on the
            calendar, and there is a wedding party very keen to have it.

            So: how many people, including you and Noor?

            If you are between two numbers, please tell me the larger one. Too many chairs
            is an easy problem.

            Kenji

            P.S. The evening light now reaches the back wall at 17:50. I thought you would
            like to know.",
        )
        .matters_now()
        .unread()
        .needs_reply()
        .thread("kura-hall")
        .tags(&["launch", "venue"])
        .about(&["event-moth-launch"])
        .mentions(&[
            "file-kura-contract",
            "file-kura-floorplan",
            "todo-headcount",
        ]),
        mail(
            "email-brass-delay",
            "Brass hinges, four days late",
            theo(),
            today.past(0, 6, 55),
            "The hinges are four days late. Theo needs a yes or no today on flying the 40 \
             finished lamps ahead.",
            &format!(
                "Bad news first. The foundry pushed the hinges to {hinges}. That's four days
                late and I don't expect them to be early.

                Good news: 40 lamps are finished, tested and boxed. They ran three nights
                straight and none of them drifted.

                So, two options.

                1. Fly the 40 now. They land {early}. The other 60 follow after the launch.
                2. Wait and send all 100 together. They'd land on {late}, the day you set
                up. If anything slips we have no lamps.

                I'd fly the 40. But it's your money. I need a yes or no before the courier
                closes at five.

                Theo",
                hinges = today.weekday_name(4),
                early = today.weekday_name(3),
                late = today.date(8),
            ),
        )
        .matters_now()
        .unread()
        .needs_reply()
        .thread("brass-hinges")
        .tags(&["moth", "hinges", "shipping"])
        .about(&["file-hinge-drawing"])
        .mentions(&["note-hinge-ideas", "event-theo-call", "email-freight-quote"]),
        mail(
            "email-press-embargo",
            "Moth in the next issue (three images, one quote)",
            saoirse(),
            today.past(-1, 16, 20),
            &format!(
                "Slow Objects is giving Moth two pages. Saoirse needs three images and a \
                 quote by {friday}."
            ),
            &format!(
                "It's happening. Moth gets two pages in the next issue, right after a piece
                on a man who repairs church windows. You'll like the company.

                What I need from you by {friday}:

                - three images, at least 3000 px on the long side. One with the lamp off,
                please. Everyone sends them glowing.
                - one quote, two or three sentences, about why a lamp should follow the day
                at all. Say it the way you said it on the phone, not the way it is on the
                website.

                It's embargoed until your launch night, so nothing on socials before then,
                from you or from us.

                Saoirse"
            ),
        )
        .matters_now()
        .needs_reply()
        .thread("slow-objects")
        .tags(&["press", "moth"])
        .about(&FINAL_SHOTS)
        .mentions(&["file-press-kit", "todo-press-images", "event-moth-launch"]),
        mail(
            "email-investor-note",
            "Those preorder numbers",
            priya(),
            today.past(-1, 18, 5),
            "Priya loves the preorder numbers and offers to introduce you to a shop in \
             Kyoto. No reply needed.",
            &format!(
                "I read the numbers twice, then I read them to my husband, who did not ask.

                {preorders} preorders and the doors aren't open yet. That is not a nice
                start, that is a business. Well done, both of you.

                One thing, no rush. A friend runs a small shop in Kyoto, two floors, very
                good taste and very slow to say yes. She saw the lamp on my desk and asked
                who made it. I'd be glad to introduce you after Tokyo, when you've slept.

                Nothing to do here. Go and launch your lamp.

                Priya",
                preorders = metrics::preorders_until(-2),
            ),
        )
        .matters_now()
        .tags(&["investor", "retail"])
        .about(&["metric-preorders"])
        .mentions(&["event-moth-launch"]),
    ]
}

fn studio(today: &Today) -> Vec<Draft> {
    vec![
        mail(
            "email-ines-picks-1",
            "Moth, first selects",
            ines(),
            today.past(-5, 22, 40),
            "Ines sent her first picks from the lamp shoot, with her invoice.",
            "Okay. 214 frames, and I'm in love with maybe nine of them.

            They're in the folder, numbered. Look at them small first, then big. If it
            doesn't work at the size of a stamp it doesn't work.

            My favourite is the window at dusk, because you can't tell if the light is
            coming from the lamp or the sky. That's the whole point of the thing, no?

            Invoice is at the bottom, sorry, boring.

            Ines",
        )
        .thread("moth-selects")
        .tags(&["photos", "moth", "invoice"])
        .attaches(&["media-moth-01", "media-moth-05", "media-moth-06"])
        .mentions(&["todo-invoice-ines"]),
        mail(
            "email-ines-picks-2",
            "Re: Moth, first selects",
            ines(),
            today.past(-3, 9, 15),
            "Ines agrees on the hinge picture and wants to reshoot the paper grain.",
            "Yes to the hinge one. I went closer than you asked and I'm not sorry, you can
            see the brush marks in the brass.

            No to the one with the books. It looks like an advert for books.

            I'll do the paper grain again tomorrow, the sun was too high and it went flat.",
        )
        .thread("moth-selects")
        .tags(&["photos", "moth"])
        .attaches(&["media-moth-02"])
        .follows("email-ines-picks-1"),
        mail(
            "email-ines-picks-3",
            "Re: Moth, first selects",
            ines(),
            today.past(-1, 21, 32),
            "The final six pictures are ready, including one with the lamp off.",
            "Final six are up. The new paper one is so much better, you can almost feel it.

            I also added one with the lamp off. I know, I know. But off, it looks like it's
            sleeping, and then the others make sense.

            Invoice is with the first email, whenever you get a minute :)",
        )
        .thread("moth-selects")
        .tags(&["photos", "moth"])
        .attaches(&["media-moth-03", "media-moth-04"])
        .mentions(&["todo-invoice-ines"])
        .follows("email-ines-picks-2"),
        mail(
            "email-noor-budget",
            "Budget, the honest version",
            noor(),
            today.past(-2, 17, 48),
            "You are $1,140 under budget if the lamps travel together, about $1,800 over \
             if they don't.",
            "Updated the sheet. Short version:

            - we're $1,140 under, if all the lamps travel together
            - we're about $1,800 over, if we split the shipment
            - the flowers are gone. sorry. nobody will miss the flowers

            The deck looks great by the way. Slide 9 says 'sunlit' three times. I counted.

            N",
        )
        .tags(&["launch", "budget", "money"])
        .attaches(&["file-launch-budget"])
        .mentions(&["file-tokyo-deck"]),
        mail(
            "email-noor-slow-objects",
            "what happened tonight",
            noor(),
            today.past(metrics::LINK_DAY, 23, 6),
            "The evening Slow Objects linked to Moth became the best day for preorders so \
             far.",
            "Are you awake? Slow Objects linked to us at six and the counter has not stopped.

            58 today. FIFTY-EIGHT. I thought the page was broken and refreshed it until I
            was part of the problem.

            Go to sleep. I'll watch it for both of us.

            N",
        )
        .tags(&["moth", "sales"])
        .about(&["metric-preorders"])
        .mentions(&["email-saoirse-link", "metric-visits"]),
        mail(
            "email-checkout-fixed",
            "Checkout is back",
            noor(),
            today.past(-5, 20, 12),
            "Checkout works again after two days of refusing addresses with an apartment \
             number.",
            "Found it. The payment form was rejecting every address with an apartment number
            in it. Two days of that. I feel sick.

            It's fixed and I ordered a lamp to apartment 4B to prove it.

            I've written to everyone who got stuck. Eleven of them have already come back.

            N",
        )
        .tags(&["checkout", "website"])
        .about(&["metric-conversion"])
        .mentions(&["note-checkout"]),
        mail(
            "email-theo-dusk-curve",
            "Firmware 1.0, done",
            theo(),
            today.past(-6, 19, 55),
            "The lamp's software is finished: it reads the sky every 40 seconds and moves \
             too slowly to see.",
            "It's done. Version 1.0. Don't ask me for a 1.1.

            The lamp now reads the sky every 40 seconds and moves so slowly you won't see it
            happen. If you can see it move, it's a bug. Tell me.

            At dusk it takes 26 minutes to go from window white to the warm end. I sat and
            watched it four times. I'm told this is called relaxing.

            Theo",
        )
        .tags(&["moth", "firmware"]),
        mail(
            "email-kenji-visit",
            "After your visit",
            kenji(),
            today.past(visit(today) + 1, 10, 20),
            "Kenji asks guests to take off their shoes, and offers to open a small extra \
             room on the night.",
            "Thank you for coming all this way. Two notes while I remember them.

            The floor is 140 years old, so we ask guests to take off their shoes. Please
            tell them in the invitation. People with holes in their socks like to be warned.

            You asked about the small room behind the sliding doors. It is usually closed,
            but it has the best shadows in the building. I could open it for you on the
            night.

            Kenji",
        )
        .thread("kura-hall")
        .tags(&["venue", "tokyo"])
        .about(&["note-kura-visit"])
        .mentions(&["media-kura-02", "media-kura-03"]),
        mail(
            "email-saoirse-link",
            "You're in tonight's letter",
            saoirse(),
            today.past(metrics::LINK_DAY, 16, 45),
            "Slow Objects is linking to Moth in tonight's letter to its readers.",
            "Quick one. I put Moth in tonight's letter to readers, just a picture and two
            lines. It goes out at six.

            You may want to check your website is feeling strong.

            S.",
        )
        .thread("slow-objects")
        .tags(&["press", "website"])
        .about(&["metric-visits"]),
        mail(
            "email-owner-seven",
            "Lamp no. 7",
            person("Wanda Okoro", "wanda@okoro.example", "Owns lamp no. 7"),
            today.past(-8, 11, 27),
            "Wanda has lived with one of the first lamps for two weeks and has only one \
             complaint.",
            "I have number seven of the first ten, and you asked us to write after two weeks.

            I forget it is there, which I think is what you wanted. I only notice that I have
            stopped turning on the big light. My daughter says goodnight to it.

            One complaint. The cable is too short for people who live in old houses.

            Wanda Okoro",
        )
        .tags(&["owners", "moth", "reviews"])
        .about(&["metric-rating"]),
        mail(
            "email-freight-quote",
            "Quote: 40 cartons by air to Tokyo",
            person(
                "Gull & Gale Freight",
                "quotes@gullandgale.example",
                "Courier",
            ),
            today.past(-1, 15, 12),
            "Flying 40 lamps to Tokyo costs $2,960, collected the same day if booked by \
             17:00.",
            "Thank you for your enquiry.

            40 cartons by air to Tokyo, door to door: $2,960, insurance included. Three days
            from collection to delivery.

            Book before 17:00 and we collect the same afternoon, any day of the week. The
            price holds for seven days.

            Gull & Gale Freight",
        )
        .tags(&["shipping", "launch"])
        .mentions(&["file-launch-budget"]),
    ]
}

fn family(today: &Today) -> Vec<Draft> {
    vec![
        mail(
            "email-dad-garden",
            "The beans are up",
            dad(),
            today.past(-2, 8, 20),
            "Dad's beans are up, and the lamp on his kitchen table works.",
            "Hello love,

            The beans are up, all but two. I tried to put a photo of them here. If it hasn't
            come through, picture some beans. I also have one of the fox, who I believe is
            responsible for the two.

            It finally rained, so I did the shed roof.

            Your lamp is on the kitchen table. It went orange at half past six, all by
            itself, and so did the teapot. Very good.

            No need to write back, I know you're busy. Ring me when you're not.

            Dad",
        )
        .tags(&["family", "garden"])
        .mentions(&["todo-call-dad"]),
        mail(
            "email-dad-lunch",
            "Is there a lunch?",
            dad(),
            today.past(-9, 18, 34),
            "Dad has worked out that there is a birthday lunch.",
            &format!(
                "Rosa tells me nothing at all is happening on {lunch}, which is how I know
                that something is.

                I know nothing about it. What should I wear?

                Dad",
                lunch = today.date(14),
            ),
        )
        .tags(&["family", "birthday"])
        .about(&["event-dad-birthday"])
        .mentions(&["note-dad-birthday"]),
    ]
}

/// Letters, receipts and confirmations.
fn quiet(today: &Today) -> Vec<Draft> {
    let mail = vec![
        mail(
            "email-flight-confirm",
            "Your booking to Tokyo is confirmed",
            person("Tern Airways", "bookings@ternairways.example", "Airline"),
            today.past(-24, 13, 2),
            &format!(
                "Your flight to Tokyo leaves on {} at 11:40, seat 31A.",
                today.date(6)
            ),
            &format!(
                "Thank you for flying with Tern.

                - TN 204 to Tokyo, {weekday} {date} at 11:40
                - seat 31A, by the window
                - one bag, up to 23 kg

                Please be at the airport two and a half hours before departure.

                Tern Airways",
                weekday = today.weekday_name(6),
                date = today.date(6),
            ),
        )
        .tags(&["travel", "tokyo", "flight"])
        .about(&["event-flight-tokyo"]),
        mail(
            "email-guesthouse",
            "Four nights with us",
            person(
                "Minamo Guesthouse",
                "stay@minamo.example",
                "Guesthouse, Tokyo",
            ),
            today.past(-15, 7, 48),
            &format!(
                "Your room in Tokyo is booked for four nights from {}.",
                today.date(7)
            ),
            &format!(
                "We are happy to have you with us for four nights, from {arrive} to {leave}.

                The front door is low, please mind your head. Breakfast is rice, fish and
                soup, or toast if you ask the day before.

                If your flight is late, do not hurry. Someone is always awake.

                Minamo Guesthouse",
                arrive = today.date(7),
                leave = today.date(11),
            ),
        )
        .tags(&["travel", "tokyo", "hotel"])
        .mentions(&["event-flight-tokyo"]),
        mail(
            "email-paper-shipped",
            "Your paper has left the mill",
            person("Mizube Paper", "orders@mizubepaper.example", "Paper mill"),
            today.past(-3, 6, 15),
            "120 sheets of lampshade paper are on their way.",
            "Your order left us this morning.

            120 sheets, 52 gsm, off-white. It was made on a cold morning, which is good for
            paper. Please let it rest flat for two days before you fold it.

            Mizube Paper",
        )
        .tags(&["shipping", "paper"]),
        mail(
            "email-receipt-cards",
            "Receipt for order 1182",
            person(
                "Gable Street Press",
                "hello@gablestreetpress.example",
                "Printer",
            ),
            today.past(-16, 14, 9),
            "500 care cards, paid in full: $214.00.",
            "Paid, thank you.

            500 care cards, uncoated, two colours: $214.00

            Ready to collect on Thursday after ten. The door sticks. Push.

            Gable Street Press",
        )
        .tags(&["receipt", "print"])
        .about(&["file-care-card"]),
        mail(
            "email-dentist-reminder",
            &format!("Reminder: {} at 09:20", today.weekday_name(2)),
            person(
                "Harbour Lane Dental",
                "desk@harbourlanedental.example",
                "Dentist",
            ),
            today.past(-1, 9, 0),
            &format!("You see Dr Amsel on {} at 09:20.", today.weekday_name(2)),
            &format!(
                "This is a reminder of your check-up with Dr Amsel on {weekday} {date} at
                09:20. Please come ten minutes early.

                If you can't make it, call us the day before.

                Harbour Lane Dental",
                weekday = today.weekday_name(2),
                date = today.date(2),
            ),
        )
        .unread()
        .tags(&["health"])
        .about(&["event-dentist"]),
        mail(
            "email-letter-long-shadow",
            "No. 118: In praise of the north window",
            person(
                "The Long Shadow",
                "letters@thelongshadow.example",
                "Newsletter",
            ),
            today.past(-1, 6, 30),
            "This week's letter about light, on why painters liked north windows.",
            "Good morning.

            Painters liked a north window because nothing happens in it. No sunbeam crosses
            the floor, no one squints. The light at ten is the light at three, and a face
            stays the same face all day.

            I have worked beside one for eleven years and I would like to complain. Nothing
            happens in it. By four I no longer know what day it is.

            So this week, a small experiment: move your chair until the sun can find you
            once a day. Write and tell me when it does.

            The Long Shadow, sent weekly to people who look up",
        )
        .unread()
        .tags(&["newsletter", "light"]),
        mail(
            "email-letter-two-desks",
            "When to say no to a shop",
            person("Two Desks", "post@twodesks.example", "Newsletter"),
            today.past(-4, 7, 0),
            "A letter for small studios about turning down a retailer.",
            "A big shop wrote to us last spring. They wanted three hundred stools by autumn,
            at half the price, in a grey we don't make.

            We said no, and then we worried about it for a month. Here is what we would tell
            ourselves now.

            - ask who will answer when one breaks. if it's you, it's your price
            - a shop that loves the thing will wait for the thing
            - count the evenings, not only the money

            Next time: what we said yes to instead.

            Two Desks",
        )
        .unread()
        .tags(&["newsletter", "retail"]),
    ];
    mail.into_iter().map(Draft::quiet).collect()
}
