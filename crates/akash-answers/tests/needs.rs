use std::slice;

use akash_answers::{Clock, Worked, needs};
use akash_proto::*;

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// Midnight before Tuesday, 3 February 2026, in London.
const TODAY: i64 = 1_770_076_800_000;
const CLOCK: Clock = Clock {
    now_ms: TODAY + 10 * HOUR,
    utc_offset_min: 0,
};

fn run(name: &str, state: RunState, changed: u32, since_ms: i64) -> Worked {
    let last = RunStep {
        seq: 1,
        at_ms: since_ms,
        kind: RunStepKind::Finished,
        text: "Did something.".into(),
        path: None,
        said: None,
        run: None,
        shows: None,
    };
    let run = Run {
        run_id: RunId(name.to_lowercase()),
        name: name.into(),
        part: None,
        project_id: None,
        project: "crossing".into(),
        task: format!("Paint the {name} boat."),
        under: None,
        shares: None,
        about: None,
        others: 0,
        messages: Vec::new(),
        made: 0,
        newest: None,
        may_change: MayChange::Everything,
        by: RunAgent::Model {
            provider: ProviderId::Copilot,
            model: "a-model".into(),
        },
        state,
        cut_off: false,
        refused: false,
        stuck: None,
        since_ms,
        because: "It is so.".into(),
        started_ms: since_ms,
        question: None,
        earlier: Vec::new(),
        saying: None,
        summary: None,
        report: None,
        seen: false,
        last,
        steps: 1,
        read: 0,
        changed,
        left_out: 0,
        can_undo: false,
    };
    Worked { run, steps: vec![] }
}

fn item(id: &str, title: &str, body: ItemBody) -> Item {
    Item {
        id: id.into(),
        title: title.into(),
        created_ms: 0,
        updated_ms: 0,
        tags: vec![],
        links: vec![],
        sample: false,
        body,
    }
}

fn task(id: &str, title: &str, due_ms: i64) -> Item {
    let body = Todo {
        done: false,
        due_ms: Some(due_ms),
        priority: Importance::Normal,
        project: None,
        detail: None,
    };
    item(id, title, ItemBody::Todo(body))
}

fn mail(id: &str, from: &str, importance: Importance) -> Item {
    let body = Email {
        from: Person {
            name: from.into(),
            address: None,
            role: None,
        },
        to: vec![],
        sent_ms: TODAY,
        importance,
        needs_reply: true,
        unread: true,
        gist: "Is it on?".into(),
        text: "Is it on?".into(),
        thread: None,
    };
    item(id, "The harbour lights", ItemBody::Email(body))
}

fn event(id: &str, start_ms: i64) -> Item {
    lasting(id, start_ms, HOUR)
}

fn lasting(id: &str, start_ms: i64, ms: i64) -> Item {
    let body = Event {
        start_ms,
        end_ms: start_ms + ms,
        place: None,
        people: vec![],
        detail: None,
    };
    item(id, "Call the pier", ItemBody::Event(body))
}

/// What a place says about an agent that waits for somebody.
fn asked(known: &[Worked]) -> Vec<Need> {
    let waits = known.iter().filter(|worked| {
        matches!(worked.run.state, RunState::NeedsYou) || worked.run.state == RunState::Ready
    });
    let need = |worked: &Worked| {
        let run = &worked.run.run_id;
        let review = Offer {
            label: "Review it".into(),
            effect: "Shows every change.".into(),
            way_back: true,
            deed: Deed::ReviewRun { run: run.clone() },
        };
        let (holds_up, offers) = match worked.run.state {
            RunState::Ready => (vec![], vec![review]),
            _ => (vec![worked.run.name.clone()], vec![]),
        };
        Need {
            id: format!("run:{}", run.0),
            asks: "It needs you.".into(),
            since_ms: worked.run.since_ms,
            by_ms: None,
            holds_up,
            from: NeedFrom::Run { run: run.clone() },
            offers,
        }
    };
    waits.map(need).collect()
}

/// The sentence, and each row as "who: how it stands".
fn told(known: &[Worked], items: &[Item]) -> (String, Vec<String>) {
    let view = needs(&asked(known), known, items, 0, false, CLOCK).view(
        "a-1".into(),
        "What needs me?".into(),
        CLOCK,
    );
    assert_eq!(akash_cards::check_view(&view), Ok(()));
    let evidence = view.evidence.unwrap();
    let rows = evidence.records.iter().map(|record| {
        assert!(record.opens.is_some(), "{record:?}");
        let Some(Value::Words(did)) = record.known(FieldName::Did) else {
            panic!("{record:?}");
        };
        format!("{}: {did}", record.name)
    });
    (view.title, rows.collect())
}

#[test]
fn whatever_can_wait_the_least_comes_first_whoever_it_is_from() {
    let mut practice = run("Eva", RunState::NeedsYou, 0, TODAY);
    practice.run.by = RunAgent::Practice;
    let mut seen = run("Ivo", RunState::Failed, 0, TODAY);
    seen.run.seen = true;
    let known = [
        run("Ada", RunState::Working, 0, TODAY),
        run("Cleo", RunState::Ready, 3, TODAY),
        practice,
        run("Bo", RunState::NeedsYou, 0, TODAY + HOUR),
        seen,
    ];
    let items = [
        mail("mail-1", "Ines", Importance::Normal),
        mail("mail-2", "Theo", Importance::High),
        task("task-1", "Send the pictures", TODAY + 17 * HOUR),
        task("task-2", "Get a photo", TODAY - 2 * DAY),
        task("task-3", "Later", TODAY + 3 * DAY),
        event("event-1", CLOCK.now_ms + 20 * MINUTE),
        event("event-2", TODAY + 19 * HOUR),
    ];
    let (title, rows) = told(&known, &items);
    assert_eq!(
        title,
        "Something in your calendar begins at 10:20, and seven more things need you."
    );
    assert_eq!(
        rows,
        [
            "Your calendar: Begins at 10:20",
            "Bo: Waits for your answer",
            "Practice run Eva: Waits for your answer",
            "Cleo: 3 files to review",
            "Your task: Two days late",
            "Your task: Due today at 17:00",
            "Theo: Waits for your reply",
            "Ines: Waits for your reply",
        ]
    );
}

#[test]
fn the_sentence_names_the_first_and_counts_the_rest() {
    let bo = run("Bo", RunState::NeedsYou, 0, TODAY);
    let one = task("task-1", "Send the pictures", TODAY + 17 * HOUR);
    let title = |known: &[Worked], items: &[Item]| told(known, items).0;
    assert_eq!(
        title(slice::from_ref(&bo), &[]),
        "Bo waits for your answer."
    );
    assert_eq!(
        title(&[bo], slice::from_ref(&one)),
        "Bo waits for your answer, and one more thing needs you."
    );
    assert_eq!(
        title(&[], &[one]),
        "One of your tasks is due today at 17:00."
    );
    assert_eq!(
        title(&[], &[]),
        "Nothing in your mail, tasks and calendar needs you right now."
    );
    let ada = run("Ada", RunState::Working, 0, TODAY);
    assert_eq!(
        title(&[ada], &[]),
        "Nothing in your mail, tasks and calendar needs you right now. One agent is at work."
    );
}

#[test]
fn only_what_cannot_wait_stands_out() {
    let items = [
        task("late", "Get a photo", TODAY - DAY),
        task("today", "Send the pictures", TODAY + 17 * HOUR),
        mail("mail", "Ines", Importance::High),
    ];
    let answer = needs(&[], &[], &items, 0, false, CLOCK);
    let marks = answer.evidence.records.iter().map(|record| {
        let Some(Value::State(mark)) = record.known(FieldName::State) else {
            panic!("{record:?}");
        };
        *mark
    });
    assert_eq!(
        marks.collect::<Vec<_>>(),
        [Mark::You, Mark::Next, Mark::Next]
    );
}

#[test]
fn one_question_of_several_agents_is_one_need() {
    let known = [
        run("Bo", RunState::NeedsYou, 0, TODAY),
        run("Ada", RunState::NeedsYou, 0, TODAY),
        run("Cleo", RunState::NeedsYou, 0, TODAY),
    ];
    let mut need = asked(&known[..1]);
    for (names, title) in [
        (&["Bo", "Ada"][..], "Bo and Ada wait for your answer."),
        (
            &["Bo", "Ada", "Cleo"],
            "Bo and two others wait for your answer.",
        ),
    ] {
        need[0].holds_up = names.iter().map(|&name| name.into()).collect();
        assert_eq!(needs(&need, &known, &[], 0, false, CLOCK).says, title);
    }
}

/// Such as an agent of the sample day, which nobody runs.
#[test]
fn a_need_that_no_known_agent_has_is_still_there() {
    let need = asked(&[run("Bo", RunState::NeedsYou, 0, TODAY)]);
    let view = needs(&need, &[], &[], 0, false, CLOCK).view("a-1".into(), "?".into(), CLOCK);
    assert_eq!(akash_cards::check_view(&view), Ok(()));
    assert_eq!(view.title, "An agent needs you.");
}

#[test]
fn an_empty_needs_check_is_distinct_from_other_short_answers() {
    let waiting = run("Bo", RunState::NeedsYou, 0, TODAY);
    for who in [false, true] {
        let empty = needs(&[], &[], &[], 1, who, CLOCK);
        assert!(empty.evidence.no_needs);
        let known = slice::from_ref(&waiting);
        let one = needs(&asked(known), known, &[], 1, who, CLOCK);
        assert!(!one.evidence.no_needs);
        assert_eq!(one.evidence.records.len(), 1);
    }
    let other = akash_answers::agents(None, &[], CLOCK);
    assert!(other.evidence.records.is_empty());
    assert!(!other.evidence.no_needs);
}

#[test]
fn a_pull_request_that_needs_somebody_leads_to_it() {
    let river = ProjectId("river".into());
    let need = |number, asks: &str, ready| Need {
        id: format!("pull:{number}"),
        asks: asks.into(),
        since_ms: TODAY,
        by_ms: None,
        holds_up: vec![],
        from: NeedFrom::PullRequest {
            project: river.clone(),
            number,
            title: Foreign("Paint the pier".into()),
            ready,
        },
        offers: vec![],
    };
    let pulls = [
        need(12, "12 failed two checks.", false),
        need(14, "14 is ready. Every check passed.", true),
    ];
    let answer = needs(&pulls, &[], &[], 1, false, CLOCK);
    let view = answer.view("a-1".into(), "What needs me?".into(), CLOCK);
    assert_eq!(akash_cards::check_view(&view), Ok(()));
    assert_eq!(
        view.title,
        "Pull request 14 is ready, and one more thing needs you."
    );
    let evidence = view.evidence.unwrap();
    let there = Deed::ShowPulls {
        project: Some(river.clone()),
        number: Some(12),
    };
    let last = &evidence.records[1];
    assert_eq!(last.opens, Some(there));
    let title = Value::Said {
        text: "Paint the pier".into(),
        by: None,
    };
    assert_eq!(last.known(FieldName::Task), Some(&title));
    let did = |at: usize| evidence.records[at].known(FieldName::Did);
    let words = |text: &str| Value::Words(text.into());
    assert_eq!(did(0), Some(&words("Is ready. Every check passed")));
    assert_eq!(did(1), Some(&words("Failed two checks")));
}

#[test]
fn invented_data_is_called_that() {
    let mut mail = mail("mail-1", "Ines", Importance::Normal);
    mail.sample = true;
    let answer = needs(&[], &[], &[mail], 0, false, CLOCK);
    assert!(answer.says.starts_with("Sample data · "));
    assert_eq!(answer.evidence.from[0].says, "sample mail, tasks and plans");
}

#[test]
fn a_project_leaves_out_examples_before_ranking_counting_and_naming_the_source() {
    let mut example = task("example", "Call the pier", TODAY - DAY);
    example.sample = true;
    let mut example_mail = mail("example-mail", "Ines", Importance::High);
    example_mail.sample = true;
    let real = [
        task("mine", "Send the pictures", TODAY + 17 * HOUR),
        mail("mine-mail", "Theo", Importance::Normal),
    ];
    let mixed = [example, example_mail, real[0].clone(), real[1].clone()];
    for (who, count) in [(false, 2), (true, 1)] {
        let answer = needs(&[], &[], &mixed, 1, who, CLOCK);
        assert_eq!(answer, needs(&[], &[], &real, 1, who, CLOCK));
        assert_eq!(answer.evidence.records.len(), count);
        assert!(!answer.evidence.from[0].says.contains("sample"));
    }
}

#[test]
fn who_waits_is_somebody_and_never_a_task() {
    let bo = run("Bo", RunState::NeedsYou, 0, TODAY);
    let items = [
        task("task-1", "Send the pictures", TODAY + 17 * HOUR),
        mail("mail-1", "Ines", Importance::Normal),
    ];
    let who =
        |known: &[Worked], items: &[Item]| needs(&asked(known), known, items, 0, true, CLOCK).says;
    assert_eq!(
        who(&[bo], &items),
        "Bo waits for your answer, and one more needs you."
    );
    assert_eq!(
        who(&[], &items[..1]),
        "Nobody in your mail is waiting for you right now."
    );
}

/// It is on all day, so nobody has to be there at midnight.
#[test]
fn a_whole_day_never_needs_somebody_at_an_hour() {
    let summer_ends = lasting("event-3", TODAY, DAY + HOUR);
    let until_the_last_minute = lasting("event-2", TODAY, DAY - MINUTE);
    let days = [
        lasting("event-1", TODAY, DAY),
        until_the_last_minute,
        summer_ends,
        lasting("event-4", TODAY, 3 * DAY),
    ];
    assert_eq!(
        told(&[], &days).0,
        "Nothing in your mail, tasks and calendar needs you right now."
    );
    // Ten hours from midnight are a night shift, and that began long ago.
    let night = lasting("event-5", TODAY, 11 * HOUR);
    assert_eq!(
        told(&[], &[night]).0,
        "Nothing in your mail, tasks and calendar needs you right now."
    );
}

#[test]
fn what_began_counts_for_its_first_quarter_of_an_hour() {
    let title = |began: i64| {
        let workshop = lasting("event-1", CLOCK.now_ms - began, 8 * HOUR);
        told(&[], &[workshop]).0
    };
    assert_eq!(title(0), "Something in your calendar began at 10:00.");
    assert_eq!(
        title(15 * MINUTE),
        "Something in your calendar began at 09:45."
    );
    assert_eq!(
        title(16 * MINUTE),
        "Nothing in your mail, tasks and calendar needs you right now."
    );
    assert_eq!(
        title(5 * HOUR),
        "Nothing in your mail, tasks and calendar needs you right now."
    );
}
