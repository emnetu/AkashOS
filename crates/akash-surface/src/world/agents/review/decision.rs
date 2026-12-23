//! The sentences point into the review, not into a later copy of the project.

use akash_proto::{BlockStanding, RunApply, RunId, RunReview, RunSentence};

pub(super) struct Part {
    pub sentence: Option<RunSentence>,
    pub blocks: Vec<u32>,
}

pub(super) struct Reading {
    pub review: RunReview,
    pub parts: Vec<Part>,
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
        Ok(Self { review, parts })
    }

    pub fn why_not(&self) -> Option<&str> {
        let review = &self.review;
        review.why_not.as_deref().or_else(|| {
            review
                .blocks
                .iter()
                .find_map(|block| match &block.standing {
                    BlockStanding::Blocked { why } => Some(why.as_str()),
                    _ => None,
                })
        })
    }

    pub fn conflicts(&self) -> Vec<u32> {
        self.review
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(at, block)| {
                matches!(&block.standing, BlockStanding::ChangedMeanwhile { .. })
                    .then_some(at as u32)
            })
            .collect()
    }

    pub fn decision(&self, all: bool, replace: bool) -> Option<RunApply> {
        let review = &self.review;
        let mut request = RunApply {
            run_id: review.run_id.clone(),
            revision: review.revision.clone(),
            blocks: vec![],
            replace: vec![],
        };
        if all {
            if self.why_not().is_some() || review.blocks.is_empty() {
                return None;
            }
            request.replace = self.conflicts();
            if !request.replace.is_empty() && !replace {
                return None;
            }
            request.blocks = (0..review.blocks.len() as u32).collect();
        }
        Some(request)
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
        assert_eq!(read.decision(true, false).unwrap().blocks, [0, 1, 2]);
        review.handed.as_mut().unwrap().sentences[0].blocks.push(9);
        assert!(Reading::new(&id, review.clone()).is_err());
        review.handed = None;
        let stopped = Reading::new(&id, review).unwrap();
        assert_eq!(stopped.parts.len(), 3);
        assert!(stopped.parts.iter().all(|part| part.sentence.is_none()));
    }

    #[test]
    fn no_checkpoint_allows_nothing_but_not_acceptance() {
        let mut review = result();
        review.why_not = Some("There is no checkpoint.".into());
        let read = Reading::new(&review.run_id.clone(), review).unwrap();
        assert!(read.decision(true, true).is_none());
        let none = read.decision(false, true).unwrap();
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
        assert!(empty.decision(true, false).is_none());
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
        assert!(read.decision(true, false).is_none());
        let all = read.decision(true, true).unwrap();
        assert_eq!(all.replace, [1]);
        assert_eq!(all.blocks, [0, 1, 2]);
        read.review.blocks[0].standing = BlockStanding::Blocked {
            why: "Not text.".into(),
        };
        assert!(read.decision(true, true).is_none());
    }
}
