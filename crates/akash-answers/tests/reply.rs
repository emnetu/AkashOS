use akash_answers::reply;
use akash_proto::{
    RunStepKind::{Answered, Asked, Finished, Resumed, Started},
    *,
};

const PLACE: &str = "place-of-crossing";

fn step(seq: u32, at_ms: i64, kind: RunStepKind, text: &str) -> RunStep {
    RunStep {
        seq,
        at_ms,
        kind,
        text: text.into(),
        path: None,
        said: None,
        run: None,
        shows: None,
    }
}

/// A question that was asked at 1,000 and answered at 13,000.
fn told(report: &str) -> RunDetail {
    let steps = vec![
        step(1, 1_000, Started, "Started."),
        step(2, 13_000, Finished, "Finished and handed over its work."),
    ];
    let run = Run {
        run_id: RunId("r1".into()),
        name: "Ada".into(),
        part: None,
        project_id: Some(ProjectId("p1".into())),
        project: "crossing".into(),
        task: "How does the board decide which ferries to show?".into(),
        under: None,
        shares: None,
        about: None,
        others: 0,
        messages: Vec::new(),
        made: 0,
        newest: None,
        may_change: MayChange::Nothing,
        by: RunAgent::Model {
            provider: ProviderId::Copilot,
            model: "a-model".into(),
        },
        state: RunState::Ready,
        since_ms: 13_000,
        because: "It looked into your question.".into(),
        started_ms: 1_000,
        question: None,
        saying: None,
        summary: None,
        report: Some(Said(report.into())),
        seen: false,
        last: steps[1].clone(),
        steps: 2,
        read: 1,
        changed: 0,
        left_out: 0,
        can_undo: false,
        cut_off: false,
        refused: false,
        stuck: None,
        earlier: vec![],
    };
    RunDetail {
        run,
        rules: vec![],
        steps,
        read: vec![read("src/board.rs", 5_000)],
        changed: vec![],
        left_out: vec![],
    }
}

fn read(path: &str, at_ms: i64) -> RunRead {
    RunRead {
        path: path.into(),
        at_ms,
        in_part: false,
    }
}

fn finding(says: &str, place: Option<(&str, u32, &str)>) -> RunFinding {
    RunFinding {
        says: Said(says.into()),
        place: place.map(|(path, line, text)| RunPlace {
            path: path.into(),
            line,
            first_line: line,
            lines: vec![text.into()],
        }),
    }
}

fn review(found: Vec<RunFinding>) -> RunReview {
    RunReview {
        run_id: RunId("r1".into()),
        revision: "1".into(),
        why_not: None,
        handed: Some(RunHandover {
            sentences: vec![],
            unsaid: vec![],
            not_done: vec![],
            found,
        }),
        blocks: vec![],
        files: vec![],
        outdated: vec![],
        wanted: vec![],
    }
}

/// The view, and that nobody would refuse it.
fn shown(told: &RunDetail, review: &RunReview) -> ViewSpec {
    let view = reply(told, review, Some(&PlaceId(PLACE.into()))).unwrap();
    assert_eq!(akash_cards::check_view(&view), Ok(()));
    view
}

fn paragraphs(view: &ViewSpec) -> Vec<String> {
    let evidence = view.evidence.as_ref().unwrap();
    let records = evidence.records.iter();
    let said = records.filter(|record| evidence.reply.contains(&record.id));
    said.map(|record| match record.known(FieldName::Says) {
        Some(Value::Said { text, .. }) => text.clone(),
        other => panic!("{other:?}"),
    })
    .collect()
}

fn from(view: &ViewSpec) -> Vec<(&str, i64)> {
    let from = view.evidence.as_ref().unwrap().from.iter();
    from.map(|from| (from.says.as_str(), from.read_ms))
        .collect()
}

#[test]
fn its_sentence_stands_first_and_every_finding_opens_its_line() {
    let told = told("It shows the next four. `next` sorts them by time.");
    let line = Some(("src/board.rs", 12, "    let next = sorted.take(4);"));
    let mut review = review(vec![
        finding("Late ones may be hidden.", None),
        finding("Only four are taken.", line),
    ]);
    let open = RunNotDone {
        says: Said("Who calls it".into()),
        why: Said("No file names it.".into()),
    };
    review.handed.as_mut().unwrap().not_done.push(open);
    let view = shown(&told, &review);
    assert_eq!(view.title, told.run.task);
    assert_eq!(
        paragraphs(&view),
        ["It shows the next four.", "`next` sorts them by time."]
    );
    assert_eq!(view.summary, None);
    assert!(matches!(view.provenance, Provenance::Model { .. }));

    let evidence = view.evidence.as_ref().unwrap();
    let rows = |part: usize| -> Vec<&Record> {
        let rows = evidence.parts[part].rows.iter();
        let find = |id: &RecordId| evidence.records.iter().find(|record| record.id == *id);
        rows.filter_map(find).collect()
    };
    let [shown, guess] = rows(0)[..] else {
        panic!("{evidence:?}");
    };
    let line = Value::Lines {
        from: 12,
        lines: vec!["    let next = sorted.take(4);".into()],
    };
    assert_eq!(shown.known(FieldName::Code), Some(&line));
    assert_eq!(shown.of, Some(RecordId(PLACE.into())));
    let line = Deed::OpenFile {
        project: ProjectId("p1".into()),
        path: "src/board.rs".into(),
        line: Some(12),
    };
    assert_eq!(shown.opens, Some(line));
    assert_eq!(guess.opens, None);
    let why = guess.fields.get(&FieldName::Path);
    assert!(matches!(why, Some(Field::Missing { .. })));
    assert_eq!(rows(1).len(), 1);
}

#[test]
fn a_finding_that_is_one_line_off_still_shows_what_it_is_about() {
    let file = [
        "  return ferry.leaves - now;",
        "}",
        "",
        "export function nextFerries(now) {",
        "\treturn ferries.filter((ferry) => minutesUntil(ferry, now) > 0);",
        "}",
        "",
        "const board = document.querySelector(\"#board\");",
    ];
    let found = |line: u32, lines: &[&str]| {
        let mut found = finding(
            "Only those that haven't left.",
            Some(("board.js", line, "")),
        );
        let place = found.place.as_mut().unwrap();
        place.first_line = 4;
        place.lines = lines.iter().map(|line| (*line).into()).collect();
        found
    };
    // The condition stands in the line after the one it names first.
    let review = review(vec![found(7, &file), found(8, &file), found(9, &file[..2])]);
    let view = shown(&told("Those that haven't left."), &review);
    let evidence = view.evidence.as_ref().unwrap();
    let findings = evidence.parts[0].rows.iter().map(|row| {
        let record = evidence.records.iter().find(|record| record.id == *row);
        let record = record.unwrap();
        let Some(Deed::OpenFile { line, .. }) = record.opens else {
            panic!("{record:?}");
        };
        (record.known(FieldName::Code), line)
    });
    let lines = |from: u32, lines: &[&str]| Value::Lines {
        from,
        lines: lines.iter().map(|line| (*line).into()).collect(),
    };
    assert_eq!(
        findings.collect::<Vec<_>>(),
        [
            (Some(&lines(5, &file[1..6])), Some(7)),
            // Neither end is an empty line.
            (Some(&lines(7, &file[3..6])), Some(8)),
            (None, Some(9)),
        ]
    );
}

#[test]
fn another_question_has_its_own_time_and_its_own_files() {
    let mut told = told("Only on Saturdays.");
    told.steps.extend([
        step(3, 60_000, Resumed, "You sent it back: And on\nweekends?"),
        step(4, 62_000, Asked, "Asked you something."),
        step(5, 92_000, Answered, "You answered."),
        step(6, 97_000, Finished, "Finished and handed over its work."),
    ]);
    let files = ["b", "c", "d", "e", "f"];
    told.read
        .extend(files.iter().map(|file| read(file, 95_000)));
    told.read.push(read("a", 1_000));
    let review = review(vec![
        finding("It says so.", Some(("d", 1, "saturday"))),
        finding("So it did before.", Some(("a", 1, "saturday"))),
    ]);
    let view = shown(&told, &review);
    assert_eq!(view.title, "And on weekends?");
    assert_eq!(view.id, "reply-r1-6");
    let evidence = view.evidence.as_ref().unwrap();
    let first = evidence.records.iter().find(|it| it.id.0 == "reply-1");
    // The 30 seconds that the person needed for an answer aren't the agent's.
    let took = first.unwrap().known(FieldName::Took);
    assert_eq!(took, Some(&Value::Span { ms: 7_000 }));
    // The files of its findings come first. The others of the first question aren't named.
    let known = [
        ("a", 1_000),
        ("d", 95_000),
        ("b", 95_000),
        ("three more files", 95_000),
    ];
    assert_eq!(from(&view), known);
}

#[test]
fn a_long_answer_loses_nothing() {
    let long = "Ein größerer Satz über die Fähre. ".repeat(200);
    let list = "- läuft\n".repeat(900);
    let whole = "ü".repeat(7_000);
    for report in [long, list, whole] {
        let view = shown(&told(&report), &review(vec![]));
        let letters = |text: &str| text.split_whitespace().collect::<String>();
        assert_eq!(letters(&paragraphs(&view).concat()), letters(&report));
    }
}

#[test]
fn only_a_whole_sentence_becomes_the_heading() {
    for (report, heading) in [
        ("One line", "One line"),
        (
            "It reads main.rs first. Then it waits.",
            "It reads main.rs first.",
        ),
        (
            "It sorts, e.g. `next`. Then it waits.",
            "It sorts, e.g. `next`.",
        ),
        ("Why four? Because of the board.", "Why four?"),
        (
            "Version 1.2 does. nothing else",
            "Version 1.2 does. nothing else",
        ),
        ("It's sorted\nTwice.", "It's sorted"),
    ] {
        let view = shown(&told(report), &review(vec![]));
        assert_eq!(paragraphs(&view)[0], heading);
    }
}

#[test]
fn it_says_what_is_weak_about_an_answer() {
    let mut told = told("I think so.");
    let nothing = review(vec![]);
    let says = |view: ViewSpec| view.summary.unwrap_or_default();
    let unshown = "The answer names no line that shows it.";
    assert_eq!(says(shown(&told, &nothing)), unshown);

    let mut outdated = nothing.clone();
    outdated.outdated = vec!["src/board.rs".into()];
    let changed = "src/board.rs has changed since it was read.";
    assert_eq!(says(shown(&told, &outdated)), changed);

    told.read.clear();
    let view = shown(&told, &nothing);
    assert_eq!(from(&view), [("the question alone", 1_000)]);
    assert_eq!(says(view), "No file was read for this answer.");

    told.run.report = None;
    assert_eq!(reply(&told, &nothing, None), None);
}
