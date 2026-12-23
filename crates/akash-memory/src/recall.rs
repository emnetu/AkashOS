//! Nothing is indexed, logged or sent away to choose these.

use std::{cmp::Reverse, collections::BTreeSet};

use akash_fs::search_terms;
use akash_proto::{
    Confidence, ItemId, Memory, MemoryCue, MemoryQuery, MemoryScope, PlaceId, Recall,
};

use crate::{Error, Memories, Result, records::valid_context};

fn terms(text: &str) -> BTreeSet<String> {
    search_terms(text).into_iter().collect()
}

impl Memories {
    /// The person can inspect and manage their own list even with recall off.
    pub fn search(&self, query: &MemoryQuery) -> Result<Vec<Memory>> {
        let words = query.words.trim().to_lowercase();
        let asked = terms(&words);
        let mut found = self.export()?;
        found.retain(|memory| {
            query
                .scope
                .as_ref()
                .is_none_or(|scope| *scope == memory.fact.scope)
                && (words.is_empty()
                    || memory.fact.sentence.to_lowercase().contains(&words)
                    || !asked.is_empty() && asked.is_subset(&terms(&memory.fact.sentence)))
        });
        found.sort_by_key(|memory| Reverse(memory.at_ms));
        Ok(found)
    }

    /// Only the person's question and explicitly connected items are cues.
    /// Even a direct connection never crosses the boundary of a project.
    pub fn recall(
        &self,
        question: &str,
        project: Option<&PlaceId>,
        connected: &[ItemId],
    ) -> Result<Recall> {
        let mut book = self.lock()?;
        if !book.consent.enabled {
            return Ok(Recall::default());
        }
        if !akash_cards::typed_text(question, akash_cards::MAX_REQUEST)
            || !valid_context(project, connected)
        {
            return Err(Error::InvalidQuestion);
        }
        let mut asked = terms(question);
        // These say what kind of answer is wanted, not what it is about.
        asked.retain(|word| {
            !matches!(
                word.as_str(),
                "prefer"
                    | "decid"
                    | "decis"
                    | "choos"
                    | "chose"
                    | "agre"
                    | "remind"
                    | "memori"
                    | "discuss"
            )
        });
        let mut found = Vec::new();
        for memory in self.read(&mut book)? {
            let local = match &memory.fact.scope {
                MemoryScope::Project(id) if Some(id) != project => continue,
                MemoryScope::Project(_) => true,
                MemoryScope::Everywhere => false,
            };
            let linked = memory.fact.related.iter().any(|id| connected.contains(id));
            let cues = &asked & &terms(&memory.fact.sentence);
            if linked || !cues.is_empty() {
                found.push((Reverse((linked, cues.len(), local)), cues, memory));
            }
        }
        found.sort_by_key(|(rank, ..)| *rank);
        let Some((Reverse((linked, common, _)), _, best)) = found.first() else {
            return Ok(Recall {
                question: Some("Which person, project or detail should I look for?".into()),
                ..Recall::default()
            });
        };
        if let Some((Reverse((also_linked, next, _)), _, second)) = found.get(1)
            && linked == also_linked
            && next * 4 >= common * 3
        {
            return Ok(clarify(
                Confidence::Ambiguous,
                format!("Did you mean \"{}\" or \"{}\"?", hint(best), hint(second)),
            ));
        }
        if !linked && common * 2 < asked.len() {
            return Ok(clarify(
                Confidence::Possible,
                format!("Did you mean \"{}\"?", hint(best)),
            ));
        }
        let mut left = 560;
        let mut memories = Vec::new();
        let mut covered = BTreeSet::new();
        for (_, cues, memory) in found {
            if !memories.is_empty() && (cues.len() < 2 || cues.is_subset(&covered)) {
                continue;
            }
            let size = memory.fact.sentence.chars().count();
            if size <= left {
                left -= size;
                covered.extend(cues);
                memories.push(MemoryCue {
                    id: memory.id,
                    sentence: memory.fact.sentence,
                    guessed: memory.source.guessed(),
                });
                if memories.len() == 3 {
                    break;
                }
            }
        }
        Ok(Recall {
            confidence: Confidence::Clear,
            memories,
            question: None,
        })
    }
}

fn clarify(confidence: Confidence, question: String) -> Recall {
    Recall {
        confidence,
        question: Some(question),
        memories: vec![],
    }
}

fn hint(memory: &Memory) -> String {
    let mut line = memory
        .fact
        .sentence
        .trim_end_matches(['.', '?', '!'])
        .chars();
    let mut hint: String = line.by_ref().take(80).collect();
    if line.next().is_some() {
        hint.push_str("...");
    }
    hint
}

#[cfg(test)]
mod tests {
    use akash_proto::MemoryConsent;

    use super::*;
    use crate::tests::{fact, on};

    #[test]
    fn a_projects_memory_never_shows_up_in_another() {
        let (_, store) = on();
        let here = PlaceId("river".into());
        let elsewhere = PlaceId("lake".into());
        let link = [ItemId::from("shared-map")];
        let mut local = fact("Bring ink to the bridge.");
        local.scope = MemoryScope::Project(here.clone());
        local.related = link.to_vec();
        let saved = store.remember(local).unwrap();
        let recall = |place| {
            store
                .recall("Which bridge?", place, &link)
                .unwrap()
                .memories
        };
        assert!(recall(Some(&elsewhere)).is_empty());
        assert!(recall(None).is_empty());
        assert_eq!(recall(Some(&here))[0].id, saved.memory.id);
        let vague = "What about that one thing?";
        assert!(
            store
                .recall(vague, Some(&here), &[])
                .unwrap()
                .question
                .is_some()
        );
        assert_eq!(
            store.recall(vague, Some(&here), &link).unwrap().memories[0].id,
            saved.memory.id
        );
        let mut shared = saved.memory.fact;
        shared.scope = MemoryScope::Everywhere;
        let corrected = store.correct(saved.memory.id, shared).unwrap();
        assert_eq!(recall(Some(&elsewhere))[0].id, corrected.memory.id);
    }

    #[test]
    fn recall_is_short_relevant_and_off_means_none_without_deleting() {
        let (clock, store) = on();
        for color in ["Blue", "Ochre", "Green", "White"] {
            store
                .remember(fact(&format!("{color} ink for labels.")))
                .unwrap();
        }
        store.remember(fact("Bicycles stay outside.")).unwrap();
        clock.set_now_ms(21 * 86_400_000);
        let query = || store.recall("Which label?", None, &[]).unwrap();
        let selected = query();
        assert_eq!(selected.confidence, Confidence::Ambiguous);
        assert!(selected.memories.is_empty());
        assert!(selected.question.as_ref().unwrap().contains(" or "));
        let specific = store
            .recall("What about that thing with the ochre label?", None, &[])
            .unwrap();
        assert_eq!(specific.confidence, Confidence::Clear);
        assert_eq!(specific.memories.len(), 1);
        assert_eq!(specific.memories[0].sentence, "Ochre ink for labels.");
        let find = MemoryQuery {
            words: "label ochre".into(),
            ..Default::default()
        };
        assert_eq!(store.search(&find).unwrap().len(), 1);
        store.set_consent(MemoryConsent::default()).unwrap();
        assert!(query() == Recall::default());
        assert_eq!(store.export().unwrap().len(), 5);
        store
            .set_consent(MemoryConsent {
                enabled: true,
                automatic: false,
            })
            .unwrap();
        assert!(query() == selected);
    }

    #[test]
    fn whole_sentences_within_the_character_budget() {
        let (_, store) = on();
        for subject in ["Blue labels and paper", "Blue pens", "Green paper"] {
            store
                .remember(fact(&format!("{subject}: {}.", "x".repeat(220))))
                .unwrap();
        }
        let selected = store
            .recall("Blue labels, green paper and pens", None, &[])
            .unwrap()
            .memories;
        assert_eq!(selected.len(), 2);
        assert!(selected.iter().all(|m| m.sentence.ends_with('.')));
        assert!(
            selected
                .iter()
                .map(|m| m.sentence.chars().count())
                .sum::<usize>()
                <= 560
        );
    }
}
