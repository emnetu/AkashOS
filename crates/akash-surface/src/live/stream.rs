//! What the service sends while it answers: what is shown, and then what is said about it.

use std::sync::Arc;

use akash_proto::{
    AgentEvent, MemoryAnswer, Notice, NoticeReason, Sentence, Stage, ViewSpec, Words,
};

const BROKEN: &str = "The answer was interrupted. Please ask again.";
const INVALID: &str = "The service sent an answer this surface could not read.";
const CUT_OFF: &str = "The connection broke off.";
/// The limits that `check_view` holds a kept answer to.
const MAX_ABOUT: usize = 4;
const MAX_SENTENCES: usize = 24;
const MAX_WHY: usize = 280;

/// What came of a question, once it is over.
pub enum Answer {
    /// With everything that was said about it.
    View(Arc<ViewSpec>, Option<MemoryAnswer>),
    Notice(Notice, Option<MemoryAnswer>),
}

/// What is heard on the way there.
pub enum Heard {
    Stage(Stage),
    /// What is shown. It never changes. If somebody is about to say something about it, it
    /// has `words`, and they are still empty.
    View(Arc<ViewSpec>),
    /// Everything that was said about it so far, and what ended it if the service said so.
    Words(Words, Option<NoticeReason>),
}

#[derive(Default)]
pub(super) struct Stream {
    partial: Vec<u8>,
    answer: Option<Answer>,
    words: Option<Words>,
    done: bool,
}

impl Stream {
    // A fetch chunk can end inside a UTF-8 character, or contain several events.
    pub fn push(&mut self, bytes: &[u8], heard: &mut impl FnMut(Heard)) -> Result<(), String> {
        for part in bytes.split_inclusive(|&b| b == b'\n') {
            if self.partial.len() + part.len() > 8 * 1024 * 1024 {
                return Err("This answer is too large to draw.".into());
            }
            self.partial.extend_from_slice(part);
            if part.last() == Some(&b'\n') {
                if !self.partial.iter().all(u8::is_ascii_whitespace) {
                    let event = serde_json::from_slice(&self.partial).map_err(|_| INVALID)?;
                    self.event(event, heard)?;
                }
                self.partial.clear();
            }
        }
        Ok(())
    }

    pub fn event(
        &mut self,
        event: AgentEvent,
        heard: &mut impl FnMut(Heard),
    ) -> Result<(), String> {
        if self.done {
            return Err(INVALID.into());
        }
        // Only somebody who was announced and hasn't stopped can say something.
        let speaking = self
            .words
            .as_mut()
            .filter(|words| words.stopped.is_none() && self.answer.is_some());
        match (event, speaking) {
            (AgentEvent::Thinking { stage }, None) if self.answer.is_none() => {
                heard(Heard::Stage(stage));
            }
            (AgentEvent::Thinking { .. }, Some(_)) => {}
            (AgentEvent::View { mut view, coming }, None) if self.answer.is_none() => {
                self.words = coming.map(Words::new);
                view.words = self.words.clone().map(Box::new);
                let view = Arc::new(view);
                self.answer = Some(Answer::View(view.clone(), None));
                heard(Heard::View(view));
            }
            (AgentEvent::Said { model, sentence }, Some(words)) => {
                if !fits(words, &sentence) {
                    return Err(INVALID.into());
                }
                words.model = model;
                words.sentences.push(sentence);
                heard(Heard::Words(words.clone(), None));
            }
            (AgentEvent::Notice { notice }, Some(words)) => {
                let reason = notice.reason;
                words.stopped = Some(why(notice));
                heard(Heard::Words(words.clone(), Some(reason)));
            }
            (AgentEvent::Notice { notice }, None) if self.answer.is_none() => {
                self.answer = Some(Answer::Notice(notice, None));
            }
            (AgentEvent::Done { memory, .. }, _) => {
                let Some(Answer::View(_, used) | Answer::Notice(_, used)) = &mut self.answer else {
                    return Err(INVALID.into());
                };
                *used = memory;
                self.done = true;
            }
            _ => return Err(INVALID.into()),
        }
        Ok(())
    }

    /// The end, however it came. A view that has been shown is whole and was checked, so it
    /// stays even if the rest got lost. Then only the words say that they stopped.
    pub fn finish(
        mut self,
        mut read: Result<(), String>,
        heard: &mut impl FnMut(Heard),
    ) -> Result<Answer, String> {
        if read.is_ok() && !self.partial.is_empty() {
            read = self.push(b"\n", heard);
        }
        if read.is_ok() && !self.done {
            let shown = matches!(self.answer, Some(Answer::View(..)));
            read = Err(if shown { CUT_OFF } else { BROKEN }.into());
        }
        let Some(Answer::View(mut view, used)) = self.answer else {
            return read.and_then(|()| self.answer.ok_or_else(|| BROKEN.into()));
        };
        if let Some(mut words) = self.words {
            if let (Err(why), None) = (read, &words.stopped) {
                words.stopped = Some(why);
                heard(Heard::Words(words.clone(), None));
            }
            Arc::make_mut(&mut view).words = Some(Box::new(words));
        }
        Ok(Answer::View(view, used))
    }
}

/// Whether there is room for it. The room was kept before anything was said.
fn fits(words: &Words, sentence: &Sentence) -> bool {
    let said = sentence.text.chars();
    !sentence.text.trim().is_empty()
        && !said.clone().any(char::is_control)
        && sentence.about.len() <= MAX_ABOUT
        && words.sentences.len() < MAX_SENTENCES
        && words.letters() + said.count() <= words.room.letters()
}

/// Why nothing more is said, in one or two sentences.
pub fn why(notice: Notice) -> String {
    let why = match notice.detail.trim() {
        "" => &notice.title,
        detail => detail,
    };
    why.chars().take(MAX_WHY).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTICE: &str = r#"{"type":"notice","notice":{"reason":"nothing_found","title":"Not here","detail":"It isn’t in this set.","can_compose_locally":false}}"#;
    const DONE: &str =
        r#"{"type":"done","timing":{"gather_ms":3,"compose_ms":2,"check_ms":1,"total_ms":6}}"#;

    fn hear(stages: &mut Vec<Stage>) -> impl FnMut(Heard) {
        |heard| match heard {
            Heard::Stage(stage) => stages.push(stage),
            _ => panic!("only stages were sent"),
        }
    }

    #[test]
    fn stages_arrive_immediately_even_with_a_split_multibyte_notice() {
        let mut stream = Stream::default();
        let mut stages = vec![];
        let data = format!("{{\"type\":\"thinking\",\"stage\":\"gathering\"}}\r\n{NOTICE}\n{DONE}");
        let split = data.find('’').unwrap() + 1;
        stream
            .push(&data.as_bytes()[..split], &mut hear(&mut stages))
            .unwrap();
        assert_eq!(stages, [Stage::Gathering]);
        let read = stream.push(&data.as_bytes()[split..], &mut |_| unreachable!());
        assert!(
            matches!(stream.finish(read, &mut |_| {}), Ok(Answer::Notice(n, None)) if n.detail == "It isn’t in this set.")
        );
    }

    #[test]
    fn the_last_line_carries_the_memories_separately_from_the_answer() {
        let mut stream = Stream::default();
        let notice = NOTICE.replace("nothing_found", "memory");
        stream
            .push(format!("{notice}\n").as_bytes(), &mut |_| {})
            .unwrap();
        let mut done: serde_json::Value = serde_json::from_str(DONE).unwrap();
        done["memory"] = serde_json::json!({"kind":"matched", "ids":["one"], "confidence":"clear"});
        let read = stream.push(done.to_string().as_bytes(), &mut |_| {});
        let Ok(Answer::Notice(_, Some(MemoryAnswer::Matched { ids, .. }))) =
            stream.finish(read, &mut |_| {})
        else {
            panic!("missing citation");
        };
        assert_eq!(ids, [akash_proto::MemoryId("one".into())]);
    }

    #[test]
    fn an_interrupted_or_ambiguous_answer_never_lands() {
        for data in [
            format!("{NOTICE}\n"),
            format!("{DONE}\n"),
            format!("{NOTICE}\n{NOTICE}\n{DONE}\n"),
            format!("{NOTICE}\n{DONE}\n{DONE}\n"),
            format!("{NOTICE}\npartial"),
        ] {
            let mut stream = Stream::default();
            let read = stream.push(data.as_bytes(), &mut |_| {});
            assert!(stream.finish(read, &mut |_| {}).is_err());
        }
    }

    const VIEW: &str = r#"{"type":"view","view":{"version":1,"id":"a","request":"My mail","title":"Mail","layout":"focus","cards":[],"followups":[],"provenance":{"by":"local"},"created_ms":0}}"#;

    fn coming() -> String {
        let ends = VIEW.strip_suffix('}').unwrap();
        format!(r#"{ends},"coming":{{"provider":"copilot","room":"short"}}}}"#)
    }

    fn said(text: &str) -> String {
        format!(r#"{{"type":"said","model":"small","sentence":{{"text":"{text}"}}}}"#)
    }

    /// What was heard on the way, in short, and how it ended.
    fn run(lines: &[&str]) -> (Vec<String>, Result<Answer, String>) {
        let mut all = vec![];
        let mut heard = |what| {
            all.push(match what {
                Heard::Stage(_) => "stage".into(),
                Heard::View(view) => format!("view {}", view.words.is_some()),
                Heard::Words(words, _) => {
                    let said = words.sentences.iter().map(|it| it.text.as_str());
                    let stopped = words.stopped.as_deref().map(|why| format!("({why})"));
                    said.map(String::from)
                        .chain(stopped)
                        .collect::<Vec<_>>()
                        .join(" ")
                }
            });
        };
        let mut stream = Stream::default();
        let read = stream.push(lines.join("\n").as_bytes(), &mut heard);
        let ended = stream.finish(read, &mut heard);
        (all, ended)
    }

    #[test]
    fn the_view_is_there_before_a_word_is_said() {
        let (heard, ended) = run(&[&coming(), &said("Two."), &said("One is late."), DONE]);
        assert_eq!(heard, ["view true", "Two.", "Two. One is late."]);
        let Ok(Answer::View(view, None)) = ended else {
            panic!("the view was lost");
        };
        let words = view.words.as_ref().unwrap();
        assert_eq!((words.sentences.len(), words.model.as_str()), (2, "small"));
        assert_eq!(words.stopped, None);
    }

    #[test]
    fn words_that_break_off_leave_everything_that_was_shown() {
        let refused = NOTICE.replace("It isn’t in this set.", "Out of words.");
        let long = said(&"a".repeat(300));
        for (rest, why) in [
            (vec![refused.as_str(), DONE], "Out of words."),
            (vec![], CUT_OFF),
            (vec!["not an event"], INVALID),
            (vec![&long, DONE], INVALID),
            (vec![VIEW, DONE], INVALID),
        ] {
            let lines = [
                vec![coming(), said("Two.")],
                rest.iter().map(|&it| it.into()).collect(),
            ];
            let lines = lines.concat();
            let (heard, ended) = run(&lines.iter().map(String::as_str).collect::<Vec<_>>());
            assert_eq!(heard, ["view true", "Two.", &format!("Two. ({why})")]);
            let Ok(Answer::View(view, None)) = ended else {
                panic!("the view was lost: {why}");
            };
            assert_eq!(view.words.as_ref().unwrap().stopped.as_deref(), Some(why));
        }
    }

    #[test]
    fn nobody_says_anything_unannounced() {
        for (first, next) in [
            (VIEW, said("Two.")),
            (NOTICE, said("Two.")),
            (VIEW, VIEW.into()),
        ] {
            let (heard, _) = run(&[first, &next, DONE]);
            assert!(heard.iter().all(|heard| heard == "view false"), "{heard:?}");
        }
    }
}
