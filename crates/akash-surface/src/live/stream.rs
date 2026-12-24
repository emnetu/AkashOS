use akash_proto::{AgentEvent, MemoryAnswer, Notice, Sentence, Stage, ViewSpec, Words};

const BROKEN: &str = "The answer was interrupted. Please ask again.";
const INVALID: &str = "The service sent an answer this surface could not read.";

/// What came of a question.
pub enum Answer {
    /// With everything that a model said about it.
    View(ViewSpec, Option<MemoryAnswer>),
    Notice(Notice, Option<MemoryAnswer>),
}

/// What happens on the way there, as it happens.
pub enum Step {
    Stage(Stage),
    /// The answer. It never changes: what comes afterwards are only [`Step::Said`] and
    /// [`Step::Stopped`], and only when it has [`Words`], which are empty here.
    View(ViewSpec),
    Said {
        model: String,
        sentence: Sentence,
    },
    /// Nobody will say more, though more was to come. Everything that is there stays.
    Stopped(Notice),
}

#[derive(Default)]
pub(super) struct Stream {
    partial: Vec<u8>,
    answer: Option<Answer>,
    done: bool,
}

impl Stream {
    // A fetch chunk can end inside a UTF-8 character, or contain several events.
    pub fn push(&mut self, bytes: &[u8], mut step: impl FnMut(Step)) -> Result<(), String> {
        for part in bytes.split_inclusive(|&b| b == b'\n') {
            if self.partial.len() + part.len() > 8 * 1024 * 1024 {
                return Err("This answer is too large to draw.".into());
            }
            self.partial.extend_from_slice(part);
            if part.last() == Some(&b'\n') {
                if !self.partial.iter().all(u8::is_ascii_whitespace) {
                    let event = serde_json::from_slice(&self.partial).map_err(|_| INVALID)?;
                    self.event(event, &mut step)?;
                }
                self.partial.clear();
            }
        }
        Ok(())
    }

    /// What somebody may still add to.
    fn words(&mut self) -> Option<&mut Words> {
        match &mut self.answer {
            Some(Answer::View(view, _)) => {
                view.words.as_deref_mut().filter(|w| w.stopped.is_none())
            }
            _ => None,
        }
    }

    pub fn event(&mut self, event: AgentEvent, mut step: impl FnMut(Step)) -> Result<(), String> {
        if self.done {
            return Err(INVALID.into());
        }
        match event {
            AgentEvent::Thinking { stage } if self.answer.is_none() => step(Step::Stage(stage)),
            AgentEvent::View { mut view, coming } if self.answer.is_none() => {
                view.words = coming.map(|coming| Box::new(Words::new(coming)));
                step(Step::View(view.clone()));
                self.answer = Some(Answer::View(view, None));
            }
            AgentEvent::Said { model, sentence } => {
                let words = self.words().ok_or(INVALID)?;
                words.model.clone_from(&model);
                words.sentences.push(sentence.clone());
                if words.letters() > words.room.letters() {
                    return Err(INVALID.into());
                }
                step(Step::Said { model, sentence });
            }
            AgentEvent::Notice { notice } if self.answer.is_none() => {
                self.answer = Some(Answer::Notice(notice, None))
            }
            AgentEvent::Notice { notice } => {
                self.words().ok_or(INVALID)?.stopped = Some(notice.detail.clone());
                step(Step::Stopped(notice));
            }
            AgentEvent::Done { memory, .. } => {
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

    /// The connection ended before the answer did. What is there stays, and says so.
    pub fn broken(mut self, why: String) -> Result<Answer, String> {
        if self.done || matches!(self.answer, Some(Answer::View(..))) {
            let done = self.done;
            if let Some(words) = self.words().filter(|_| !done) {
                words.stopped = Some(why);
            }
            return self.answer.ok_or_else(|| BROKEN.into());
        }
        Err(why)
    }

    pub fn finish(mut self) -> Result<Answer, String> {
        if !self.partial.is_empty() {
            self.push(b"\n", |_| {})?;
        }
        if !self.done {
            return Err(BROKEN.into());
        }
        self.answer.ok_or_else(|| BROKEN.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTICE: &str = r#"{"type":"notice","notice":{"reason":"nothing_found","title":"Not here","detail":"It isn’t in this set.","can_compose_locally":false}}"#;
    const DONE: &str =
        r#"{"type":"done","timing":{"gather_ms":3,"compose_ms":2,"check_ms":1,"total_ms":6}}"#;

    #[test]
    fn stages_arrive_immediately_even_with_a_split_multibyte_notice() {
        let mut stream = Stream::default();
        let mut stages = vec![];
        let data = format!("{{\"type\":\"thinking\",\"stage\":\"gathering\"}}\r\n{NOTICE}\n{DONE}");
        let split = data.find('’').unwrap() + 1;
        stream
            .push(&data.as_bytes()[..split], |step| {
                if let Step::Stage(stage) = step {
                    stages.push(stage);
                }
            })
            .unwrap();
        assert_eq!(stages, [Stage::Gathering]);
        stream
            .push(&data.as_bytes()[split..], |_| unreachable!())
            .unwrap();
        assert!(
            matches!(stream.finish(), Ok(Answer::Notice(n, None)) if n.detail == "It isn’t in this set.")
        );
    }

    #[test]
    fn the_last_line_carries_the_memories_separately_from_the_answer() {
        let mut stream = Stream::default();
        let notice = NOTICE.replace("nothing_found", "memory");
        stream
            .push(format!("{notice}\n").as_bytes(), |_| {})
            .unwrap();
        let mut done: serde_json::Value = serde_json::from_str(DONE).unwrap();
        done["memory"] = serde_json::json!({"kind":"matched", "ids":["one"], "confidence":"clear"});
        stream.push(done.to_string().as_bytes(), |_| {}).unwrap();
        let Ok(Answer::Notice(_, Some(MemoryAnswer::Matched { ids, .. }))) = stream.finish() else {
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
            assert!(
                stream
                    .push(data.as_bytes(), |_| {})
                    .and_then(|_| stream.finish())
                    .is_err()
            );
        }
    }

    fn view(coming: bool) -> String {
        let mut line = serde_json::json!({"type": "view", "view": {
            "version": 1, "id": "v-1", "request": "What needs a reply?", "title": "Three letters",
            "layout": "column", "cards": [], "provenance": {"by": "local"}, "created_ms": 0,
        }});
        if coming {
            line["coming"] = serde_json::json!({"provider": "copilot", "room": "short"});
        }
        format!("{line}\n")
    }

    const SAID: &str = r#"{"type":"said","model":"m","sentence":{"text":"Kenji first."}}"#;

    #[test]
    fn a_view_is_there_before_the_words_and_stays_when_they_stop() {
        let mut stream = Stream::default();
        let mut steps = vec![];
        let mut push = |stream: &mut Stream, line: String| {
            let step = |step| {
                steps.push(match step {
                    Step::Stage(_) => "stage",
                    Step::View(view) if view.words.is_some() => "view, more to come",
                    Step::View(_) => "view",
                    Step::Said { .. } => "said",
                    Step::Stopped(_) => "stopped",
                });
            };
            stream.push(line.as_bytes(), step)
        };
        push(&mut stream, view(true)).unwrap();
        push(&mut stream, format!("{SAID}\n")).unwrap();
        push(&mut stream, format!("{NOTICE}\n")).unwrap();
        push(&mut stream, format!("{DONE}\n")).unwrap();
        assert_eq!(steps, ["view, more to come", "said", "stopped"]);
        let Ok(Answer::View(view, None)) = stream.finish() else {
            panic!("no view");
        };
        let words = view.words.unwrap();
        assert_eq!(words.sentences[0].text, "Kenji first.");
        assert_eq!(words.stopped.as_deref(), Some("It isn’t in this set."));
    }

    #[test]
    fn a_lost_connection_leaves_what_was_there() {
        let mut stream = Stream::default();
        stream.push(view(true).as_bytes(), |_| {}).unwrap();
        let Ok(Answer::View(view, _)) = stream.broken("Offline.".into()) else {
            panic!("no view");
        };
        assert_eq!(view.words.unwrap().stopped.as_deref(), Some("Offline."));
        assert!(Stream::default().broken("Offline.".into()).is_err());
    }

    #[test]
    fn nobody_speaks_unless_words_were_coming() {
        let mut stream = Stream::default();
        stream.push(view(false).as_bytes(), |_| {}).unwrap();
        assert!(stream.push(format!("{SAID}\n").as_bytes(), |_| {}).is_err());
        let mut stopped = Stream::default();
        for line in [view(true), format!("{NOTICE}\n")] {
            stopped.push(line.as_bytes(), |_| {}).unwrap();
        }
        assert!(
            stopped
                .push(format!("{SAID}\n").as_bytes(), |_| {})
                .is_err()
        );
    }
}
