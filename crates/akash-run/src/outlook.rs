//! What a run would begin with, known before one starts.

use std::{
    collections::HashMap,
    io::ErrorKind,
    ops::ControlFlow,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use akash_kernel::Project;
use akash_proto::{LeftOut, LeftOutWhy, RunGap, RunHurdle, RunId, RunPlan, RunPreview, RunWith};
use tokio::time::Instant;

use crate::{
    Error, Place, Result,
    copy::{Copy, FILE_BYTES},
    given,
    ignored::{given_anyway, persons_list},
    may,
    names::holds_a_key,
    runs::Runs,
    walk::{Seen, walk},
};

const LISTED: usize = 500;
/// How long one look reads files. After that it only goes by their names.
const READING: Duration = Duration::from_secs(3);
/// A window asks again while someone types, and several agents can start at once.
const FRESH: Duration = Duration::from_secs(10);

/// What an agent doesn't get from a project. Only for showing it: whoever asks for a file is
/// checked again.
pub(crate) struct KeptOut {
    at: Instant,
    /// Not in the list although Git ignores it, because the person named it.
    given_anyway: Vec<String>,
    pub listed: Vec<LeftOut>,
    pub count: u32,
    pub whole: bool,
}

/// The last look at each project, by its identity. Whoever comes during a look waits for it.
pub(crate) struct Looks(HashMap<String, Mutex<Option<Arc<KeptOut>>>>);

impl Looks {
    pub fn new(places: &[Place]) -> Self {
        let identities = places.iter().map(|place| place.project.identity());
        Self(identities.map(|id| (id.into(), Mutex::default())).collect())
    }

    pub fn at(&self, project: &dyn Project, named: &[String], stop: &AtomicBool) -> Arc<KeptOut> {
        let given_anyway = given_anyway(project, named);
        let last = self.0.get(project.identity());
        let mut last = last.map(|last| last.lock().unwrap_or_else(PoisonError::into_inner));
        if let Some(Some(kept)) = last.as_deref()
            && kept.at.elapsed() < FRESH
            && kept.given_anyway == given_anyway
        {
            return kept.clone();
        }
        let kept = Arc::new(look(project, given_anyway, stop));
        if let Some(last) = last.as_deref_mut()
            && !stop.load(Ordering::Relaxed)
        {
            *last = Some(kept.clone());
        }
        kept
    }
}

fn look(project: &dyn Project, given_anyway: Vec<String>, stop: &AtomicBool) -> KeptOut {
    let began = Instant::now();
    let mut reader = project.reader();
    let (mut listed, mut ignored) = (Vec::new(), Vec::new());
    let (mut count, mut all_read) = (0, true);
    let to_the_end = walk(project, &given_anyway, "", stop, &mut |seen| {
        let (path, why) = match seen {
            Seen::LeftOut(path, why) => (path, why),
            Seen::File(_) if began.elapsed() > READING => {
                all_read = false;
                return ControlFlow::Continue(());
            }
            Seen::File(path) => match reader.read_tracked(path, FILE_BYTES) {
                Ok((data, _)) if std::str::from_utf8(&data).is_ok_and(holds_a_key) => {
                    (path, LeftOutWhy::HoldsKey)
                }
                Err(e) if e.kind() == ErrorKind::PermissionDenied => (path, LeftOutWhy::Unsafe),
                // Too large or not text isn't worth a word before an agent asks for it.
                _ => return ControlFlow::Continue(()),
            },
        };
        count += 1;
        let listed = match why {
            LeftOutWhy::Ignored => &mut ignored,
            _ => &mut listed,
        };
        if listed.len() < LISTED {
            let path = path.to_owned();
            listed.push(LeftOut { path, why });
        }
        ControlFlow::Continue(())
    });
    // Last, so that a project full of them hides no private file.
    listed.append(&mut ignored);
    listed.truncate(LISTED);
    KeptOut {
        at: Instant::now(),
        given_anyway,
        listed,
        count,
        whole: to_the_end.unwrap_or(false) && all_read,
    }
}

impl Runs {
    /// What a run with this plan would begin with. Starts nothing.
    pub fn preview(&self, plan: RunPlan) -> Result<RunPreview> {
        let office = &self.0;
        let place = office.asked_for(&plan.project_id)?;
        // No run has this id, so this is the project as it is.
        let run = RunId("preview".into());
        let (may, about) = (&plan.may_change, plan.about.as_ref());
        let copy = Copy::open(&*place.project, &office.store, &run, may, about)?;
        let mut hurdles = Vec::new();
        let mut unsaved = false;
        if let Some(about) = plan.about {
            let path = about.path.clone();
            match given::about(&copy, about) {
                Ok((_, saved)) => unsaved = !saved,
                Err(error) => hurdles.push(hurdle(RunGap::About, Some(path), error)?),
            }
        }
        for (path, error) in may::wrong(&copy, &plan.may_change) {
            hurdles.push(hurdle(RunGap::MayChange, path, error)?);
        }
        let practice = matches!(plan.with, Some(RunWith::Practice { .. }));
        let rules = match practice {
            true => Vec::new(),
            false => office.store.rules(place.project.identity())?,
        };
        if let Some(Err(error)) = plan.with.map(|with| office.agent(with)) {
            hurdles.push(hurdle(RunGap::With, None, error)?);
        }
        if let Err(error) = office.room().and_then(|()| self.dispensable()) {
            hurdles.push(hurdle(RunGap::Room, None, error)?);
        }
        let stop = AtomicBool::new(false);
        let kept = office.looks.at(&*place.project, &copy.named, &stop);
        Ok(RunPreview {
            hurdles,
            unsaved,
            rules,
            left_out: kept.listed.clone(),
            left_out_count: kept.count,
            given_anyway: kept.given_anyway.clone(),
            whole: kept.whole,
            blind_spot: match persons_list(&*place.project) {
                Some(_) => None,
                None => Some("AkashOS can't see your computer's own Git ignore list.".into()),
            },
            crowd: None,
        })
    }
}

fn hurdle(at: RunGap, path: Option<String>, error: Error) -> Result<RunHurdle> {
    let says = match error {
        Error::Conflict(why) => why,
        Error::Invalid(why) | Error::Full(why) => why.into(),
        Error::Missing(_) | Error::Store(_) => return Err(error),
    };
    Ok(RunHurdle { at, path, says })
}

#[cfg(test)]
mod tests;
