//! The pull requests of the day: what waits for the person, and what comes of a decision.

use akash_proto::{
    DoPull, MergeWay, MessageId, MessageState, Need, NeedFrom, PlanPull, ProjectId, PullAction,
    PullCheckState, PullDone, PullMerging, PullPlan, PullRequest, PullRequests, PullTurn,
    RunAudience, RunSay, RunState, RunUnsay,
};
use serde_json::Value;

use super::{
    day,
    reacts::{Open, id},
};
use crate::{Error, Result};

const CLOSE: PullAction = PullAction::Close { says: None };
const MERGE: PullAction = PullAction::Merge {
    how: MergeWay::Squash,
};
/// What the person has to decide at a quarter to three and later.
const ALL: [&str; 5] = ["larch", "madder", "1169", "31", "1183"];
const WITHOUT_1169: [&str; 4] = ["larch", "madder", "31", "1183"];

fn project(name: &str) -> ProjectId {
    ProjectId(name.into())
}

fn conflict<T: std::fmt::Debug>(answer: Result<T>) -> String {
    match answer {
        Err(Error::Conflict(why)) => why,
        other => panic!("{other:?}"),
    }
}

impl Open {
    fn pulls(&self, of: &str) -> PullRequests {
        self.day.pulls(&project(of)).unwrap()
    }

    fn pull(&self, of: &str, number: u64) -> PullRequest {
        let mut mine = self.pulls(of).mine.into_iter();
        mine.find(|pull| pull.number == number).unwrap()
    }

    fn turn(&self, of: &str, number: u64) -> PullTurn {
        self.pull(of, number).standing.turn
    }

    fn plan(&self, of: &str, number: u64, action: PullAction) -> Result<PullPlan> {
        self.day.pull_plan(PlanPull {
            project_id: project(of),
            number,
            head: self.pull(of, number).head,
            action,
        })
    }

    fn says_yes(&self, of: &str, seen: &str) -> Result<PullDone> {
        self.day.pull_do(&DoPull {
            project_id: project(of),
            seen: seen.into(),
        })
    }

    fn decides(&self, of: &str, number: u64, action: PullAction) -> PullDone {
        let plan = self.plan(of, number, action).unwrap();
        self.says_yes(of, &plan.seen).unwrap()
    }

    fn sends_back(&self, number: u64, who: &str) -> Result<MessageId> {
        let said = self.day.say(RunSay {
            to: RunAudience::Runs {
                runs: vec![id(who)],
            },
            text: "Please look at it once more.".into(),
            pull: Some(number),
        });
        said.map(|said| said.message_id)
    }

    /// Everything that waits for the person, in all projects, as one press after another shows
    /// it.
    pub(super) fn waiting(&self) -> Vec<String> {
        let places = self.day.world().places.into_iter();
        let mut needs: Vec<Need> = places.flat_map(|place| place.standing.needs).collect();
        needs.sort_by_key(Need::urgency);
        let names = needs.into_iter().map(|need| match need.from {
            NeedFrom::Run { run } => run.0,
            NeedFrom::PullRequest { number, .. } => number.to_string(),
            other => panic!("{other:?}"),
        });
        names.collect()
    }
}

#[tokio::test]
async fn at_each_moment_exactly_those_wait_who_are_written_down() {
    for moment in day()["moments"].as_array().unwrap() {
        let at = match &moment["at"] {
            Value::String(at) => at,
            at => at["time"].as_str().unwrap(),
        };
        let open = Open::at(at);
        let written = moment["needs_you"].as_array().unwrap().iter();
        let written: Vec<_> = written.map(|who| who.as_str().unwrap()).collect();
        assert_eq!(open.waiting(), written, "at {at}");
        let morning = at == "08:10";
        let line = match morning {
            true => "3 of 3 places are taken. 1169 isn't needed any more.",
            false => "3 of 3 places are taken. Close 1169 and Woad's fix can go in.",
        };
        assert_eq!(open.pulls("tinwave").line, line, "at {at}");
        assert_eq!(open.pulls("tinwave").next.is_empty(), morning, "at {at}");
    }
}

#[tokio::test]
async fn whoever_only_waits_for_a_place_is_named_where_one_can_be_freed() {
    let open = Open::at("15:20");
    let standing = open.day.standing(&project("tinwave")).unwrap();
    let ids: Vec<_> = standing.needs.iter().map(|need| need.id.as_str()).collect();
    assert_eq!(
        ids,
        ["pull:tinwave:1169:solved", "pull:tinwave:1183:conflict"]
    );
    assert_eq!(standing.needs[0].holds_up, ["Woad"]);
    assert!(standing.needs[1].holds_up.is_empty());
    let ready: Vec<_> = open.pulls("tinwave").next;
    let ready: Vec<_> = ready.iter().map(|it| (&*it.run.name, it.ready)).collect();
    assert_eq!(ready, [("Woad", true), ("Teasel", false)]);

    let foldmouth = open.pulls("foldmouth");
    assert_eq!(foldmouth.line, "2 are open. 31 is ready.");
    assert_eq!(foldmouth.places.most, None);
    assert_eq!(open.pulls("jam-labels").line, "Nothing is open.");
    let nowhere = open.day.pulls(&project("nowhere"));
    assert!(matches!(nowhere, Err(Error::Missing(_))));
}

#[tokio::test]
async fn each_one_says_what_it_is_about_and_how_its_checks_went() {
    let open = Open::at("15:20");
    let mut seen = 0;
    for (of, checks) in [("foldmouth", 4), ("tinwave", 61)] {
        for pull in open.pulls(of).mine {
            let number = pull.number;
            assert!(pull.agent.is_some() && pull.what.is_some(), "{number}");
            assert!(!pull.about.0.is_empty() && !pull.branch.0.is_empty());
            assert_eq!((pull.head.len(), pull.checks.len()), (40, checks));
            assert_eq!(pull.issues.len(), usize::from(of == "tinwave"), "{number}");
            let failed = pull.checks.iter();
            let failed = failed.filter(|check| check.state == PullCheckState::Failed);
            assert_eq!(failed.count(), usize::from(number == 32), "{number}");
            seen += 1;
        }
    }
    assert_eq!(seen, 5);
    let houses = open.pull("foldmouth", 32);
    let says = houses.checks[0].says.as_ref().unwrap();
    assert_eq!(says.0, "houses/house-09.png has 3.4 MB");
    assert_eq!(houses.standing.turn, PullTurn::Agent);
}

#[tokio::test]
async fn a_freed_place_waits_until_nobody_can_take_the_closing_back() {
    // What follows from a press takes as long when the rest of the day goes faster.
    for moment in ["15:20", "14:45 x10"] {
        let open = Open::at(moment);
        assert_eq!(open.waiting(), ALL, "{moment}");
        let (before, woad) = (open.pulls("tinwave"), open.run("woad"));
        assert_eq!((before.places.taken, before.places.most), (3, Some(3)));

        let done = open.decides("tinwave", 1169, CLOSE);
        let back = done.back.unwrap();
        assert_eq!(back.does, PullAction::Reopen);
        assert_eq!(
            back.says,
            "It can be opened again until Woad takes its place."
        );
        assert_eq!(back.until_ms, Some(done.at_ms + 60_000));
        let closed = open.pulls("tinwave");
        assert_eq!(closed.line, "2 of 3 places are taken. Woad is next.");
        assert!(closed.version > before.version);
        // Woad waits no longer for the person, so its fix isn't one more thing to decide.
        assert_eq!(open.waiting(), WITHOUT_1169);
        assert_eq!(open.run("woad").stuck, None);

        open.waits(30);
        assert_eq!(open.waiting(), WITHOUT_1169);
        open.says_yes("tinwave", &back.seen).unwrap();
        assert_eq!(open.waiting(), ALL);
        assert_eq!(open.run("woad").stuck, woad.stuck);
        assert_eq!(open.pull("tinwave", 1169).standing, before.mine[0].standing);
        conflict(open.says_yes("tinwave", &back.seen));

        // The first closing would be over now, but the second one isn't.
        open.waits(5);
        let back = open.decides("tinwave", 1169, CLOSE).back.unwrap();
        open.waits(59);
        assert_eq!(open.pulls("tinwave").places.taken, 2, "{moment}");
        assert_eq!(open.run("woad").state, RunState::Working);
        open.waits(1);
        let after = open.pulls("tinwave");
        assert_eq!((after.places.taken, after.places.most), (3, Some(3)));
        assert_eq!(open.run("woad").state, RunState::Reported);
        let fix = open.pull("tinwave", 1205);
        assert_eq!(fix.agent.unwrap().run_id, id("woad"));
        assert_eq!(fix.standing.turn, PullTurn::Checks);
        open.waits(20);
        let fix = open.pull("tinwave", 1205).standing;
        assert_eq!(fix.line, "Waits for a review.");
        assert_eq!(open.waiting(), WITHOUT_1169);
        let late = open.says_yes("tinwave", &back.seen);
        assert_eq!(conflict(late), "Its place is taken.");
    }
}

#[tokio::test]
async fn one_that_was_sent_back_comes_back_when_its_agent_has_heard_it() {
    // Dunlin was done and takes up nothing else. Teasel answers beside its other work.
    for (of, number, who) in [("foldmouth", 31, "dunlin"), ("tinwave", 1183, "teasel")] {
        let open = Open::at("15:20");
        let before = open.pull(of, number);
        let words = open.sends_back(number, who).unwrap();
        let run = open.run(who);
        let message = run.messages.iter().find(|it| it.message_id == words);
        assert_eq!(message.unwrap().pull, Some(number));
        let standing = open.pull(of, number).standing;
        assert_eq!(standing.turn, PullTurn::Agent);
        assert_eq!(standing.line, format!("{} is at it again.", run.name));
        assert!(!open.waiting().contains(&number.to_string()));

        // Nobody has read it yet, so it is as if nothing had been said.
        let unsaid = open.day.unsay(&RunUnsay { message_id: words });
        unsaid.unwrap();
        assert_eq!(open.pull(of, number).standing, before.standing);

        let words = open.sends_back(number, who).unwrap();
        open.waits(20);
        let messages = open.run(who).messages;
        let message = messages.into_iter().find(|it| it.message_id == words);
        let state = message.unwrap().state;
        assert!(matches!(state, MessageState::Answered { .. }), "{state:?}");
        let after = open.pull(of, number);
        assert_eq!(after.standing.line, before.standing.line);
        assert!(after.standing.since_ms > before.standing.since_ms);
        assert!(open.waiting().contains(&number.to_string()));
    }

    let open = Open::at("15:20");
    let before = open.run("umber").messages;
    open.decides("tinwave", 1169, CLOSE);
    conflict(open.sends_back(1169, "umber"));
    assert_eq!(open.run("umber").messages, before);
}

#[tokio::test]
async fn a_yes_counts_once_and_only_for_what_was_shown() {
    let open = Open::at("15:20");
    let changed = "Something has changed since you read this.";
    let plan = open.plan("tinwave", 1169, CLOSE).unwrap();
    let will: Vec<_> = plan.will.iter().map(|it| it.says.as_str()).collect();
    assert_eq!(
        will,
        ["Without merging", "That frees one of your three places"]
    );
    assert_eq!(conflict(open.says_yes("foldmouth", &plan.seen)), changed);
    assert_eq!(open.pulls("tinwave").places.taken, 3);

    // Who takes its place was part of what they read.
    let plan = open.plan("tinwave", 1169, CLOSE).unwrap();
    open.day.stop(&id("woad")).unwrap();
    assert_eq!(conflict(open.says_yes("tinwave", &plan.seen)), changed);
    let plan = open.plan("tinwave", 1169, CLOSE).unwrap();
    assert_eq!(plan.way_back, "It can be opened again.");
    let done = open.says_yes("tinwave", &plan.seen).unwrap();
    assert_eq!(done.back.unwrap().until_ms, None);
    assert_eq!(conflict(open.says_yes("tinwave", &plan.seen)), changed);

    let plan = open.plan("foldmouth", 31, MERGE).unwrap();
    open.sends_back(31, "dunlin").unwrap();
    assert_eq!(conflict(open.says_yes("foldmouth", &plan.seen)), changed);
    let old = open.day.pull_plan(PlanPull {
        project_id: project("foldmouth"),
        number: 31,
        head: "0".repeat(40),
        action: MERGE,
    });
    assert_eq!(conflict(old), changed);
}

#[tokio::test]
async fn nothing_goes_in_that_others_decide_about_or_that_isnt_ready() {
    let open = Open::at("15:20");
    for (of, number, why) in [
        ("tinwave", 1183, "The maintainers of Tinwave decide that."),
        ("foldmouth", 32, "One check failed."),
    ] {
        let plan = open.plan(of, number, MERGE).unwrap();
        assert_eq!(plan.stops.as_deref(), Some(why));
        assert_eq!(conflict(open.says_yes(of, &plan.seen)), why);
    }
    assert_eq!(open.waiting(), ALL);
}

#[tokio::test]
async fn an_answer_shows_every_letter_before_others_can_read_it() {
    let open = Open::at("15:20");
    let answer = |says: &str| PullAction::Answer { says: says.into() };
    let empty = open.plan("tinwave", 1176, answer("  "));
    assert!(matches!(empty, Err(Error::Invalid(_))));
    let words = "Take your time, <b>Odile</b>.";
    let plan = open.plan("tinwave", 1176, answer(words)).unwrap();
    assert_eq!(plan.writes.as_deref(), Some(words));
    let done = open.says_yes("tinwave", &plan.seen).unwrap();
    assert_eq!(done.back, None);
    let line = open.pull("tinwave", 1176).standing.line;
    assert_eq!(line, "Waits for a review. You have answered Odile.");
}

#[tokio::test]
async fn a_second_one_takes_back_what_went_in() {
    let open = Open::at("15:20");
    let back = open.decides("foldmouth", 31, MERGE).back.unwrap();
    assert_eq!((back.does, back.until_ms), (PullAction::Revert, None));
    assert_eq!(open.pulls("foldmouth").line, "One is open.");
    // Dunlin's work went in with it, so nobody has to look at that by itself.
    assert_eq!(open.waiting(), ["larch", "madder", "1169", "1183"]);

    open.says_yes("foldmouth", &back.seen).unwrap();
    assert_eq!(open.turn("foldmouth", 33), PullTurn::Checks);
    open.waits(20);
    let second = open.pull("foldmouth", 33);
    assert_eq!(second.merging, PullMerging::Clean);
    assert_eq!(second.standing.turn, PullTurn::Yours);
    assert!(open.waiting().contains(&"33".to_owned()));
    conflict(open.says_yes("foldmouth", &back.seen));
}

#[tokio::test]
async fn only_what_reads_differently_has_a_higher_version() {
    let open = Open::at("15:20");
    let versions = || ["foldmouth", "tinwave"].map(|of| open.pulls(of).version);
    let before = versions();
    open.waits(5);
    open.says_to("rook", "How is house 9 coming along?");
    assert_eq!(versions(), before);
    open.decides("tinwave", 1169, CLOSE);
    let after = versions();
    assert_eq!(after[0], before[0]);
    assert!(after[1] > before[1]);
}

#[tokio::test]
async fn taking_an_answer_back_keeps_earlier_closings_and_later_previews() {
    let open = Open::at("15:20");
    open.decides("tinwave", 1169, CLOSE);
    let undo = open.choose(0);
    open.waits(80);
    // The earlier closing has given Woad a place and its checks have finished.
    let list = open.pulls("tinwave");
    assert_eq!(open.turn("tinwave", 1205), PullTurn::Others);
    let plan = open.plan("foldmouth", 31, MERGE).unwrap();
    open.waits(10);
    open.day.undo_answer(undo).unwrap();
    assert_eq!(open.waiting(), WITHOUT_1169);
    assert_eq!(open.pulls("tinwave").version, list.version);
    assert_eq!(open.turn("tinwave", 1205), PullTurn::Others);
    open.says_yes("foldmouth", &plan.seen).unwrap();
}

#[tokio::test]
async fn a_pull_decision_supersedes_an_answer_even_at_the_same_instant() {
    let open = Open::at("15:20");
    let undo = open.choose(1);
    let back = open.decides("tinwave", 1169, CLOSE).back.unwrap();
    let closed = open.pulls("tinwave");
    conflict(open.day.undo_answer(undo.clone()));
    assert_eq!(open.pulls("tinwave"), closed);
    open.says_yes("tinwave", &back.seen).unwrap();
    conflict(open.day.undo_answer(undo));
    assert_eq!(open.waiting(), ["madder", "1169", "31", "1183"]);
}
