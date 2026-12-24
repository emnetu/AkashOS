//! Taking back an answer leaves the day as it would stand by now without it.

use akash_kernel::Kernel;
use akash_proto::{
    Deed, MadeQuery, MessageId, PlaceId, QuestionId, QuestionState, RunAnswer, RunAnswerUndo,
    RunReply, RunResume, RunSince, RunState, RunUnsay, Spot, Viewpoint,
};

use super::reacts::{Open, id};
use crate::Error;

impl Open {
    pub(super) fn choose(&self, choice: u32) -> RunAnswerUndo {
        let run = self.answers(RunReply::Choice { choice }).unwrap();
        let question = run.question.unwrap();
        let QuestionState::Answered {
            seen: Some(seen), ..
        } = question.state
        else {
            panic!("the answer has no way back");
        };
        RunAnswerUndo {
            run_id: run.run_id,
            question_id: question.question_id,
            seen,
        }
    }

    fn refuses(&self, undo: RunAnswerUndo) {
        let before = self.day.since(0);
        assert!(matches!(
            self.day.undo_answer(undo),
            Err(Error::Conflict(_))
        ));
        assert_eq!(self.day.since(0), before);
    }
}

/// Include steps, messages, reports, stuck agents and the pictures made along the way.
/// Only the question's new revision and any fresh receipt can differ.
fn same_day(open: &Open, control: &Open) {
    let runs = control.day.since(0).runs;
    assert_eq!(open.day.since(0).runs.len(), runs.len());
    for run in runs {
        let mut expected = control.day.get(&run.run_id).unwrap();
        let actual = open.day.get(&run.run_id).unwrap();
        if run.run_id == id("larch") {
            let q = expected.run.question.as_mut().unwrap();
            q.question_id = QuestionId("2".into());
            let current = actual.run.question.as_ref().unwrap();
            if let QuestionState::Answered { seen, .. } = &mut q.state
                && let QuestionState::Answered { seen: latest, .. } = &current.state
            {
                assert!(latest.is_some());
                seen.clone_from(latest);
            }
        }
        assert_eq!(actual, expected);
    }
    let since = RunSince { since_ms: 0 };
    assert_eq!(open.day.news(since), control.day.news(since));
    let query = MadeQuery::default();
    assert_eq!(
        open.day.made(&query).unwrap(),
        control.day.made(&query).unwrap()
    );
    assert_eq!(open.waiting(), control.waiting());
}

#[tokio::test]
async fn either_picture_can_be_taken_back_even_after_the_others_have_acted() {
    for choice in [0, 1] {
        for seconds in [0, 3, 30, 45, 150] {
            let open = Open::at("15:20");
            let control = Open::at("15:20");
            let five = ["larch", "madder", "1169", "31", "1183"];
            assert_eq!(open.waiting(), five);
            let undo = open.choose(choice);
            assert_eq!(open.waiting(), &five[1..]);
            let news = open.day.news(RunSince { since_ms: 0 });
            let mut events = news.projects.iter().flat_map(|project| &project.events);
            assert!(!events.any(|e| e.need.as_deref() == Some("run:larch:1")));
            open.waits(seconds);
            control.waits(seconds);
            if seconds >= 45 {
                assert_eq!(open.waiting(), &five[2..]);
            }

            let mut stream = open.day.changed();
            let cursor = *stream.borrow_and_update();
            let restored = open.day.undo_answer(undo).unwrap();
            assert!(restored.cursor > cursor);
            assert!(stream.has_changed().unwrap());
            assert_eq!(*stream.borrow(), restored.cursor);
            assert_eq!(open.day.since(cursor), restored);
            assert_eq!(restored.runs.len(), 12);
            let present = restored.present.unwrap();
            assert_eq!(present.len(), 12);
            assert!(
                restored
                    .runs
                    .iter()
                    .all(|run| present.contains(&run.run_id))
            );
            assert!(open.day.since(restored.cursor).runs.is_empty());

            assert_eq!(open.waiting(), five);
            let question = open.run("larch").question.unwrap();
            assert_eq!(question.state, QuestionState::Open);
            let pictures: Vec<_> = question
                .choices
                .iter()
                .map(|c| c.picture.as_ref().unwrap().made_id.0.as_str())
                .collect();
            assert_eq!(pictures, ["night-windows", "night-moon"]);
            let need = &open.day.world().places[0].standing.needs[0];
            assert_eq!(need.id, "run:larch:1");
            assert_eq!(need.holds_up, ["Larch", "Alder", "Rook"]);
            assert_eq!(need.offers.len(), 2);
            for (offer, choice) in need.offers.iter().zip(0..) {
                assert_eq!(
                    offer.deed,
                    Deed::AnswerRun {
                        run: id("larch"),
                        question: question.question_id.clone(),
                        choice,
                        also: Vec::new(),
                    }
                );
            }
            same_day(&open, &control);
            // An old Learns, report or letter must never wake this branch again.
            open.waits(180);
            control.waits(180);
            same_day(&open, &control);
        }
    }
}

#[tokio::test]
async fn one_receipt_names_one_answer_in_one_day() {
    let open = Open::at("15:20");
    let undo = open.choose(0);
    open.refuses(RunAnswerUndo {
        run_id: id("madder"),
        ..undo.clone()
    });
    open.refuses(RunAnswerUndo {
        question_id: QuestionId("2".into()),
        ..undo.clone()
    });
    open.refuses(RunAnswerUndo {
        seen: String::new(),
        ..undo.clone()
    });
    open.day.undo_answer(undo.clone()).unwrap();
    open.refuses(undo.clone());
    let stale = RunAnswer {
        run_id: id("larch"),
        question_id: undo.question_id.clone(),
        answer: RunReply::Choice { choice: 1 },
    };
    assert!(matches!(open.day.answer(stale), Err(Error::Conflict(_))));
    let again = open.choose(1);
    open.refuses(undo.clone());
    open.day.undo_answer(again).unwrap();
    assert_eq!(open.run("larch").question.unwrap().question_id.0, "3");

    let restarted = Open::at("15:20");
    restarted.refuses(undo.clone());
    let current = restarted.choose(0);
    assert_eq!(current.question_id, undo.question_id);
    assert_ne!(current.seen, undo.seen);
    restarted.refuses(undo);
    restarted.day.undo_answer(current).unwrap();
}

#[tokio::test]
async fn earlier_work_and_the_clock_go_on_without_the_answer() {
    let open = Open::at("14:45 x10");
    let control = Open::at("14:45 x10");
    let spot = Spot { x: 12.0, y: 10.0 };
    let view = Viewpoint {
        x: 14.0,
        y: 85.0,
        zoom: 1.0,
    };
    for day in [&open, &control] {
        day.says_to("alder", "Can I play it tonight?");
        day.says_to("sorrel", "How are the coats?");
        day.day.stop(&id("bracken")).unwrap();
    }
    let undo = open.choose(1);
    open.waits(55);
    assert!(open.day.place_at(&PlaceId("foldmouth".into()), spot));
    open.day.look_from(view);
    // The clock advanced again before the player woke up.
    open.kernel.set_now_ms(open.kernel.now_ms() + 155_000);
    control.waits(210);
    open.day.undo_answer(undo).unwrap();
    let world = open.day.world();
    assert_eq!(world.view, Some(view));
    assert_eq!(world.places[0].spot, Some(spot));
    assert_eq!(open.run("teasel").state, RunState::Working);
    same_day(&open, &control);
    for day in [&open, &control] {
        day.day
            .resume(RunResume {
                run_id: id("bracken"),
                words: None,
                may_change: None,
            })
            .unwrap();
        assert_eq!(day.says_to("rook", "How is house 9?"), "s3");
        day.waits(150);
    }
    same_day(&open, &control);
}

#[tokio::test]
async fn a_later_change_supersedes_an_answer_but_looking_or_a_refusal_doesnt() {
    let open = Open::at("15:20");
    let undo = open.choose(1);
    let seen = open.day.seen(&id("yarrow")).unwrap();
    assert!(open.day.remove(&id("alder")).is_err());
    assert!(open.answers(RunReply::Agent).is_err());
    open.day.undo_answer(undo).unwrap();
    assert_eq!(open.run("yarrow"), seen);

    for action in ["stop", "resume", "say", "unsay", "remove"] {
        let open = Open::at("15:20");
        let words = open.says_to("alder", "Hello");
        let undo = open.choose(0);
        let after = open.day.since(0).cursor;
        match action {
            "stop" => {
                open.day.stop(&id("alder")).unwrap();
            }
            "resume" => {
                open.day
                    .resume(RunResume {
                        run_id: id("yarrow"),
                        words: Some("One more look".into()),
                        may_change: None,
                    })
                    .unwrap();
            }
            "say" => {
                open.says_to("woad", "Is it finished?");
            }
            "unsay" => {
                open.day
                    .unsay(&RunUnsay {
                        message_id: MessageId(words),
                    })
                    .unwrap();
            }
            _ => {
                open.day.remove(&id("yarrow")).unwrap();
            }
        }
        open.refuses(undo);
        let updates = open.day.since(after);
        let larch = updates
            .runs
            .iter()
            .find(|r| r.run_id == id("larch"))
            .unwrap();
        assert!(matches!(
            larch.question.as_ref().unwrap().state,
            QuestionState::Answered { seen: None, .. }
        ));
    }
}

#[tokio::test]
async fn after_undo_the_same_or_the_other_choice_plays_once() {
    for choice in [0, 1] {
        let open = Open::at("15:20");
        let control = Open::at("15:20");
        let first = open.choose(0);
        open.waits(150);
        control.waits(150);
        open.day.undo_answer(first).unwrap();
        open.choose(choice);
        control.choose(choice);
        open.waits(150);
        control.waits(150);
        same_day(&open, &control);
    }
}
