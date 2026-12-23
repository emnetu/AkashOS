//! What someone worked on last: first whatever they saved in the window, then commits.

use std::{sync::Arc, time::Duration};

use akash_answers::{Answer, Clock, Day, Looked, Project, Spot, Trace, What, pick, spot};
use akash_kernel::Project as Folder;
use akash_live::Error;
use akash_proto::{Checkpoint, Covers, Person, ProjectHistory};
use tokio::time::sleep;

use super::wait;
use crate::Services;

/// `akash_live` puts this above the version it keeps when somebody saves a file.
const SAVED: &str = "Before saving";
/// Of a file in which the line is looked for.
const LONGEST: usize = 2 << 20;
/// One repository is read at a time, and somebody else may be at it.
const TURNS: u32 = 40;
const TURN: Duration = Duration::from_millis(50);

/// The versions that were kept in a project, the newest first.
struct Kept {
    project: Project,
    all: Vec<Checkpoint>,
}

pub async fn stopped(services: &Arc<Services>, day: Day, clock: Clock) -> Option<Answer> {
    let projects = projects(services);
    let mut missed = Vec::new();
    let all = projects.clone();
    let listed = wait(services, move |services| {
        all.into_iter()
            .map(|project| kept(services, project))
            .collect::<Vec<_>>()
    });
    let mut known = Vec::new();
    for one in listed.await? {
        match one {
            Ok(kept) => known.push(kept),
            Err(project) => missed.push(project.name),
        }
    }
    let mut traces: Vec<Trace> = known.iter().flat_map(saves).collect();
    let is_enough = |traces: &[Trace]| pick(traces, day, clock).is_some_and(|(_, asked)| asked);
    if day == Day::Last || !is_enough(&traces) {
        for project in &projects {
            match commits(services, project).await {
                Ok(commits) => traces.extend(commits),
                Err(()) if missed.contains(&project.name) => {}
                Err(()) => missed.push(project.name.clone()),
            }
        }
    }
    let picked = pick(&traces, day, clock).map(|(trace, _)| trace.clone());
    let line = match picked {
        Some(trace) => {
            let found = wait(services, move |services| line(services, &known, &trace));
            found.await?
        }
        None => None,
    };
    let looked = Looked {
        projects: projects.len(),
        missed: &missed,
    };
    Some(akash_answers::stopped(day, &traces, line, looked, clock))
}

/// The projects whose folders are open. Two with the same name are told apart.
fn projects(services: &Services) -> Vec<Project> {
    let all = services.live.catalog().projects;
    let is_twice = |name: &str| all.iter().filter(|other| other.name == name).count() > 1;
    let named = all.iter().map(|project| {
        let inside = services.live.inside(&project.project_id);
        let name = match inside.filter(|_| is_twice(&project.name)) {
            Some(inside) => format!("{} in {inside}", project.name),
            None => project.name.clone(),
        };
        Project {
            id: project.project_id.clone(),
            place: project.place.clone(),
            name,
        }
    });
    named.collect()
}

fn folder<'a>(services: &'a Services, project: &Project) -> Option<&'a Arc<dyn Folder>> {
    let mut all = services.kernel.projects().iter();
    all.find(|folder| folder.identity() == project.place.0)
}

fn kept(services: &Services, project: Project) -> Result<Kept, Project> {
    let Some(folder) = folder(services, &project) else {
        return Err(project);
    };
    match services.live.checkpoints().list(&**folder) {
        Ok(all) => Ok(Kept { project, all }),
        Err(_) => {
            tracing::warn!("the kept versions of a project could not be read");
            Err(project)
        }
    }
}

fn covers(kept: &Checkpoint, path: &str) -> bool {
    match &kept.covers {
        Covers::Files { paths } => paths.iter().any(|kept| kept == path),
        Covers::Project { .. } => true,
    }
}

fn saves(kept: &Kept) -> Vec<Trace> {
    let saves = kept.all.iter().filter(|one| one.note == SAVED);
    let traces = saves.filter_map(|one| {
        let Covers::Files { paths } = &one.covers else {
            return None;
        };
        let path = paths.first()?.clone();
        Some(Trace {
            at_ms: one.at_ms,
            project: kept.project.clone(),
            what: What::Saved { path },
        })
    });
    traces.collect()
}

/// Where the save changed something last. A private file isn't read for this, so an answer
/// only names it.
fn line(services: &Services, known: &[Kept], save: &Trace) -> Option<Spot> {
    let What::Saved { path } = &save.what else {
        return None;
    };
    let kept = known.iter().find(|kept| kept.project == save.project)?;
    let folder = folder(services, &save.project)?;
    let now = String::from_utf8(folder.read(path, LONGEST).ok()?).ok()?;
    let is_it = |one: &Checkpoint| one.at_ms == save.at_ms && one.note == SAVED;
    let at = (kept.all.iter()).position(|one| is_it(one) && covers(one, path))?;
    let checkpoints = services.live.checkpoints();
    let version = |one: &Checkpoint| {
        let kept = checkpoints.version(&one.id, path).ok().flatten()?;
        String::from_utf8(kept.data).ok()
    };
    let before = version(&kept.all[at])?;
    // Whatever was kept next is how the file was after this save.
    let next = kept.all[..at].iter().rev().find(|one| covers(one, path));
    let after = match next {
        Some(next) => version(next)?,
        None => now.clone(),
    };
    spot(&before, &after, &now)
}

async fn commits(services: &Services, project: &Project) -> Result<Vec<Trace>, ()> {
    let mut turns = 0;
    let page = loop {
        let request = ProjectHistory {
            project_id: project.id.clone(),
            start: None,
            path: None,
            line: None,
            allow_private: false,
        };
        match services.live.history(request).await {
            Ok(page) => break page,
            // It isn't a repository, so there is nothing to miss.
            Err(Error::Missing) => return Ok(Vec::new()),
            Err(Error::Busy) if turns < TURNS => {
                turns += 1;
                sleep(TURN).await;
            }
            Err(_) => return Err(()),
        }
    };
    let commits = page.commits.into_iter().map(|commit| Trace {
        at_ms: commit.authored_ms,
        project: project.clone(),
        what: What::Committed {
            id: commit.id,
            message: commit.message,
            author: Person {
                name: commit.author,
                address: None,
                role: None,
            },
        },
    });
    Ok(commits.collect())
}
