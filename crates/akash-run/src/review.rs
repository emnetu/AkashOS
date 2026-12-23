//! A result against the project as it is now: what the person reads before they decide, and
//! what applying then works from.

use std::collections::BTreeSet;

use akash_diff::diff_text;
use akash_kernel::Project;
use akash_proto::{
    BlockStanding, ReviewFile, RunBlock, RunFile, RunHandover, RunId, RunPath, RunReview, RunState,
    Version,
};

use crate::{
    Error, Result, Runs,
    blocks::{Compared, LINES},
    copy::now_in,
    handover::{Handed, Places},
    later::runs_later,
    may::allows,
    names::holds_a_key,
    store::{Record, Store, digest, digest_of, digest_of_text},
};

/// Marks in one file. The person hears how many there are, but nobody reads more of them.
const MARKS: usize = 100;

/// The contents of a file and whether it can be executed. `None` when it isn't there.
type Now = Option<(Vec<u8>, bool)>;

/// A result and everything it is compared with, all read at one time.
pub(crate) struct Looked {
    pub places: Places,
    /// Each changed file as the project has it now. The error is one sentence for the person.
    pub now: Vec<std::result::Result<Now, String>>,
    handed: Option<Handed>,
    outdated: Vec<String>,
    wanted: Vec<String>,
}

impl Looked {
    pub fn at(store: &Store, record: &Record, project: &dyn Project) -> Result<Self> {
        let mut places = Places::of(store, &record.run_id)?;
        let files = places.files.iter_mut();
        let now = files.map(|file| {
            let now = shown_now(project, &file.path)?;
            file.versions
                .end_like(now.as_ref().map(|(data, _)| &data[..]));
            Ok(now)
        });
        let now = now.collect();
        let files = places.files.iter();
        let changed: BTreeSet<&str> = files.map(|file| file.path.as_str()).collect();
        let marks = store.marks(&record.run_id)?.into_iter();
        let read = marks.filter_map(|(path, mark)| Some((path, mark.in_project?)));
        let others = read.filter(|(path, _)| !changed.contains(path.as_str()));
        let outdated = others.filter(|(path, read)| {
            let now = now_in(project, path).ok().flatten();
            now.is_none_or(|(data, _)| digest_of_text(&data) != *read)
        });
        Ok(Self {
            now,
            outdated: outdated.map(|(path, _)| path).collect(),
            wanted: {
                let wanted = record.wanted.iter();
                let still = wanted.filter(|path| !allows(&record.may_change, path));
                still.cloned().collect()
            },
            handed: record
                .handed
                .clone()
                .filter(|handed| handed.of == places.digest),
            places,
        })
    }

    /// Two parts: what the agent did and says about it, and everything else a review shows.
    pub fn revision(&self) -> String {
        let now = self.now.iter().map(|now| match now {
            Ok(now) => Ok(now.as_ref().map(|(data, _)| digest(data))),
            Err(why) => Err(why),
        });
        let now: Vec<_> = now.collect();
        let agent = digest_of(&(&self.places.digest, &self.handed));
        format!("{agent}.{}", digest_of(&(now, &self.outdated)))
    }

    /// Every changed file in its three versions.
    pub fn compared(&self) -> impl Iterator<Item = Compared<'_>> {
        self.places.files.iter().zip(&self.now).map(|(file, now)| {
            file.compared(match now {
                Ok(now) => now.as_ref().map(|(data, _)| &data[..]),
                // What the agent did is shown even when there is nothing to compare it with.
                Err(_) => file.versions.start.as_deref(),
            })
        })
    }

    fn review(self, run: &RunId, why_not: Option<String>) -> RunReview {
        let (mut blocks, mut files) = (Vec::new(), Vec::new());
        let mut room = LINES;
        let each = self.places.files.iter().zip(&self.now);
        for ((file, now), compared) in each.zip(self.compared()) {
            let (mut added, mut removed) = (0, 0);
            for shown in compared.shown(&mut room) {
                added += shown.added;
                removed += shown.removed;
                blocks.push(RunBlock {
                    path: file.path.clone(),
                    lines: shown.lines,
                    more: shown.more,
                    added: shown.added,
                    removed: shown.removed,
                    standing: match now {
                        Ok(_) => shown.standing,
                        Err(why) => BlockStanding::Blocked { why: why.clone() },
                    },
                });
            }
            let (start, agent) = (&file.versions.start, &file.versions.agent);
            let mut unseen = compared.unseen();
            let unseen_count = unseen.len() as u32;
            unseen.truncate(MARKS);
            files.push(ReviewFile {
                path: file.path.clone(),
                kind: file.versions.change.kind(),
                added,
                removed,
                changed_meanwhile: now.is_ok() && compared.others,
                runs_later: runs_later(&file.path, start.as_deref(), agent.as_deref()),
                unseen,
                unseen_count,
            });
        }
        RunReview {
            run_id: run.clone(),
            revision: self.revision(),
            why_not,
            handed: self.handed.map(|handed| RunHandover {
                unsaid: handed.unsaid(blocks.len()),
                sentences: handed.sentences,
                not_done: handed.not_done,
                found: handed.found,
            }),
            blocks,
            files,
            outdated: self.outdated,
            wanted: self.wanted,
        }
    }
}

/// As [`now_in`], for a file whose lines are shown.
fn shown_now(project: &dyn Project, path: &str) -> std::result::Result<Now, String> {
    let now = now_in(project, path)?;
    if now.as_ref().is_some_and(|(data, _)| has_key(data)) {
        return Err("It has a secret key in it now, so AkashOS leaves it alone.".into());
    }
    Ok(now)
}

fn has_key(data: &[u8]) -> bool {
    std::str::from_utf8(data).is_ok_and(holds_a_key)
}

/// Why the person can't decide about a result as the run stands.
pub(crate) fn not_now(record: &Record) -> Option<&'static str> {
    match record.state {
        RunState::Working => {
            Some("It is still at work. Stop it first, or wait until it is finished.")
        }
        RunState::NeedsYou => Some("It waits for an answer from you. Give it, or stop the agent."),
        _ if record.state == RunState::Applied || record.applied.is_some() => {
            Some("It is in your project already.")
        }
        _ => None,
    }
}

impl Runs {
    /// The whole result, also of an agent that is still at work and after it was applied.
    pub fn review(&self, run: &RunId) -> Result<RunReview> {
        let record = self.0.record(run)?;
        let project = &*self.place_of(&record)?.project;
        let looked = Looked::at(&self.0.store, &record, project)?;
        let why_not = self.why_not(&record, project, &looked);
        Ok(looked.review(run, why_not))
    }

    fn why_not(&self, record: &Record, project: &dyn Project, looked: &Looked) -> Option<String> {
        let nothing = (looked.places.count() == 0).then_some("It changed nothing.");
        if let Some(why) = not_now(record).or(nothing) {
            return Some(why.into());
        }
        // Only trying it shows whether something can be kept.
        match self.0.checkpoints.keep(project, &[], "Before a review") {
            Ok(kept) => {
                self.forget_checkpoint(&kept);
                None
            }
            Err(error) => Some(format!(
                "Nothing can be applied, because there would be no way back. {error}"
            )),
        }
    }

    /// One changed file in full.
    pub fn file(&self, asked: &RunPath) -> Result<RunFile> {
        let RunPath { run_id, path } = asked;
        let record = self.0.record(run_id)?;
        let project = &*self.place_of(&record)?.project;
        let versions = self.0.store.versions(run_id, path)?;
        let mut versions = versions.ok_or(Error::Missing("This run didn't change that file."))?;
        let now = now_in(project, path);
        if let Ok(Some((data, _))) = &now {
            versions.end_like(Some(data));
        }
        let (start, agent) = (versions.start.as_deref(), versions.agent.as_deref());
        let (now, meanwhile) = match now {
            Ok(now) => {
                let now = now.as_ref().map(|(data, _)| &data[..]);
                let can_show = !now.is_some_and(has_key);
                let meanwhile = can_show.then(|| compare(start, now)).flatten();
                (version(now, can_show), meanwhile)
            }
            Err(_) => (Version::Other { bytes: 0 }, None),
        };
        Ok(RunFile {
            path: path.clone(),
            by_agent: compare(start, agent),
            start: version(start, true),
            agent: version(agent, true),
            now,
            meanwhile,
        })
    }
}

fn version(data: Option<&[u8]>, can_show: bool) -> Version {
    let Some(data) = data else {
        return Version::Missing;
    };
    match std::str::from_utf8(data) {
        Ok(text) if can_show && !text.contains('\0') => Version::Text { text: text.into() },
        _ => Version::Other {
            bytes: data.len() as u64,
        },
    }
}

/// `None` when they can't be compared as text.
fn compare(from: Option<&[u8]>, to: Option<&[u8]>) -> Option<Vec<akash_proto::DiffHunk>> {
    let text = |data: Option<_>| std::str::from_utf8(data.unwrap_or_default());
    diff_text(text(from).ok()?, text(to).ok()?).ok()
}

#[cfg(test)]
mod tests;
