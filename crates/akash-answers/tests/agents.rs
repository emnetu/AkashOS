use akash_answers::{Answer, Clock, Day, Worked, agents};
use akash_proto::{RunStepKind::*, *};

const MINUTE: i64 = 60_000;
/// Midnight before Tuesday, 3 February 2026, where the person is.
const TODAY: i64 = 1_770_073_200_000;
const CLOCK: Clock = Clock {
    now_ms: TODAY + 10 * 60 * MINUTE,
    utc_offset_min: 60,
};

fn at(days: i64, hour: i64, minute: i64) -> i64 {
    TODAY + ((days * 24 + hour) * 60 + minute) * MINUTE
}

/// A run that got into its state with its last step.
fn run(name: &str, state: RunState, changed: u32, steps: &[(i64, RunStepKind)]) -> Worked {
    let steps: Vec<RunStep> = steps
        .iter()
        .zip(1..)
        .map(|(&(at_ms, kind), seq)| RunStep {
            seq,
            at_ms,
            kind,
            text: "Did something.".into(),
            path: None,
            said: None,
            run: None,
            shows: None,
        })
        .collect();
    let last = steps.last().unwrap().clone();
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
            provider: ProviderId::Claude,
            model: "a-model".into(),
        },
        state,
        cut_off: false,
        refused: false,
        stuck: None,
        since_ms: last.at_ms,
        because: "It is so.".into(),
        started_ms: steps[0].at_ms,
        question: None,
        earlier: Vec::new(),
        saying: None,
        summary: None,
        report: None,
        seen: false,
        last,
        steps: steps.len() as u32,
        read: 0,
        changed,
        left_out: 0,
        can_undo: false,
    };
    Worked { run, steps }
}

fn practice(mut worked: Worked) -> Worked {
    worked.run.by = RunAgent::Practice;
    worked
}

fn shown(answer: Answer) -> ViewSpec {
    let view = answer.view("a-1".into(), "What did the agents do?".into(), CLOCK);
    assert_eq!(akash_cards::check_view(&view), Ok(()));
    view
}

fn told(day: Option<Day>, known: &[Worked]) -> String {
    shown(agents(day, known, CLOCK)).title
}

#[test]
fn what_concerns_the_person_comes_first_and_practice_last() {
    let known = [
        run("Ada", RunState::Applied, 2, &[(at(-1, 23, 10), Finished)]),
        practice(run("Eva", RunState::NeedsYou, 0, &[(at(0, 2, 0), Asked)])),
        run("Cleo", RunState::Ready, 3, &[(at(0, 5, 0), Finished)]),
        run("Bo", RunState::NeedsYou, 0, &[(at(0, 3, 4), Asked)]),
        run("Dag", RunState::Ready, 1, &[(at(0, 1, 0), Finished)]),
        run("Ivo", RunState::Failed, 0, &[(at(-1, 15, 0), Failed)]),
    ];
    let view = shown(agents(Some(Day::LastNight), &known, CLOCK));
    assert_eq!(
        view.title,
        "Four agents worked. One needs you, two are ready to review."
    );
    let note = view.summary.as_deref();
    assert_eq!(note, Some("The last row is a practice run."));
    let evidence = view.evidence.unwrap();
    assert_eq!(
        evidence.from[0].says,
        "5 steps of 4 agents and 1 practice run"
    );
    let rows = evidence.records.iter().map(|record| {
        let Some(Value::Words(did)) = record.known(FieldName::Did) else {
            panic!("{record:?}");
        };
        (record.name.as_str(), did.as_str())
    });
    assert_eq!(
        rows.collect::<Vec<_>>(),
        [
            ("Bo", "Waits for your answer"),
            ("Dag", "1 file to review"),
            ("Cleo", "3 files to review"),
            ("Ada", "In your project"),
            ("Practice run Eva", "Waits for your answer"),
        ]
    );
}

#[test]
fn a_few_agents_are_told_apart_in_words() {
    let night = [(at(0, 1, 0), Read)];
    let one = |name, state, changed| run(name, state, changed, &night);
    let asks = one("Ada", RunState::NeedsYou, 0);
    let ready = [
        one("Bo", RunState::Ready, 1),
        one("Cleo", RunState::Ready, 2),
    ];
    let idle = ["Dag", "Eva", "Finn"].map(|name| one(name, RunState::Ready, 0));
    for (known, says) in [
        (vec![asks.clone()], "One agent worked. It needs you."),
        (
            ready.to_vec(),
            "Two agents worked. Both are ready to review.",
        ),
        (
            idle.to_vec(),
            "Three agents worked. All three changed nothing.",
        ),
        (
            vec![practice(asks)],
            "There was only a practice run. It needs you.",
        ),
    ] {
        assert_eq!(told(Some(Day::LastNight), &known), says);
    }
}

#[test]
fn only_an_agent_below_another_one_reports_to_it() {
    let one = |name| run(name, RunState::Reported, 2, &[(at(0, 1, 0), Finished)]);
    let mut below = one("Bo");
    below.run.under = Some(RunId("ada".into()));
    let view = shown(agents(Some(Day::LastNight), &[one("Ada"), below], CLOCK));
    let says = "Two agents worked. One has reported to its agent, one is done.";
    assert_eq!(view.title, says);
    let rows = view.evidence.unwrap().records;
    let did = |at: usize| rows[at].known(FieldName::Did).cloned();
    let words = |text: &str| Some(Value::Words(text.into()));
    assert_eq!(
        [did(0), did(1)],
        [words("Reported to its agent"), words("Done")]
    );
}

#[test]
fn what_the_person_did_with_it_is_not_the_agents_work() {
    let noon = (at(-1, 13, 0), Finished);
    let put_in = (at(0, 1, 30), Applied);
    let known = [run("Ada", RunState::Applied, 2, &[noon, put_in])];
    let view = shown(agents(Some(Day::LastNight), &known, CLOCK));
    assert_eq!(
        view.title,
        "No agent worked last night. The last one worked yesterday at 13:00."
    );
    let evidence = view.evidence.unwrap();
    assert_eq!(evidence.mentions[0].words, "The last one");
    let leads = Deed::ReviewRun {
        run: RunId("ada".into()),
    };
    assert_eq!(evidence.records[0].opens, Some(leads));
    assert!(evidence.parts.is_empty());

    let last = told(Some(Day::Last), &known);
    assert_eq!(last, "One agent worked yesterday. It is done.");
    let never = [practice(known[0].clone())];
    let never = told(Some(Day::Today), &never);
    assert_eq!(never, "No agent has worked for you yet.");
}

#[test]
fn now_is_about_whoever_works_or_waits_whatever_the_day() {
    let busy = [
        run("Ada", RunState::Working, 0, &[(at(0, 9, 50), Read)]),
        run("Bo", RunState::NeedsYou, 0, &[(at(-3, 12, 0), Asked)]),
        run("Cleo", RunState::Applied, 4, &[(at(0, 9, 0), Finished)]),
    ];
    assert_eq!(told(None, &busy), "One agent needs you, one is at work.");
    assert_eq!(
        told(None, &busy[2..]),
        "No agent is at work, and none waits for you. The last one worked today at 09:00."
    );
}
