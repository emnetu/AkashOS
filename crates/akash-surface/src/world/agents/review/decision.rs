//! The sentences point into the review, not into a later copy of the project.

use std::collections::BTreeSet;

use akash_proto::{BlockStanding, RunApply, RunBlock, RunId, RunReview, RunSentence};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Take {
    Asked,
    All,
    Nothing,
}

pub(super) struct Part {
    pub sentence: Option<RunSentence>,
    pub blocks: Vec<u32>,
}

pub(super) struct Reading {
    pub review: RunReview,
    pub parts: Vec<Part>,
    pub unasked: BTreeSet<u32>,
    pub together: bool,
}

impl Reading {
    pub fn new(id: &RunId, mut review: RunReview) -> Result<Self, String> {
        if review.run_id != *id || review.revision.is_empty() {
            return Err("The service didn’t identify this result. Look again.".into());
        }
        let mut named = vec![false; review.blocks.len()];
        let mut parts = Vec::new();
        if let Some(handed) = review.handed.as_mut() {
            let count = handed.sentences.len();
            for mut sentence in std::mem::take(&mut handed.sentences) {
                if sentence.needs.iter().any(|&at| at as usize >= count) {
                    return Err(
                        "A sentence depends on another that’s missing from this result.".into(),
                    );
                }
                let blocks = std::mem::take(&mut sentence.blocks);
                for &at in &blocks {
                    let Some(here) = named.get_mut(at as usize) else {
                        return Err("A sentence names lines missing from this result.".into());
                    };
                    *here = true;
                }
                parts.push(Part {
                    sentence: Some(sentence),
                    blocks,
                });
            }
            if handed
                .unsaid
                .iter()
                .any(|&at| named.get(at as usize) != Some(&false))
            {
                return Err(
                    "The list of lines without a sentence doesn’t match the result.".into(),
                );
            }
        }
        // A stopped agent may never have handed anything over. Its lines still count.
        for (at, named) in named.into_iter().enumerate() {
            if !named {
                parts.push(Part {
                    sentence: None,
                    blocks: vec![at as u32],
                });
            }
        }
        let asked = |part: &Part| part.sentence.as_ref().is_some_and(|s| s.unasked.is_none());
        let unasked: BTreeSet<u32> = parts
            .iter()
            .filter(|part| !asked(part))
            .flat_map(|part| part.blocks.iter().copied())
            .collect();
        // Apply knows only block numbers. Never complete a requested sentence
        // by silently including an unrequested dependency or shared block.
        let together = parts.iter().filter(|part| asked(part)).any(|part| {
            part.blocks.iter().any(|at| unasked.contains(at))
                || part
                    .sentence
                    .as_ref()
                    .is_some_and(|s| s.needs.iter().any(|&at| !asked(&parts[at as usize])))
        });
        Ok(Self {
            review,
            parts,
            unasked,
            together,
        })
    }

    pub fn initial(&self) -> Take {
        if self.together || self.unasked.len() == self.review.blocks.len() {
            Take::Nothing
        } else if self.unasked.is_empty() {
            Take::All
        } else {
            Take::Asked
        }
    }

    fn selected(&self, take: Take) -> impl Iterator<Item = (u32, &RunBlock)> {
        (0..)
            .zip(&self.review.blocks)
            .filter(move |(at, _)| match take {
                Take::Asked => !self.unasked.contains(at),
                Take::All => true,
                Take::Nothing => false,
            })
    }

    pub fn blocked(&self, take: Take) -> Option<&str> {
        self.selected(take)
            .find_map(|(_, block)| match &block.standing {
                BlockStanding::Blocked { why } => Some(why.as_str()),
                _ => None,
            })
    }

    pub fn conflicts(&self, take: Take) -> Vec<u32> {
        self.selected(take)
            .filter_map(|(at, block)| {
                matches!(&block.standing, BlockStanding::ChangedMeanwhile { .. }).then_some(at)
            })
            .collect()
    }

    pub fn decision(&self, take: Take, replace: bool) -> Option<RunApply> {
        if take != Take::Nothing
            && (self.review.why_not.is_some()
                || self.blocked(take).is_some()
                || self.review.blocks.is_empty()
                || (take == Take::Asked && self.initial() != Take::Asked))
        {
            return None;
        }
        let conflicts = self.conflicts(take);
        if !conflicts.is_empty() && !replace {
            return None;
        }
        Some(RunApply {
            run_id: self.review.run_id.clone(),
            revision: self.review.revision.clone(),
            blocks: self.selected(take).map(|(at, _)| at).collect(),
            replace: conflicts,
            runs_later: vec![],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use akash_proto::{RunBlock, RunHandover, Said};

    fn result() -> RunReview {
        let block = RunBlock {
            path: "board.rs".into(),
            lines: vec![],
            more: 0,
            added: 1,
            removed: 0,
            standing: BlockStanding::Fits,
        };
        RunReview {
            run_id: RunId("practice".into()),
            revision: "shown".into(),
            why_not: None,
            handed: Some(RunHandover {
                sentences: vec![RunSentence {
                    says: Said("The ticket offers a refund.".into()),
                    was: None,
                    note: None,
                    unasked: None,
                    blocks: vec![2, 0],
                    needs: vec![],
                }],
                unsaid: vec![1],
                not_done: vec![],
                found: vec![],
            }),
            blocks: vec![block; 3],
            files: vec![],
            outdated: vec![],
            wanted: vec![],
        }
    }

    #[test]
    fn sentence_order_never_loses_an_unmentioned_change() {
        let mut review = result();
        let id = review.run_id.clone();
        let read = Reading::new(&id, review.clone()).unwrap();
        assert_eq!(read.parts[0].blocks, [2, 0]);
        assert!(read.parts[1].sentence.is_none());
        assert_eq!(read.parts[1].blocks, [1]);
        assert_eq!(read.initial(), Take::Asked);
        assert_eq!(read.decision(read.initial(), false).unwrap().blocks, [0, 2]);
        assert_eq!(read.decision(Take::All, false).unwrap().blocks, [0, 1, 2]);
        review.handed.as_mut().unwrap().sentences[0].blocks.push(9);
        assert!(Reading::new(&id, review.clone()).is_err());
        review.handed = None;
        let stopped = Reading::new(&id, review).unwrap();
        assert_eq!(stopped.parts.len(), 3);
        assert!(stopped.parts.iter().all(|part| part.sentence.is_none()));
        assert_eq!(stopped.initial(), Take::Nothing);
        assert!(stopped.decision(Take::Asked, false).is_none());
    }

    #[test]
    fn unasked_sentences_stay_out_even_when_they_need_an_asked_sentence() {
        let mut review = result();
        let id = review.run_id.clone();
        let handed = review.handed.as_mut().unwrap();
        let mut extra = handed.sentences[0].clone();
        extra.unasked = Some(Said("I changed this too.".into()));
        extra.blocks = handed.unsaid.split_off(0);
        extra.needs = vec![0];
        handed.sentences.push(extra);
        let read = Reading::new(&id, review.clone()).unwrap();
        assert_eq!(read.decision(read.initial(), false).unwrap().blocks, [0, 2]);

        review.handed.as_mut().unwrap().sentences[0].needs.push(1);
        let read = Reading::new(&id, review.clone()).unwrap();
        assert_eq!(read.initial(), Take::Nothing);
        assert!(read.decision(Take::Asked, true).is_none());
        assert_eq!(read.decision(Take::All, false).unwrap().blocks, [0, 1, 2]);

        let first = &mut review.handed.as_mut().unwrap().sentences[0];
        first.needs.clear();
        first.blocks.push(1);
        let read = Reading::new(&id, review).unwrap();
        assert_eq!(read.initial(), Take::Nothing);
        assert!(read.decision(Take::Asked, false).is_none());
    }

    #[test]
    fn no_checkpoint_allows_nothing_but_not_acceptance() {
        let mut review = result();
        review.why_not = Some("There is no checkpoint.".into());
        let read = Reading::new(&review.run_id.clone(), review).unwrap();
        assert!(read.decision(Take::Asked, true).is_none());
        assert!(read.decision(Take::All, true).is_none());
        let none = read.decision(Take::Nothing, true).unwrap();
        assert_eq!(none.revision, "shown");
        assert!(none.blocks.is_empty() && none.replace.is_empty());
    }

    #[test]
    fn reject_another_runs_review_or_contradictory_evidence() {
        let mut review = result();
        let id = review.run_id.clone();
        assert!(Reading::new(&RunId("another".into()), review.clone()).is_err());
        review.handed.as_mut().unwrap().unsaid.push(2);
        assert!(Reading::new(&id, review.clone()).is_err());
        review.handed = None;
        review.blocks.clear();
        let empty = Reading::new(&id, review.clone()).unwrap();
        assert!(empty.decision(Take::All, false).is_none());
        review.revision.clear();
        assert!(Reading::new(&id, review).is_err());
    }

    #[test]
    fn replacing_a_project_edit_requires_an_explicit_choice() {
        let mut review = result();
        review.blocks[1].standing = BlockStanding::ChangedMeanwhile {
            yours: vec![],
            more: 0,
        };
        let mut read = Reading::new(&review.run_id.clone(), review).unwrap();
        let asked = read.decision(Take::Asked, false).unwrap();
        assert_eq!(asked.blocks, [0, 2]);
        assert!(asked.replace.is_empty());
        assert!(read.decision(Take::All, false).is_none());
        let all = read.decision(Take::All, true).unwrap();
        assert_eq!(all.replace, [1]);
        assert_eq!(all.blocks, [0, 1, 2]);
        read.review.blocks[0].standing = BlockStanding::Blocked {
            why: "Not text.".into(),
        };
        assert!(read.decision(Take::All, true).is_none());
        assert!(read.decision(Take::Asked, true).is_none());
    }
}
