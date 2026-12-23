use akash_answers::{Answer, Clock, Day, Looked, Project, Spot, Trace, What, pick, spot, stopped};
use akash_proto::{Deed, Person, PlaceId, ProjectId};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// Tuesday, 3 February 2026.
const TODAY: i64 = 1_770_076_800_000;

const CLOCK: Clock = Clock {
    now_ms: TODAY + 9 * HOUR,
    utc_offset_min: 0,
};

const ALL: Looked = Looked {
    projects: 1,
    missed: &[],
};

fn trace(at_ms: i64, what: What) -> Trace {
    let project = Project {
        id: ProjectId("p-now".into()),
        place: PlaceId("crossing".into()),
        name: "crossing".into(),
    };
    Trace {
        at_ms,
        project,
        what,
    }
}

fn saved(at_ms: i64, path: &str) -> Trace {
    trace(at_ms, What::Saved { path: path.into() })
}

fn committed(at_ms: i64, message: &str) -> Trace {
    let author = Person {
        name: "Mira".into(),
        address: None,
        role: None,
    };
    let what = What::Committed {
        id: format!("c{at_ms}"),
        message: message.into(),
        author,
    };
    trace(at_ms, what)
}

/// What the window gets, if it would show it.
fn says(answer: Answer) -> String {
    let view = answer.view(
        "answer-1".into(),
        "Where did I stop yesterday?".into(),
        CLOCK,
    );
    assert_eq!(akash_cards::check_view(&view), Ok(()), "{}", view.title);
    view.title
}

fn told(day: Day, traces: &[Trace], spot: Option<Spot>) -> String {
    says(stopped(day, traces, spot, ALL, CLOCK))
}

fn line(line: u32) -> Option<Spot> {
    let code = "let berths = sorted(berths);".into();
    Some(Spot { line, code })
}

#[test]
fn one_sentence_leads_to_the_line_of_the_last_edit_yesterday() {
    let evening = TODAY - 5 * HOUR - 8 * MINUTE;
    let traces = [
        saved(TODAY - 10 * HOUR, "README.md"),
        saved(evening, "src/board.rs"),
        // A commit can be someone else's. A saved file is certainly theirs.
        committed(evening + HOUR, "Keep berths sorted"),
        saved(TODAY + 8 * HOUR, "src/main.rs"),
    ];
    let said = told(Day::Yesterday, &traces, line(12));
    assert_eq!(said, "In crossing, on line 12 of src/board.rs, at 18:52.");

    let (picked, _) = pick(&traces, Day::Yesterday, CLOCK).unwrap();
    assert_eq!(picked, &traces[1]);
    let evidence = stopped(Day::Yesterday, &traces, line(12), ALL, CLOCK).evidence;
    let mention = &evidence.mentions[0];
    assert_eq!(mention.words, "line 12 of src/board.rs");
    let led = evidence.records.iter().find(|r| r.id == mention.record);
    assert_eq!(
        led.unwrap().opens,
        Some(Deed::OpenFile {
            project: ProjectId("p-now".into()),
            path: "src/board.rs".into(),
            line: Some(12),
        })
    );
}

#[test]
fn what_is_known_is_said_and_what_is_not_is_never_made_up() {
    let friday = TODAY - 4 * DAY + 17 * HOUR + 3 * MINUTE;
    for (day, traces, spot, said) in [
        (
            Day::Yesterday,
            vec![saved(TODAY + HOUR + 12 * MINUTE, "src/board.rs")],
            line(12),
            "In crossing, on line 12 of src/board.rs, at 01:12 last night.",
        ),
        (
            Day::Last,
            vec![saved(TODAY - 5 * HOUR, "src/board.rs")],
            line(3),
            "In crossing, on line 3 of src/board.rs, yesterday at 19:00.",
        ),
        (
            Day::Yesterday,
            vec![saved(TODAY - 5 * HOUR, "src/board.rs")],
            None,
            "In crossing, in src/board.rs, at 19:00.",
        ),
        (
            Day::Yesterday,
            vec![
                saved(friday, "src/board.rs"),
                saved(TODAY + 8 * HOUR, "a.rs"),
            ],
            line(12),
            "I know of no edit yesterday. The last one was on Friday at 17:03, on line 12 of \
             src/board.rs in crossing.",
        ),
        (
            Day::Yesterday,
            vec![
                saved(friday, "a.rs"),
                committed(TODAY - 5 * HOUR, "Sort berths"),
            ],
            None,
            "The last thing I know of is a commit in crossing, at 19:00.",
        ),
        (
            Day::Today,
            vec![committed(friday, "Keep berths sorted\n\nThey jumped.")],
            None,
            "I know of no edit today. The last thing was a commit in crossing, on Friday at 17:03.",
        ),
        (
            Day::Last,
            vec![
                saved(friday, "a.rs"),
                committed(TODAY - 5 * HOUR, "Sort berths"),
            ],
            None,
            "The last thing I know of is a commit in crossing, yesterday at 19:00.",
        ),
        (
            Day::Last,
            vec![],
            None,
            "I can't know that. No edit was recorded yet.",
        ),
    ] {
        assert_eq!(told(day, &traces, spot), said);
    }
}

#[test]
fn a_project_that_could_not_be_read_is_named() {
    let told = |projects, missed: &[&str], traces: &[Trace]| {
        let missed: Vec<String> = missed.iter().map(|&name| name.into()).collect();
        let looked = Looked {
            projects,
            missed: &missed,
        };
        let answer = stopped(Day::Yesterday, traces, None, looked, CLOCK);
        (answer.note.clone(), says(answer))
    };
    let (_, said) = told(0, &[], &[]);
    assert_eq!(said, "I can't know that. No project is open.");
    let (note, said) = told(1, &["harbor"], &[]);
    assert_eq!(
        (note, said.as_str()),
        (
            None,
            "I can't know that. Not everything in harbor could be read."
        )
    );

    let traces = [saved(TODAY - 5 * HOUR, "src/board.rs")];
    let (note, said) = told(4, &["harbor", "pier", "tide"], &traces);
    assert_eq!(said, "In crossing, in src/board.rs, at 19:00.");
    let missing = "Not everything in harbor and 2 more projects could be read, so there may be \
                   something later.";
    assert_eq!(note.as_deref(), Some(missing));
}

#[test]
fn names_that_are_far_too_long_still_give_a_sentence() {
    let long = format!("{}/berths.rs", "planning/".repeat(60).trim_end_matches('/'));
    let said = told(Day::Yesterday, &[saved(TODAY - HOUR, &long)], line(1240));
    assert!(said.contains("line 1240 of …/planning/"), "{said}");
    assert!(said.contains("planning/berths.rs, at 23:00."), "{said}");
    let one = format!("{}.rs", "x".repeat(400));
    told(Day::Yesterday, &[saved(TODAY - HOUR, &one)], line(1));
    told(Day::Today, &[committed(TODAY - DAY, &one.repeat(9))], None);
}

#[test]
fn last_night_someone_stopped_in_the_evening_and_never_in_the_future() {
    let traces = [
        saved(TODAY - 3 * HOUR, "src/board.rs"),
        saved(TODAY + DAY, "src/main.rs"),
    ];
    let said = told(Day::LastNight, &traces, line(12));
    assert_eq!(said, "In crossing, on line 12 of src/board.rs, at 21:00.");
    let said = told(Day::Last, &traces[1..], None);
    assert_eq!(said, "I can't know that. No edit was recorded yet.");
}

#[test]
fn commits_stand_below_the_sentence_with_whoever_made_them() {
    let traces = [
        committed(TODAY - 9 * HOUR, "Sort berths\n\nBy name."),
        committed(TODAY - 6 * HOUR, "The last thing I know of is a commit"),
        committed(TODAY - 60 * HOUR, "Not yesterday"),
        committed(TODAY - 8 * HOUR, "  \u{202e} "),
    ];
    let answer = stopped(Day::Yesterday, &traces, None, ALL, CLOCK);
    let rows: Vec<_> = answer.evidence.parts[0].rows.iter().collect();
    let record = |id| answer.evidence.records.iter().find(|r| &r.id == id);
    let names: Vec<_> = rows
        .into_iter()
        .map(|id| &record(id).unwrap().name)
        .collect();
    let known = [
        "The last thing I know of is a commit",
        "A commit without a message",
        "Sort berths",
    ];
    assert_eq!(names, known);
    says(answer);
}

#[test]
fn the_line_is_the_last_one_that_was_written_wherever_it_is_now() {
    let before = "fn main() {\n}\n";
    let after = "fn main() {\n    board();\n    berths();\n}\n";
    let at = |now: &str| spot(before, after, now).map(|spot| (spot.line, spot.code));
    assert_eq!(at(after), Some((3, "berths();".into())));

    let moved = format!("use std::fs;\n\n{after}");
    assert_eq!(at(&moved), Some((5, "berths();".into())));
    // It was rewritten meanwhile, so no line is the one.
    assert_eq!(at("fn main() {\n    all();\n}\n"), None);

    // Only taken out: where the rest closed up.
    let cut = spot(after, before, before).unwrap();
    assert_eq!((cut.line, cut.code.as_str()), (2, "}"));
    assert_eq!(spot(after, after, after), None);
}
