//! What a question is about, when it isn't about something the person has.

use akash_answers::{Day, Question};
use akash_proto::{Beside, ProjectId};

use super::{requests, world::TODAY};
use crate::about;

fn brief(question: &Question) -> String {
    let day = |day: &Day| match day {
        Day::Yesterday => "yesterday",
        Day::LastNight => "lastnight",
        Day::Today => "today",
        Day::Last => "last",
    };
    match question {
        Question::Needs { who: true } => "who".into(),
        Question::Needs { who: false } => "needs".into(),
        Question::Computer => "computer".into(),
        Question::Stopped(on) => format!("stopped {}", day(on)),
        Question::Agents(on) => format!("agents {}", on.as_ref().map_or("now", day)),
        Question::Uses(name) => format!("uses {}", name.as_deref().unwrap_or_default())
            .trim_end()
            .into(),
        Question::Unseen(subject) => format!("unseen {subject:?}").to_lowercase(),
    }
}

#[test]
fn a_question_is_about_what_its_words_leave_no_doubt_about() {
    let text = match std::env::var("AKASH_ABOUT") {
        Ok(path) => std::fs::read_to_string(path).unwrap(),
        Err(_) => include_str!("about.txt").into(),
    };
    let mut wrong = vec![];
    let mut all = 0;
    for line in text.lines() {
        let Some((asked, wanted)) = line.rsplit_once(" => ") else {
            continue;
        };
        all += 1;
        let meant = about(asked, None).map_or("nothing".into(), |question| brief(&question));
        if meant != wanted {
            wrong.push(format!("{asked} => {wanted}, not {meant}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {all} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// Whoever asks about their own things must never hear about their computer instead.
#[test]
fn no_ordinary_request_is_taken_for_one_of_them() {
    let text = match std::env::var("AKASH_REQUESTS") {
        Ok(path) => std::fs::read_to_string(path).unwrap(),
        Err(_) => include_str!("requests.txt").into(),
    };
    let mut wrong = vec![];
    for case in requests::cases(&text, TODAY) {
        for asked in &case.turns {
            // Their own mail and tasks are part of what needs them.
            let question = about(asked, None);
            let question = question.filter(|it| !matches!(it, Question::Needs { .. }));
            if let Some(question) = question {
                wrong.push(format!("{asked} => {}", brief(&question)));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn this_name_is_the_one_somebody_is_at() {
    let beside = |name: Option<&str>| Beside::Line {
        project: ProjectId("harbor".into()),
        path: "src/checkout.rs".into(),
        line: 12,
        name: name.map(str::to_owned),
    };
    let asked = |request: &str, name: Option<&str>| about(request, Some(&beside(name)));
    let uses = |name: Option<&str>| Some(Question::Uses(name.map(str::to_owned)));
    assert_eq!(
        asked("Where is this used?", Some("pay_now")),
        uses(Some("pay_now"))
    );
    assert_eq!(
        asked("who calls this function", Some("pay_now")),
        uses(Some("pay_now"))
    );
    assert_eq!(asked("where is this name used", None), uses(None));
    // Somebody who writes a name means that one.
    assert_eq!(
        asked("where is Offer::new used", Some("pay_now")),
        uses(Some("Offer::new"))
    );
}
