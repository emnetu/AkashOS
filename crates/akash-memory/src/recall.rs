//! Nothing is indexed, logged or sent away to choose these.

use std::{cmp::Reverse, collections::BTreeSet};

use akash_fs::search_terms;
use akash_proto::{ItemId, Memory, MemoryQuery, MemoryScope, PlaceId};

use crate::{Memories, Result};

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
    ) -> Result<Vec<Memory>> {
        let mut book = self.lock()?;
        if !book.consent.enabled {
            return Ok(vec![]);
        }
        let asked = terms(question);
        if asked.is_empty() && connected.is_empty() {
            return Ok(vec![]);
        }
        let mut found = Vec::new();
        for memory in self.read(&mut book)? {
            let local = match &memory.fact.scope {
                MemoryScope::Project(id) if Some(id) != project => continue,
                MemoryScope::Project(_) => true,
                MemoryScope::Everywhere => false,
            };
            let linked = memory.fact.related.iter().any(|id| connected.contains(id));
            let common = asked.intersection(&terms(&memory.fact.sentence)).count();
            if linked || common > 0 {
                let rank = (
                    linked,
                    common,
                    local,
                    !memory.source.guessed(),
                    memory.at_ms,
                );
                found.push((Reverse(rank), memory));
            }
        }
        found.sort_by_key(|(rank, _)| *rank);
        let mut left = 560;
        let mut chosen = Vec::new();
        for (_, memory) in found {
            let size = memory.fact.sentence.chars().count();
            if size <= left {
                left -= size;
                chosen.push(memory);
                if chosen.len() == 3 {
                    break;
                }
            }
        }
        Ok(chosen)
    }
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
        let recall = |place| store.recall("Which bridge?", place, &link).unwrap();
        assert!(recall(Some(&elsewhere)).is_empty());
        assert!(recall(None).is_empty());
        assert!(recall(Some(&here)) == std::slice::from_ref(&saved.memory));
        let vague = "What about that one thing?";
        assert!(store.recall(vague, Some(&here), &[]).unwrap().is_empty());
        assert!(store.recall(vague, Some(&here), &link).unwrap() == [saved.memory.clone()]);
        let mut shared = saved.memory.fact;
        shared.scope = MemoryScope::Everywhere;
        let corrected = store.correct(saved.memory.id, shared).unwrap();
        assert!(recall(Some(&elsewhere)) == [corrected.memory]);
    }

    #[test]
    fn recall_is_short_relevant_and_off_means_none_without_deleting() {
        let (_, store) = on();
        for color in ["Blue", "Ochre", "Green", "White"] {
            store
                .remember(fact(&format!("{color} ink for labels.")))
                .unwrap();
        }
        store.remember(fact("Bicycles stay outside.")).unwrap();
        let query = || store.recall("Which label?", None, &[]).unwrap();
        let selected = query();
        assert_eq!(selected.len(), 3);
        assert!(selected.iter().all(|m| m.fact.sentence.contains("ink")));
        let find = MemoryQuery {
            words: "label ochre".into(),
            ..Default::default()
        };
        assert_eq!(store.search(&find).unwrap().len(), 1);
        store.set_consent(MemoryConsent { enabled: false }).unwrap();
        assert!(query().is_empty());
        assert_eq!(store.export().unwrap().len(), 5);
        store.set_consent(MemoryConsent { enabled: true }).unwrap();
        assert!(query() == selected);
    }

    #[test]
    fn whole_sentences_within_the_character_budget() {
        let (_, store) = on();
        for color in ["Blue", "Ochre", "Green"] {
            store
                .remember(fact(&format!("{color} labels: {}.", "x".repeat(220))))
                .unwrap();
        }
        let selected = store.recall("Labels", None, &[]).unwrap();
        assert_eq!(selected.len(), 2);
        assert!(selected.iter().all(|m| m.fact.sentence.ends_with('.')));
    }
}
