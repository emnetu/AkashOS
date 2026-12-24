//! What the agents of the day do because of the person.

use std::sync::Arc;

use akash_kernel::{Kernel, MemoryKernel};
use akash_proto::{
    MessageState, ProjectId, QuestionState, Run, RunAnswer, RunAudience, RunId, RunReply,
    RunResume, RunSaid, RunSay, RunState, RunUnsay,
};

use crate::{
    Error, Result,
    day::{Day, when::DAY},
};

/// A day whose clock only goes on when somebody waits.
pub struct Open {
    pub kernel: Arc<MemoryKernel>,
    pub day: Day,
}

pub fn id(who: &str) -> RunId {
    RunId(who.into())
}

impl Open {
    pub fn at(moment: &str) -> Self {
        let kernel = Arc::new(MemoryKernel::new(20_000 * DAY).unwrap());
        let day = Day::new(kernel.clone(), moment.parse().unwrap());
        day.opens(0);
        Self { kernel, day }
    }

    pub fn waits(&self, seconds: i64) {
        self.kernel
            .set_now_ms(self.kernel.now_ms() + seconds * 1000);
        self.day.0.play();
    }

    pub fn run(&self, who: &str) -> Run {
        self.day.get(&id(who)).unwrap().run
    }

    fn state(&self, who: &str) -> RunState {
        self.run(who).state
    }

    pub fn answers(&self, answer: RunReply) -> Result<Run> {
        self.day.answer(RunAnswer {
            run_id: id("larch"),
            question_id: self.run("larch").question.unwrap().question_id,
            answer,
        })
    }

    fn goes_on(&self, who: &str, words: Option<&str>) -> Result<Run> {
        self.day.resume(RunResume {
            run_id: id(who),
            words: words.map(str::to_owned),
            may_change: None,
        })
    }

    pub fn says(&self, to: RunAudience, text: &str) -> RunSaid {
        let text = text.into();
        let pull = None;
        self.day.say(RunSay { to, text, pull }).unwrap()
    }

    pub fn says_to(&self, who: &str, text: &str) -> String {
        let runs = vec![id(who)];
        self.says(RunAudience::Runs { runs }, text).message_id.0
    }

    /// How a message stands with one agent.
    fn heard(&self, who: &str, message: &str) -> MessageState {
        let mut messages = self.run(who).messages.into_iter();
        let message = messages.find(|it| it.message_id.0 == message);
        message.unwrap().state
    }

    pub fn needs(&self) -> Vec<String> {
        let standing = self.day.standing(&ProjectId("foldmouth".into()));
        let needs = standing.unwrap().needs.into_iter();
        needs.map(|need| need.id).collect()
    }
}

fn names(runs: &[Run]) -> Vec<&str> {
    runs.iter().map(|run| run.run_id.0.as_str()).collect()
}

#[tokio::test]
async fn a_name_for_a_pending_question_is_local_to_its_project() {
    let day = Open::at("15:20").day;
    let who = id("larch");
    let project = ProjectId("foldmouth".into());
    assert_eq!(day.name_in(&project, &who).as_deref(), Some("Larch"));
    assert_eq!(day.name_in(&ProjectId("tinwave".into()), &who), None);
    assert_eq!(day.name_in(&project, &id("missing")), None);
}

#[tokio::test]
async fn an_answer_sets_everyone_going_who_waited_for_it() {
    let day = Open::at("15:20");
    assert!(day.needs().contains(&"run:larch:1".to_owned()));
    let larch = day.answers(RunReply::Choice { choice: 0 }).unwrap();
    assert_eq!(larch.state, RunState::Working);
    assert!(!day.needs().contains(&"run:larch:1".to_owned()));

    day.waits(10);
    let answered = day.run("larch").question.unwrap().state;
    let QuestionState::Answered { read_ms, .. } = answered else {
        panic!("{answered:?}");
    };
    assert!(read_ms.is_some());

    // Larch tells Alder, Alder asks Bracken, and Bracken asks Rook.
    day.waits(110);
    let larch = day.run("larch");
    assert_eq!(larch.state, RunState::Reported);
    assert!(larch.report.unwrap().0.contains("only the windows"));
    let alder = day.run("alder");
    let waits = |it: &MessageState| *it == MessageState::Queued;
    assert!(!alder.messages.iter().any(|it| waits(&it.state)));
    assert!(alder.last.text.starts_with("Plays the evening"));
    let rook = day.run("rook");
    assert_eq!(rook.last.text, "Hangs a lamp at each of the fourteen doors");
    // On its way Alder has read why Madder hears nothing.
    let madder = day.run("madder");
    assert_eq!((madder.state, madder.stuck), (RunState::Reported, None));
}

#[tokio::test]
async fn the_other_answer_leads_elsewhere() {
    let day = Open::at("15:20");
    let question = day.run("larch").question.unwrap();
    let text = "Something in between".to_owned();
    let refused = day.answers(RunReply::Words { text });
    assert!(matches!(refused, Err(Error::Conflict(_))));

    let text = question.choices[1].answer.0.clone();
    day.answers(RunReply::Words { text }).unwrap();
    let again = day.answers(RunReply::Choice { choice: 0 });
    assert!(matches!(again, Err(Error::Conflict(_))));

    let before = day.run("rook").last;
    day.waits(50);
    assert_eq!(day.state("clove"), RunState::Working);
    day.waits(70);
    let clove = day.run("clove");
    assert_eq!(clove.state, RunState::Reported);
    assert_eq!(clove.because, "The fourth letter has a moon.");
    // Rook hears that it needs no lamps, and goes on with what it was at.
    assert_eq!(day.run("rook").last, before);
}

#[tokio::test]
async fn whoever_works_for_a_stopped_agent_stops_and_goes_on_with_it() {
    let day = Open::at("15:20");
    let at_work = ["alder", "larch", "madder", "sorrel"];
    let before = at_work.map(|who| day.run(who));
    day.day.stop(&id("bracken")).unwrap();
    assert_eq!(day.state("rook"), RunState::Stopped);
    day.day.stop(&id("alder")).unwrap();
    for who in ["alder", "larch", "madder"] {
        assert_eq!(day.state(who), RunState::Stopped, "{who}");
    }
    assert_eq!(day.state("dunlin"), RunState::Reported);
    assert_eq!(day.state("umber"), RunState::Reported);
    assert_eq!(day.state("teasel"), RunState::Working);
    let pulls = ["pull:foldmouth:31:merge", "pull:foldmouth:32:checks"];
    assert_eq!(day.needs(), pulls);

    let refused = day.goes_on("larch", None);
    assert!(matches!(refused, Err(Error::Conflict(why)) if why.contains("Alder")));
    day.waits(3_600);
    assert_eq!(day.state("larch"), RunState::Stopped);

    day.goes_on("alder", None).unwrap();
    // The person stopped this one by itself.
    assert_eq!(day.state("bracken"), RunState::Stopped);
    assert_eq!(day.state("rook"), RunState::Stopped);
    assert_eq!(day.run("alder").last.text, before[0].last.text);
    assert_eq!(day.run("madder").stuck, before[2].stuck);
    day.waits(10);
    let question = day.run("larch").question.unwrap();
    assert_eq!(question.question_id.0, "2");
    assert_eq!(day.needs()[0], "run:larch:1");

    day.goes_on("bracken", None).unwrap();
    assert_eq!(day.run("sorrel").last.text, before[3].last.text);
}

#[tokio::test]
async fn what_an_agent_had_before_it_waits_until_it_goes_on() {
    let day = Open::at("15:20");
    day.answers(RunReply::Agent).unwrap();
    day.waits(10);
    day.day.stop(&id("larch")).unwrap();
    day.waits(3_600);
    assert_eq!(day.state("larch"), RunState::Stopped);
    assert!(day.run("alder").last.text.starts_with("Joins the work"));

    day.goes_on("larch", None).unwrap();
    day.waits(10);
    assert_eq!(day.state("larch"), RunState::Working);
    day.waits(10);
    assert_eq!(day.state("larch"), RunState::Reported);
}

#[tokio::test]
async fn words_to_everyone_wait_read_and_can_be_taken_back() {
    let day = Open::at("15:20");
    let said = day.says(RunAudience::Everyone, "I'm back at four.");
    assert_eq!((said.runs.len(), said.missed.len()), (12, 0));
    let id = said.message_id.0.clone();
    assert_eq!(day.heard("rook", &id), MessageState::Queued);
    day.waits(20);
    let read = |who: &str| matches!(day.heard(who, &id), MessageState::Read { .. });
    assert!(read("rook") && read("larch") && read("woad"));
    // Alder hears nothing before it is through, and nobody wakes up for it.
    assert!(!read("alder") && !read("clove"));

    let words = RunUnsay {
        message_id: said.message_id,
    };
    let back = day.day.unsay(&words).unwrap();
    let mut spared = names(&back.runs);
    spared.sort_unstable();
    assert_eq!(spared, ["alder", "clove", "dunlin", "umber", "yarrow"]);
    assert_eq!(back.missed.len(), 7);
    assert!(back.missed[0].why.ends_with("has read it already."));
    assert_eq!(day.state("clove"), RunState::Reported);
}

#[tokio::test]
async fn words_to_one_agent_are_answered_beside_its_work() {
    let day = Open::at("15:20");
    let before = day.run("rook").last;
    let words = day.says_to("rook", "How is house 9 coming along?");
    day.waits(10);
    let MessageState::Answered { answer, .. } = day.heard("rook", &words) else {
        panic!("{:?}", day.heard("rook", &words));
    };
    assert!(answer.0.contains("sample day"));
    assert_eq!(day.run("rook").last, before);

    // What it is about counts, not the words.
    let day = Open::at("14:45");
    let words = day.says_to("sorrel", "They look like PLASTIC, no?");
    assert_eq!(day.run("sorrel").newest.unwrap().made_id.0, "nine-people");
    day.waits(70);
    let answered = day.heard("sorrel", &words);
    assert!(matches!(answered, MessageState::Answered { .. }));
    let newest = day.run("sorrel").newest.unwrap();
    assert_eq!(
        (newest.made_id.0.as_str(), newest.version),
        ("lighter-coats", 2)
    );
    assert_eq!(day.run("sorrel").made, 1);
}

#[tokio::test]
async fn words_wake_up_an_agent_that_was_done() {
    let day = Open::at("15:20");
    let before = day.run("yarrow");
    let refused = day.goes_on("yarrow", None);
    assert!(matches!(refused, Err(Error::Conflict(_))));
    let words = day.says_to("yarrow", "Can the letters be bigger?");
    assert_eq!(day.state("yarrow"), RunState::Working);
    day.waits(20);
    let after = day.run("yarrow");
    assert!(matches!(
        day.heard("yarrow", &words),
        MessageState::Answered { .. }
    ));
    assert_eq!(after.state, RunState::Reported);
    assert_eq!(
        (after.because, after.report),
        (before.because, before.report)
    );
}

#[tokio::test]
async fn only_a_whole_tree_goes_and_only_when_it_has_ended() {
    let day = Open::at("15:20");
    let refused = |who: &str| match day.day.remove(&id(who)) {
        Err(Error::Conflict(why)) => why,
        other => panic!("{other:?}"),
    };
    assert_eq!(refused("alder"), "Stop this agent first.");
    assert_eq!(
        refused("rook"),
        "Rook works for Alder, so it goes when Alder goes."
    );
    let before = day.day.since(0).cursor;
    day.day.stop(&id("alder")).unwrap();
    day.day.remove(&id("alder")).unwrap();
    assert_eq!(day.day.since(before).present.unwrap().len(), 4);
    assert!(matches!(day.day.get(&id("rook")), Err(Error::Missing(_))));
    let made = serde_json::from_str(r#"{"project_id": "foldmouth"}"#).unwrap();
    assert!(day.day.made(&made).unwrap().made.is_empty());
}
