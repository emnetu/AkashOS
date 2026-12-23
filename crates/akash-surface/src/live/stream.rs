use akash_proto::{AgentEvent, MemoryAnswer, Notice, Stage, ViewSpec};

const BROKEN: &str = "The answer was interrupted. Please ask again.";
const INVALID: &str = "The service sent an answer this surface could not read.";

/// What came of a question.
pub enum Answer {
    View(ViewSpec, Option<MemoryAnswer>),
    Notice(Notice, Option<MemoryAnswer>),
}

#[derive(Default)]
pub(super) struct Stream {
    partial: Vec<u8>,
    answer: Option<Answer>,
    done: bool,
}

impl Stream {
    // A fetch chunk can end inside a UTF-8 character, or contain several events.
    pub fn push(&mut self, bytes: &[u8], mut stage: impl FnMut(Stage)) -> Result<(), String> {
        for part in bytes.split_inclusive(|&b| b == b'\n') {
            if self.partial.len() + part.len() > 8 * 1024 * 1024 {
                return Err("This answer is too large to draw.".into());
            }
            self.partial.extend_from_slice(part);
            if part.last() == Some(&b'\n') {
                if !self.partial.iter().all(u8::is_ascii_whitespace) {
                    let event = serde_json::from_slice(&self.partial).map_err(|_| INVALID)?;
                    self.event(event, &mut stage)?;
                }
                self.partial.clear();
            }
        }
        Ok(())
    }

    pub fn event(&mut self, event: AgentEvent, mut stage: impl FnMut(Stage)) -> Result<(), String> {
        if self.done {
            return Err(INVALID.into());
        }
        match event {
            AgentEvent::Thinking { stage: next } if self.answer.is_none() => stage(next),
            AgentEvent::View { view } if self.answer.is_none() => {
                self.answer = Some(Answer::View(view, None))
            }
            AgentEvent::Notice { notice } if self.answer.is_none() => {
                self.answer = Some(Answer::Notice(notice, None))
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
            .push(&data.as_bytes()[..split], |s| stages.push(s))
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
}
