use akash_proto::{Actor, AskRequest, MemorySource, Remember, Remembered, UndoOutcome};
use sha2::{Digest, Sha256};

use crate::{Candidate, Error, Memories, Result, candidate::normalized};

fn fingerprint(fact: &Remember) -> Result<String> {
    let bytes = serde_json::to_vec(&(&fact.scope, normalized(&fact.sentence)))
        .map_err(|_| Error::Invalid)?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

impl Candidate {
    pub fn superseded_by(&self, saved: &Remember) -> bool {
        if self.scope() != &saved.scope {
            return false;
        }
        let line = normalized(self.words());
        let newer = normalized(&saved.sentence);
        line == newer || topic(&line).is_some_and(|subject| topic(&newer) == Some(subject))
    }
}

impl Memories {
    pub fn candidate(&self, request: &AskRequest) -> Result<Option<Candidate>> {
        let Some(context) = &request.memory else {
            return Ok(None);
        };
        let book = self.lock()?;
        if book.consent.notices()
            && let Some(line) = Candidate::submitted(&request.ask, context)
            && !book.declined.contains_key(&fingerprint(&line.fact)?)
        {
            return Ok(Some(line));
        }
        Ok(None)
    }

    /// Persist the veto before the undo. If interrupted, replaying the undo
    /// is safe and cannot leave a removed sentence eligible for noticing.
    pub fn undo(&self, seq: u64) -> Result<Option<UndoOutcome>> {
        let person = self.fs.by(Actor::Person);
        let Some((id, sealed)) = self.fs.current_memory(seq)? else {
            return Ok(person.undo(seq)?);
        };
        let mut book = self.lock()?;
        let memory = book.decode(&id, &sealed)?;
        book.declined.insert(fingerprint(&memory.fact)?, id);
        self.save(&mut book)?;
        Ok(person.undo(seq)?)
    }

    /// Only the original candidate can cross this boundary, not model prose.
    /// Check again under the same lock as a correction or a change of consent.
    pub fn notice(&self, candidate: Candidate) -> Result<Option<Remembered>> {
        let mut book = self.enabled()?;
        if !book.consent.automatic {
            return Ok(None);
        }
        let fact = candidate.fact;
        if book.declined.contains_key(&fingerprint(&fact)?) {
            return Ok(None);
        }
        let line = normalized(&fact.sentence);
        let subject = topic(&line);
        let mut previous = None;
        for memory in self.read(&mut book)? {
            if memory.fact.scope != fact.scope {
                continue;
            }
            let old = normalized(&memory.fact.sentence);
            if old == line {
                return Ok(None);
            }
            if subject.is_some() && topic(&old) == subject {
                if previous.is_some() {
                    // Not clear which one would be overwritten.
                    return Ok(None);
                }
                previous = Some(memory);
            }
        }
        let source = MemorySource::Noticed {
            words: fact.sentence.clone(),
        };
        if let Some(mut memory) = previous {
            memory.source = source;
            memory.fact.sentence = fact.sentence;
            if !fact.related.is_empty() {
                memory.fact.related = fact.related;
            }
            self.replace(&mut book, memory).map(Some)
        } else {
            self.create(&mut book, fact, source).map(Some)
        }
    }
}

// Match a named subject, not just a word the two sentences share. A reason
// can change without changing the subject of a decision.
pub(super) fn topic(line: &str) -> Option<(&str, &str)> {
    let line = line.split_once(" because ").map_or(line, |(main, _)| main);
    if let Some((_, role)) = line.split_once(" is my ") {
        return Some(("role", role));
    }
    if (line.starts_with("my ") || line.starts_with("our "))
        && let Some((subject, _)) = line.split_once(" is ")
    {
        return Some(("named", subject));
    }
    let line = line
        .strip_prefix("from now on, ")
        .or_else(|| line.strip_prefix("from now on "))
        .unwrap_or(line);
    let (kind, rest) = [
        ("i prefer ", "preference"),
        ("i like my ", "preference"),
        ("i always ", "routine"),
        ("we decided ", "decision"),
        ("we chose ", "decision"),
        ("we use ", "choice"),
        ("use ", "choice"),
    ]
    .into_iter()
    .find_map(|(prefix, kind)| line.strip_prefix(prefix).map(|rest| (kind, rest)))?;
    if let Some((action, _)) = rest.rsplit_once(" in ") {
        return Some((kind, action));
    }
    let object = rest
        .strip_prefix("to use ")
        .or_else(|| rest.strip_prefix("use "))
        .unwrap_or(rest);
    let (first, second) = object.split_once(' ')?;
    if kind == "routine" && object == rest {
        return None;
    }
    if second.contains(' ') && !second.starts_with("for ") && !second.contains(" for ") {
        return None;
    }
    Some((
        kind,
        if line.starts_with("i like my ") {
            first
        } else {
            second
        },
    ))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use akash_fs::AkashFs;
    use akash_kernel::Kernel;
    use akash_proto::{Ask, AskMemory, Deed, Forget, MemoryInput, MemoryScope, PlaceId};

    use super::*;
    use crate::tests::{fact, on};

    pub(super) fn typed(line: &str, project: &str) -> Candidate {
        let ask = Ask::Request {
            request: line.into(),
        };
        let context = AskMemory {
            input: MemoryInput::Typed,
            scope: MemoryScope::Project(PlaceId(project.into())),
            related: vec![],
        };
        Candidate::submitted(&ask, &context).unwrap()
    }

    #[test]
    fn a_changed_fact_replaces_just_that_projects_guess_and_keeps_undo() {
        let (_, store) = on();
        let old = "I prefer  blue labels.";
        let new = "I prefer green labels.";
        let first = store.notice(typed(old, "lake")).unwrap().unwrap();
        assert_eq!(first.message, format!("Remembered: {old}"));
        assert!(matches!(&first.memory.source, MemorySource::Noticed { words } if words == old));
        assert!(
            store
                .notice(typed("I prefer blue labels", "lake"))
                .unwrap()
                .is_none()
        );
        let other = store.notice(typed(new, "river")).unwrap().unwrap();
        let change = store.notice(typed(new, "lake")).unwrap().unwrap();
        assert!(store.current_receipt(first.undo).unwrap().is_none());
        assert_eq!(
            store.current_receipt(change.undo).unwrap().unwrap().message,
            change.message
        );
        assert!(first.memory.id == change.memory.id && other.memory.id != change.memory.id);
        let all = store.export().unwrap();
        assert_eq!(all.len(), 2);
        assert!(
            all.iter()
                .all(|m| m.fact.sentence == new && m.source.guessed())
        );
        store.undo(change.undo).unwrap().unwrap();
        assert!(store.current_receipt(change.undo).unwrap().is_none());
        assert!(store.export().unwrap().contains(&first.memory));
        assert!(store.notice(typed(new, "lake")).unwrap().is_none());
    }

    #[test]
    fn undo_prevents_noticing_again_after_restart_until_forgotten() {
        let (kernel, store) = on();
        let line = "I prefer green labels.";
        let first = store.notice(typed(line, "lake")).unwrap().unwrap();
        store.undo(first.undo).unwrap().unwrap();
        kernel.set_now_ms(kernel.now_ms() + akash_proto::HISTORY_DAYS * 86_400_000);
        let disk = Arc::new(kernel.after_power_cut(1));
        let fs = Arc::new(AkashFs::open(disk.clone()).unwrap());
        let store = Memories::open(fs, disk).unwrap();
        assert!(
            store
                .notice(typed("I prefer  green labels", "lake"))
                .unwrap()
                .is_none()
        );
        assert!(store.notice(typed(line, "river")).unwrap().is_some());
        let target = Forget::One(first.memory.id);
        let offer = store.preview_forget(target.clone()).unwrap();
        let Deed::ForgetMemories { seen, .. } = offer.deed else {
            panic!()
        };
        store.forget(&target, &seen).unwrap();
        assert!(store.notice(typed(line, "lake")).unwrap().is_some());
    }

    #[test]
    fn a_new_reason_preserves_the_scope_connections_and_expiry() {
        let (_, store) = on();
        let mut original = fact("We decided to use ink for labels because it lasts.");
        original.scope = MemoryScope::Project(PlaceId("lake".into()));
        original.related = vec!["map".into()];
        original.expires_ms = Some(8_000);
        let old = store.remember(original.clone()).unwrap();
        let new = "We decided to use chalk for labels because it washes off.";
        let saved = store.notice(typed(new, "lake")).unwrap().unwrap();
        assert!(old.memory.id == saved.memory.id);
        original.sentence = new.into();
        assert!(saved.memory.fact == original);
    }
}
