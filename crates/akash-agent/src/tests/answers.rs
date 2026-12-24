//! What has to hold for every answer, and a few answers in full.

use akash_proto::*;

use super::{
    requests::cases,
    view,
    world::{TODAY, planted, world},
};
use crate::{
    gather::{Answer, world::World},
    intent::Day,
};

fn ask(world: &std::sync::Arc<World>, request: &str) -> Answer {
    Answer::read(world, request, TODAY, None)
}

#[test]
fn evidence_for_the_subject_does_not_establish_a_different_fact() {
    let world = world(TODAY);
    for q in [
        "Did I get an email from Dad about invoices?",
        "Open tasks about the coffee receipt",
        "Is there a task for paying for the train?",
        "Is Theo free tomorrow morning?",
        "Who has opened my email?",
        "Did somebody open the notes from the hall?",
        "Did Kenji read the email?",
        "What is Theo's phone number?",
        "When does the Kura Hall contract expire?",
        "What time does the shop open?",
        "Did the studio close early?",
        "Is the dentist open?",
        "Can I smoke in the hall?",
        "What size are my shoes?",
        "Who took the picture on the hillside?",
    ] {
        let answer = ask(&world, q);
        assert!(answer.plan().is_none(), "{q}: {:?}", answer.plan());
        assert!(answer.stays_local() && answer.hits.is_empty(), "{q}");
        assert!(answer.followups().is_empty(), "{q}");
        let glance = Answer::glance(&world, q, TODAY, None, 1);
        assert_eq!(
            glance.headline.as_deref(),
            Some(answer.notice().title.as_str()),
            "{q}"
        );
        assert!(
            glance.hits.is_empty() && glance.suggestions.is_empty() && glance.offers.is_empty(),
            "{q}"
        );
    }
}

#[test]
fn evidence_for_a_field_or_literal_mention_is_enough() {
    let world = world(TODAY);
    for (q, id, text) in [
        ("When do we fly back?", "event-flight-home", "11:10"),
        (
            "Unread emails about the dentist",
            "email-dentist-reminder",
            "dentist",
        ),
        (
            "When was the Kura Hall contract edited?",
            "file-kura-contract",
            "19 November",
        ),
        (
            "What time does the loading door shut?",
            "email-kura-loading",
            "11:00",
        ),
        (
            "What is Theo's email address?",
            "email-brass-delay",
            "theo@lindqvist.example",
        ),
        (
            "Do I have mail from Kenji about the headcount?",
            "email-venue-headcount",
            "headcount",
        ),
        (
            "What revision is the hinge drawing?",
            "file-hinge-drawing",
            "Rev F",
        ),
        (
            "The drawing Theo took to revision F",
            "file-hinge-drawing",
            "Rev F",
        ),
        ("Find text about shadows", "note-kura-visit", "shadows"),
        ("What was my reasoning behind 240?", "note-pricing", "240"),
        (
            "What fraction of site visits became preorders?",
            "metric-conversion",
            "daily average",
        ),
    ] {
        let answer = ask(&world, q);
        let view = view(&answer).unwrap_or_else(|| panic!("{q}: {}", answer.notice().title));
        assert_eq!(view.cards[0].items[0].id.as_str(), id, "{q}");
        assert!(
            view.summary.as_deref().is_some_and(|s| s.contains(text)),
            "{q}: {:?}",
            view.summary
        );
        let glance = Answer::glance(&world, q, TODAY, None, 0);
        assert_eq!(
            glance.hits.first().map(|hit| hit.item.id.as_str()),
            Some(id),
            "{q}"
        );
    }
}

fn all() -> impl Iterator<Item = String> {
    let cases = cases(include_str!("requests.txt"), TODAY);
    cases.into_iter().filter_map(|case| {
        let [request] = case.turns.as_slice() else {
            return None;
        };
        Some(request.clone())
    })
}

#[test]
fn every_view_has_one_lead_a_true_length_and_next_steps_that_lead_somewhere() {
    let world = world(TODAY);
    for request in all().step_by(3) {
        let answer = ask(&world, &request);
        let Some(view) = view(&answer) else {
            continue;
        };
        let heroes: Vec<bool> = (view.cards.iter())
            .map(|card| card.emphasis == Emphasis::Hero)
            .collect();
        assert!(heroes[0], "{request}: the first card leads");
        assert!(
            !heroes[1..].contains(&true),
            "{request}: only one card leads"
        );
        let fits = match view.layout {
            Layout::Focus | Layout::Column | Layout::Gallery => view.cards.len() == 1,
            Layout::Split => view.cards.len() == 2,
            Layout::Board => view.cards.len() > 2,
        };
        assert!(
            fits,
            "{request}: {:?} for {}",
            view.layout,
            view.cards.len()
        );
        let summary = view.summary.unwrap_or_default();
        assert!(summary.chars().count() < 260, "{request}: {summary}");
        for next in &view.followups {
            assert_ne!(next.to_lowercase(), request.to_lowercase());
            let led = ask(&world, next);
            assert!(!led.hits.is_empty(), "{request}: \"{next}\" leads nowhere");
        }
    }
}

#[test]
fn what_was_just_asked_is_not_offered_next() {
    let world = world(TODAY);
    let next = view(&ask(&world, "What needs a reply?")).unwrap().followups;
    assert!(!next.is_empty());
    let waiting = "Which emails need a reply?".to_owned();
    assert!(!next.contains(&waiting), "{next:?}");
}

/// The surface tells an opened item by its request, "Open" and the title of the view. Those
/// words have to find it again.
#[test]
fn what_was_opened_is_called_the_same_everywhere_and_found_by_that() {
    let world = world(TODAY);
    let mut lost = vec![];
    for item in &world.items {
        let target = DrillTarget::Item {
            id: item.id.clone(),
        };
        let opened = Answer::open(&world, &target, TODAY, vec![]).unwrap();
        let view = view(&opened).unwrap();
        assert_eq!(view.request, format!("Open {}", view.title));
        let again = ask(&world, &view.request);
        if again.hits.first().map(|hit| &hit.item.id) != Some(&item.id) {
            lost.push(view.request);
        }
    }
    assert!(lost.is_empty(), "{lost:#?}");
}

/// A heading uses words that are on what it heads, and no others.
#[test]
fn headings_say_what_is_there() {
    let world = world(TODAY);
    for (request, title) in [
        ("Which tasks belong to home rather than work?", "Home tasks"),
        ("both decks", "Decks"),
        ("list all pdf files", "PDFs"),
        ("which emails are about the photos of Moth?", "Moth photos"),
        ("small hours", "Small Hours"),
        ("i'm so stressed, which tasks are open", "Tasks"),
        ("tasks for the studio", "Studio tasks"),
        ("launch files", "Launch files"),
    ] {
        let view = view(&ask(&world, request)).unwrap();
        assert_eq!(view.title, title, "{request}");
    }
}

/// Numbers are read from the items, so they follow them.
#[test]
fn counts_follow_the_items() {
    let world = world(TODAY);
    let before = view(&ask(&world, "how many emails need a reply?")).unwrap();
    assert!(before.summary.unwrap().starts_with("Three emails"));
    let mut items = world.items.clone();
    for item in &mut items {
        if let ItemBody::Email(email) = &mut item.body
            && email.from.name.starts_with("Theo")
        {
            email.needs_reply = false;
        }
    }
    let changed = std::sync::Arc::new(World::new(items));
    let after = view(&ask(&changed, "how many emails need a reply?")).unwrap();
    let summary = after.summary.unwrap();
    assert!(summary.starts_with("Two emails"), "{summary}");
}

#[test]
fn what_goes_with_a_letter_starts_with_what_was_written_about_it() {
    let fs = planted(TODAY);
    let world = World::load(&fs, None).unwrap();
    let id = ItemId::from("email-brass-delay");
    let more = fs.related(&id, 16).unwrap();
    let target = DrillTarget::Related { id };
    let view = view(&Answer::open(&world, &target, TODAY, more).unwrap()).unwrap();
    let shown: Vec<&str> = (view.cards.iter())
        .flat_map(|card| card.items.iter().map(|item| item.id.as_str()))
        .collect();
    assert_eq!(
        shown[..3],
        ["note-hinge-ideas", "file-hinge-drawing", "event-theo-call"]
    );
    assert!(shown.len() <= 4, "{shown:?}");
    assert_eq!(
        view.title,
        "What goes with “Hinges are late, need a yes or no”"
    );
    let summary = view.summary.unwrap();
    assert!(
        summary.starts_with("“Hinge ideas”, “Hinge drawing, rev F”"),
        "{summary}"
    );
    assert!(!summary.contains("tin"), "{summary}");
}

/// A word in common is not enough: a flight to Paris is not the one to Tokyo.
#[test]
fn what_cannot_be_done_is_said_and_only_what_was_named_is_shown() {
    let world = world(TODAY);
    let paris = ask(&world, "Book me a flight to Paris");
    assert!(paris.plan().is_none());
    assert_eq!(paris.notice().title, "AkashOS can't book things yet");
    let tokyo = view(&ask(&world, "Book me a flight to Tokyo")).unwrap();
    let summary = tokyo.summary.unwrap();
    assert!(
        summary.starts_with("AkashOS can't book things yet. Flight to Tokyo is on Monday"),
        "{summary}"
    );
    let plan = view(&ask(&world, "Print the floor plan")).unwrap();
    assert_eq!(
        plan.summary.as_deref(),
        Some("AkashOS can't print yet. Here is “Kura Hall floor plan”.")
    );
}

#[test]
fn how_a_launch_is_going_includes_what_it_sells() {
    let world = world(TODAY);
    let view = view(&ask(&world, "How is the launch going?")).unwrap();
    let ids: Vec<&str> = (view.cards.iter())
        .flat_map(|card| card.items.iter().map(|item| item.id.as_str()))
        .collect();
    assert!(ids.contains(&"metric-preorders") && ids.contains(&"event-moth-launch"));
    let summary = view.summary.unwrap();
    assert!(summary.starts_with("Moth launch at Kura Hall is in 9 days. Six tasks to go"));
}

/// At 20:56 what was due at 17:00 is late, and a call at 14:30 is over.
#[test]
fn late_in_the_day_nothing_that_has_passed_is_still_to_come() {
    let day = Day {
        now: TODAY.now + (11 * 60 + 36) * 60_000,
        ..TODAY
    };
    let clock = day.minute(day.now);
    let world = world(day);
    let mut wrong = vec![];
    for request in all().step_by(2) {
        let answer = Answer::read(&world, &request, day, None);
        let glance = Answer::glance(&world, &request, day, None, 0);
        let summary = view(&answer).and_then(|view| view.summary);
        for line in [summary, glance.headline, glance.detail]
            .into_iter()
            .flatten()
        {
            let words: Vec<&str> = line.split_whitespace().collect();
            for (i, word) in words.iter().enumerate() {
                let Some((h, m)) = word.trim_end_matches(['.', ',']).split_once(':') else {
                    continue;
                };
                let (Ok(h), Ok(m)) = (h.parse::<i64>(), m.parse::<i64>()) else {
                    continue;
                };
                // "by 17:00 today", "is today at 14:30"
                let around = words[i.saturating_sub(3)..words.len().min(i + 2)].join(" ");
                let coming = around.contains("by ") && around.contains("today")
                    || around.contains("is today at");
                if coming && h * 60 + m < clock {
                    wrong.push(format!("{request}: {line}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let due = view(&Answer::read(&world, "what's due today", day, None)).unwrap();
    let summary = due.summary.unwrap();
    assert!(summary.starts_with("“Send Saoirse three images and a quote” was due today at 17:00"));
    let answer = Answer::read(&world, "due today, not the overdue ones", day, None);
    let left = view(&answer).unwrap();
    let said = left.cards[0].note.as_deref().unwrap();
    assert_eq!(
        said,
        "Nothing is left to do today, but three tasks from today are late"
    );
    assert_eq!(left.followups[0], "What's overdue?");
}

/// The same people, on another day of the week, in another time zone, late at night.
#[test]
fn answers_do_not_depend_on_the_day_they_were_written_on() {
    const HOUR: i64 = 3_600_000;
    for (days, hours, offset) in [(1, 2, 60), (3, 9, 330), (5, -8, 0), (11, 13, -600)] {
        let day = Day {
            now: TODAY.now + (days * 24 + hours) * HOUR,
            offset,
        };
        let world = world(day);
        for (request, id) in [
            ("which emails need a reply?", "email-venue-headcount"),
            ("what's overdue?", "todo-invoice-ines"),
            ("when is the dentist", "event-dentist"),
            ("what did I write about pricing", "note-pricing"),
            ("preorders this week", "metric-preorders"),
            ("when do we fly to tokyo", "event-flight-tokyo"),
        ] {
            let found = Answer::read(&world, request, day, None);
            let first = found.hits.first().map(|hit| hit.item.id.as_str());
            assert_eq!(first, Some(id), "{request} on {day:?}");
        }
    }
}

/// "Six tasks, four photos and three emails" has to lead to all of them.
#[test]
fn whatever_an_answer_counts_is_shown_or_a_question_away() {
    let world = world(TODAY);
    let answer = Answer::read(&world, "What do I need for Tokyo?", TODAY, None);
    let plan = answer.plan().unwrap();
    let last = plan.cards.last().unwrap();
    assert_eq!(last.kind, CardKind::Media, "Pictures are seen at a glance");
    assert_eq!(last.emphasis, Emphasis::Quiet);
    assert!(
        plan.summary
            .unwrap()
            .ends_with("four photos and three emails.")
    );
    assert_eq!(plan.followups[0], "Show the three Tokyo emails");
    let emails = Answer::read(&world, &plan.followups[0], TODAY, None);
    let kinds: Vec<ItemKind> = emails.hits.iter().map(|hit| hit.item.kind()).collect();
    assert_eq!(kinds, [ItemKind::Email; 3]);
}

#[test]
fn many_numbers_say_what_moved_and_the_period_once() {
    let world = world(TODAY);
    let said = |asked: &str| Answer::read(&world, asked, TODAY, None).plan().unwrap();
    let plan = said("Show my numbers");
    assert_eq!(
        plan.summary.unwrap(),
        "Site visits and Moth preorders about doubled, sleep is down. Of the eight numbers \
         in the last 30 days, four are up, two down and two level."
    );
    let today = said("Show all my numbers today").summary.unwrap();
    assert!(
        today.contains("one is up, one down and one level"),
        "{today}"
    );
    assert!(today.contains("too early to compare five"), "{today}");
    let history = said("Show all my numbers for 90 days").summary.unwrap();
    assert!(
        history.contains("too little history to compare eight"),
        "{history}"
    );
    assert!(!history.contains("level"));
    // Nobody needs to be offered what they just asked for.
    let again = "Chart Sleep for 90 days";
    assert!(!said(again).followups.contains(&again.to_owned()));
}

/// December 23. The first six readings are the only days of last quarter in the store.
#[test]
fn an_extreme_and_its_total_stay_in_the_same_period() {
    let day = Day {
        now: TODAY.now + 86_400_000,
        ..TODAY
    };
    let world = world(day);
    let said = |q: &str| {
        Answer::read(&world, q, day, None)
            .plan()
            .unwrap()
            .summary
            .unwrap()
    };
    let week = said("Best day for preorders in the last seven days");
    assert!(
        week.contains("45 Moth preorders")
            && week.contains("211 Moth preorders in the last 7 days so far"),
        "{week}"
    );
    assert!(!week.contains("55 orders"));
    for q in [
        "Best day for preorders last quarter",
        "preorders last quarter",
    ] {
        let quarter = said(q);
        assert!(
            quarter.contains(
                "39 Moth preorders from 25 to 30 September, the only days on record that quarter"
            ),
            "{quarter}"
        );
        assert!(!quarter.contains("55 orders"));
        assert!(
            !q.starts_with("Best") || quarter.contains("12 Moth preorders"),
            "{quarter}"
        );
    }
    let comparison = said("Preorders in the last 7 days");
    assert!(
        comparison.contains("211 Moth preorders in the last 7 days so far"),
        "{comparison}"
    );
    assert!(
        comparison.contains("six finished days, down 7%"),
        "{comparison}"
    );
}

#[test]
fn conversion_followups_keep_the_named_rate_and_distinguish_daily_from_overall() {
    let day = Day {
        now: TODAY.now + 86_400_000,
        ..TODAY
    };
    let world = world(day);
    let asked = "What percentage of visits became orders in the last 7 days?";
    let answer = Answer::read(&world, asked, day, None);
    assert!(answer.stays_local());
    let plan = answer.plan().unwrap();
    let summary = plan.summary.unwrap();
    assert!(
        summary.contains("can't be calculated from daily rates alone"),
        "{summary}"
    );
    assert!(
        summary.contains("daily average") && summary.contains("2.5%"),
        "{summary}"
    );
    assert!(!summary.contains("same as"));
    assert_eq!(plan.followups.len(), 3);
    let recent = crate::gather::Recent::of(&answer);
    for (query, expected, days) in [
        ("Chart Visit to preorder for 90 days", "2.4%", 90),
        ("Visit to preorder by day for 2 weeks", "2.5%", 14),
        ("What was the best day for Visit to preorder?", "3.49%", 90),
    ] {
        assert!(
            plan.followups.iter().any(|next| next == query),
            "{:?}",
            plan.followups
        );
        for last in [None, recent.as_ref()] {
            let answer = Answer::read(&world, query, day, last);
            let shown = view(&answer).unwrap();
            let summary = shown.summary.unwrap();
            assert_eq!(
                shown.cards[0].items[0].id.as_str(),
                "metric-conversion",
                "{query}"
            );
            assert_eq!(shown.cards[0].window_days, Some(days));
            assert!(summary.contains(expected), "{query}: {summary}");
            if query.starts_with("What") {
                assert!(summary.contains("13 November"), "{summary}");
            }
            let preview = Answer::glance(&world, query, day, last, 0);
            assert_eq!(preview.hits[0].item.id.as_str(), "metric-conversion");
        }
    }
}

/// A photo of a train doesn't say which platform it leaves from.
#[test]
fn a_fact_nobody_wrote_down_is_said_to_be_missing() {
    let world = world(TODAY);
    let mut wrong = vec![];
    for line in include_str!("facts.txt").lines() {
        let line = Some(line).filter(|line| !line.starts_with('#'));
        let Some((asked, wanted)) = line.and_then(|line| line.split_once(" => ")) else {
            continue;
        };
        let answer = ask(&world, asked);
        let view = view(&answer);
        let said = match &view {
            Some(view) => view.summary.clone().unwrap_or_default(),
            None => answer.notice().title,
        };
        let cards = view.iter().flat_map(|view| &view.cards);
        let shown = cards.flat_map(|card| &card.items).map(|item| &item.id);
        let shown: Vec<&ItemId> = shown.collect();
        let honest =
            said.is_empty() || said.starts_with("Nothing") || said.starts_with("That number");
        let right = match wanted {
            "nothing" => honest && !shown.iter().any(|id| id.0.starts_with("media")),
            id => shown.first().is_some_and(|first| first.0 == id),
        };
        if !right {
            wrong.push(format!("{asked} => {wanted}, not {shown:?}: {said}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// The amounts were added up by hand from `metrics.json`, whose last day is always today.
#[test]
fn this_month_and_last_month_are_the_ones_on_the_calendar() {
    // Wednesday 23 December 2026, at 09:20.
    let day = |days: i64| Day {
        now: TODAY.now + (1 + days) * 86_400_000,
        ..TODAY
    };
    let asked = "What's our total preorder revenue this month?";
    let said = |asked: &str, day: Day| {
        let answer = Answer::read(&world(day), asked, day, None);
        let plan = answer.plan().unwrap();
        (plan.summary.clone().unwrap(), plan)
    };
    for (asked, days, says) in [
        (
            asked,
            0,
            "$129,360 of preorder revenue in December so far. Over the 22 finished days, up 107% \
             on 1 to 22 November.",
        ),
        // Friday 1 January: there is only that day.
        (
            asked,
            9,
            "$10,800 of preorder revenue in January so far, and that's only today.",
        ),
        (
            asked,
            18,
            "$68,880 of preorder revenue in January so far. Over the nine finished days, up 135% \
             on 1 to 9 December.",
        ),
        // December has a day more than November, and November one less than October.
        (
            "Preorder revenue last month",
            18,
            "$108,720 of preorder revenue last month, 1 to 31 December. Over the first 30 days, \
             up 59% on November.",
        ),
        (
            "Preorder revenue last month",
            -13,
            "$105,120 of preorder revenue last month, 1 to 30 November. Up 63% on 1 to 30 \
             October.",
        ),
        (
            "Preorder revenue in the last 30 days",
            0,
            "$149,040 of preorder revenue in the last 30 days so far. Over the 29 finished days, \
             up 93% on the same days 30 days earlier.",
        ),
        // A question about the start of a month is one about the month.
        (
            "Preorder revenue since the start of the month",
            0,
            "$129,360 of preorder revenue in December so far. Over the 22 finished days, up 107% \
             on 1 to 22 November.",
        ),
        (
            "Is preorder revenue up on last month?",
            0,
            "Yes, over the 22 finished days, up 107% on 1 to 22 November.",
        ),
        // Monday 28 December.
        (
            "Preorder revenue this week",
            5,
            "$10,800 of preorder revenue this week so far, and that's only today.",
        ),
    ] {
        let (summary, _) = said(asked, day(days));
        assert!(summary.starts_with(says), "{asked}: {summary}");
    }

    // The card holds it against the same days, and the first of a month leads to more of them.
    let (_, plan) = said(asked, day(0));
    let card = &plan.cards[0];
    assert_eq!(
        (card.window_days, card.window_against),
        (Some(23), Some(30))
    );
    let (_, first) = said(asked, day(9));
    assert_eq!(first.followups[0], "Preorder revenue in the last 30 days");
}
