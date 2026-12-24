//! No sentence outlives a decision. What the day says about now stays true afterwards.

use akash_proto::{
    DoPull, MergeWay, PlanPull, ProjectId, PullAction, RunAudience, RunReply, RunSince, RunState,
};

use super::reacts::{Open, id};
use crate::standing::standing;

/// Everything that is said about how a project stands now. What an agent did or wrote has its
/// time beside it, so that may tell what was.
fn sentences(open: &Open, project: &str) -> Vec<String> {
    let project = ProjectId(project.into());
    let mut said = Vec::new();
    let mut runs = open.day.since(0).runs;
    runs.retain(|run| run.project_id.as_ref() == Some(&project));
    for run in runs {
        said.push(run.because);
        said.extend(run.summary.map(|summary| summary.0));
        said.extend(run.stuck.map(|stuck| stuck.why));
    }
    let mut news = open.day.news(RunSince { since_ms: 0 }).projects;
    news.retain(|news| news.project_id.as_ref() == Some(&project));
    for news in news {
        said.push(news.line);
        said.extend(news.events.into_iter().map(|event| event.text));
    }
    let needs = open.day.standing(&project).map(|standing| standing.needs);
    for need in needs.into_iter().flatten() {
        said.push(need.asks);
        let offers = need.offers.into_iter();
        said.extend(offers.flat_map(|offer| [offer.label, offer.effect]));
    }
    let pulls = open.day.pulls(&project).unwrap();
    said.push(pulls.line);
    for pull in pulls.mine {
        said.push(pull.standing.line);
        said.extend(pull.says.map(|says| says.0));
    }
    said.extend(pulls.next.into_iter().map(|next| next.line));
    said
}

fn decides(open: &Open, project: &str, number: u64, action: PullAction) {
    let project_id = ProjectId(project.into());
    let mut mine = open.day.pulls(&project_id).unwrap().mine.into_iter();
    let head = mine.find(|pull| pull.number == number).unwrap().head;
    let plan = open.day.pull_plan(PlanPull {
        project_id: project_id.clone(),
        number,
        head,
        action,
    });
    let seen = plan.unwrap().seen;
    open.day.pull_do(&DoPull { project_id, seen }).unwrap();
}

/// `gone` is what is true until the decision, and from how many seconds after it nobody may
/// say it any more.
fn outlives_nothing(project: &str, what: &str, decide: impl Fn(&Open), gone: &[(i64, &str)]) {
    let open = Open::at("15:20");
    let says = |claim: &str| {
        let said = sentences(&open, project);
        said.into_iter().find(|it| it.contains(claim))
    };
    for (_, claim) in gone {
        assert!(says(claim).is_some(), "nobody says “{claim}” before");
    }
    decide(&open);
    let (mut looks, mut now) = (vec![45, 150], 0);
    looks.extend(gone.iter().map(|(from, _)| *from));
    looks.sort_unstable();
    for second in looks {
        open.waits(second - now);
        now = second;
        for (_, claim) in gone.iter().filter(|(from, _)| *from <= second) {
            assert_eq!(says(claim), None, "{what}, after {second} seconds");
        }
    }
}

#[tokio::test]
async fn nobody_says_the_opposite_of_what_was_decided() {
    // Larch reads the answer after 2.5 seconds, and 27 later Alder has put everything together.
    let answered = [
        (0, " asks "),
        (0, "waits for the answer"),
        (3, "two different games"),
        (30, "still don't fit"),
    ];
    let first = RunReply::Choice { choice: 0 };
    let second = RunReply::Choice { choice: 1 };
    for answer in [first, second, RunReply::Agent] {
        let answers = |open: &Open| {
            open.answers(answer.clone()).unwrap();
        };
        outlives_nothing("foldmouth", &format!("{answer:?}"), answers, &answered);
    }

    let click = |open: &Open| {
        open.says_to("madder", "Click once before you listen.");
    };
    let clicked = [
        (0, "Tell Madder"),
        (3, "is stuck"),
        (3, "same check"),
        (3, "doesn't see why"),
    ];
    outlives_nothing("foldmouth", "told Madder", click, &clicked);

    let stops = |who| {
        move |open: &Open| {
            open.day.stop(&id(who)).unwrap();
        }
    };
    let asked = [(0, " asks "), (0, "waits for the answer")];
    outlives_nothing("foldmouth", "stopped Larch", stops("larch"), &asked);
    let stuck = [(0, "Tell Madder"), (0, "is stuck"), (0, "same check")];
    outlives_nothing("foldmouth", "stopped Madder", stops("madder"), &stuck);
    let all = [
        (0, " asks "),
        (0, "is stuck"),
        (0, "working"),
        (0, "Stop it"),
    ];
    outlives_nothing("foldmouth", "stopped Alder", stops("alder"), &all);
}

#[tokio::test]
async fn nobody_says_the_opposite_of_what_became_of_a_pull_request() {
    let close = || PullAction::Close { says: None };
    let merge = || PullAction::Merge {
        how: MergeWay::Squash,
    };
    let ready = [(0, "31 is ready"), (0, "Ready. 4 of 4")];
    // Whichever of the three is closed, Woad has its place.
    let waits = [
        (0, "is stuck"),
        (0, "all three places"),
        (0, "waits for a place"),
    ];
    let solved = [(0, "1169 can be closed"), (0, "Not needed any more")];
    let review = [(0, "wants to look")];
    let conflict = [(0, "has a conflict"), (0, "Conflict since")];
    for (project, number, action, gone) in [
        ("foldmouth", 31, merge(), ready.to_vec()),
        ("foldmouth", 31, close(), ready.to_vec()),
        ("foldmouth", 32, close(), vec![(0, "Rook is repairing it")]),
        ("tinwave", 1169, close(), [&waits[..], &solved].concat()),
        ("tinwave", 1176, close(), [&waits[..], &review].concat()),
        ("tinwave", 1183, close(), [&waits[..], &conflict].concat()),
    ] {
        let what = format!("{number}: {action:?}");
        let decide = |open: &Open| decides(open, project, number, action.clone());
        outlives_nothing(project, &what, decide, &gone);
    }
}

#[tokio::test]
async fn an_agent_says_that_it_opened_a_pull_request_and_not_that_it_is_open() {
    for moment in ["21:50", "08:10", "15:20"] {
        let open = Open::at(moment);
        if moment == "15:20" {
            decides(&open, "tinwave", 1169, PullAction::Close { says: None });
            open.waits(60);
            assert_eq!(open.run("woad").because, "Opened pull request 1205.");
        }
        for project in ["foldmouth", "tinwave"] {
            for said in sentences(&open, project) {
                let rest = said.to_lowercase().replace("opened pull request", "");
                assert!(!rest.contains("pull request"), "at {moment}: {said}");
            }
        }
    }
}

#[tokio::test]
async fn an_agent_says_whether_it_has_the_answer_and_not_who_chose_it() {
    let open = Open::at("15:20");
    let because = || open.run("larch").because;
    // So Larch chooses itself.
    open.answers(RunReply::Agent).unwrap();
    assert_eq!(because(), "It hasn't read your answer yet.");
    open.waits(3);
    assert_eq!(because(), "It has your answer and goes on.");
    open.waits(60);
    assert_eq!(because(), "The last night is dark, as decided.");
    let said = sentences(&open, "foldmouth").join("\n").to_lowercase();
    assert!(!said.contains("you decided"), "{said}");
}

#[tokio::test]
async fn a_stuck_agent_needs_nobody_while_your_words_to_it_wait() {
    let open = Open::at("15:20");
    let needs_help = || open.needs().contains(&"run:madder:stuck".to_owned());
    // That is not about Madder.
    open.says(RunAudience::Everyone, "I'm back at four.");
    assert!(needs_help());
    open.waits(20);

    open.says_to("madder", "How is it going?");
    assert!(!needs_help());
    // It has read them, and they didn't help.
    open.waits(10);
    assert!(needs_help());
}

#[tokio::test]
async fn an_open_question_holds_up_everyone_above() {
    let mut runs = Open::at("15:20").day.since(0).runs;
    let question = runs.iter().find_map(|run| run.question.clone());
    for run in &mut runs {
        if run.run_id == id("rook") {
            run.state = RunState::NeedsYou;
            run.question = question.clone();
        }
    }
    let needs = standing(runs).unwrap().needs;
    // Both have Alder above them, and it counts once.
    assert_eq!(needs[0].holds_up, ["Rook", "Larch", "Bracken", "Alder"]);
}
