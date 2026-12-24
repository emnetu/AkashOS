//! The way of a result into the project, and out of it again.
//!
//! What goes in is exactly what the person read and chose, completely or not at all. Before
//! the first file changes, the versions from before are kept and the run knows what is about
//! to be written, so the next start can tell from the files how far AkashOS came.

use std::{
    collections::BTreeSet,
    io::{self, ErrorKind},
};

use akash_kernel::Project;
use akash_proto::{
    FileOutcome, FileResult, Run, RunApply, RunId, RunResult, RunState, RunStepKind,
};

use crate::{
    Error, Result,
    blocks::{Compared, Data, Edits, Stands, ended_like},
    copy::{FILE_BYTES, Found, look, now_in_applied},
    handover::Places,
    office::Draft,
    review::{Looked, not_now},
    runs::Runs,
    standing::named,
    store::{Applied, AppliedFile, Record, Side},
    tools::clean,
};

/// How much of a task the name of a checkpoint shows.
const NOTE: usize = 80;

const STALE: &str = "The result or your project has changed since you looked at it. Nothing was \
                     applied. Look at it again.";

/// What an agent has, or is about to have, in one file of the project.
struct Part {
    file: AppliedFile,
    /// The version before, and whether it can be executed. The error says why it is lost.
    before: std::result::Result<Option<(Vec<u8>, bool)>, String>,
    /// The version with the agent's part in it, if that can still be worked out.
    after: Option<Option<Vec<u8>>>,
}

/// How the agent's part gets out of a file.
enum Out {
    /// It isn't in there.
    Already,
    Put {
        now: Option<Vec<u8>>,
        then: Option<Vec<u8>>,
    },
    /// The same lines have changed since, so they aren't the agent's any more.
    Theirs,
    Blocked(String),
}

impl Part {
    fn before(&self) -> std::result::Result<Data<'_>, &str> {
        let before = self.before.as_ref().map_err(String::as_str)?;
        Ok(before.as_ref().map(|(data, _)| &data[..]))
    }

    fn put_in(&self, project: &dyn Project) -> io::Result<()> {
        let before = self.before().unwrap_or_default();
        let after = self.after.as_ref().and_then(Option::as_deref);
        put(project, &self.file.path, before, after, false)
    }

    /// Every other change in the file stays, also one that another agent made.
    fn out(&self, project: &dyn Project) -> Out {
        let now = match now_in_applied(project, &self.file.path) {
            Ok(now) => now.map(|(data, _)| data),
            Err(why) => return Out::Blocked(why),
        };
        let is = side(now.as_deref());
        if is.same(&self.file.before) {
            return Out::Already;
        }
        let before = match self.before() {
            Ok(before) => before,
            Err(why) => return Out::Blocked(why.into()),
        };
        let then = before.map(<[u8]>::to_vec);
        if is.same(&self.file.after) {
            return Out::Put { now, then };
        }
        let Some(after) = self.after.as_ref().map(Option::as_deref) else {
            return Out::Theirs;
        };
        // The beginning of a file that was being created when AkashOS ended. Nothing in it
        // is the person's own.
        if let (None, Some(whole)) | (Some(whole), None) = (before, after)
            && now.as_ref().is_some_and(|now| whole.starts_with(now))
        {
            return Out::Put { now, then };
        }
        let other = [after, before].map(|version| ended_like(version, now.as_deref()));
        let after = other[0].as_deref().or(after);
        let before = other[1].as_deref().or(before);
        let back = Edits::between(after, before);
        let compared = Compared::new(after, before, now.as_deref(), back);
        // With only half of it taken out, the file might not work.
        if compared.stands.contains(&Stands::ChangedMeanwhile) {
            return Out::Theirs;
        }
        let all: Vec<usize> = (0..compared.stands.len()).collect();
        match compared.with(&all) {
            Some(then) => Out::Put { now, then },
            None => Out::Already,
        }
    }

    fn take(&self, out: Out, project: &dyn Project) -> FileOutcome {
        let (now, then) = match out {
            Out::Already => return FileOutcome::AlreadyThere,
            Out::Theirs => return FileOutcome::KeptYours,
            Out::Blocked(why) => return FileOutcome::Blocked { why },
            Out::Put { now, then } => (now, then),
        };
        let executable = matches!(self.before, Ok(Some((_, true))));
        let (now, then) = (now.as_deref(), then.as_deref());
        match put(project, &self.file.path, now, then, executable) {
            Ok(()) => FileOutcome::Restored,
            Err(error) => FileOutcome::Blocked {
                why: why(&error).into(),
            },
        }
    }
}

/// Puts one version in the place of another, only if that one is still there.
fn put(
    project: &dyn Project,
    path: &str,
    now: Data,
    then: Data,
    executable: bool,
) -> io::Result<()> {
    match (now, then) {
        (None, Some(then)) => project.create(path, then, executable),
        (Some(now), Some(then)) => project.replace(path, now, then),
        (Some(now), None) => project.remove(path, now),
        (None, None) => Ok(()),
    }
}

fn side(data: Data) -> Side {
    data.map_or(Side::Missing, |data| Side::of(data, false))
}

/// Somebody else was faster, so nothing was written.
fn just_changed(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::AlreadyExists | ErrorKind::NotFound)
}

fn why(error: &io::Error) -> &'static str {
    match error.kind() {
        _ if just_changed(error) => "It changed at that very moment. Look at it again.",
        ErrorKind::PermissionDenied => "It is read-only, or can't be changed safely.",
        ErrorKind::StorageFull => "There is no room left on the disk.",
        _ => "It could not be written.",
    }
}

fn refused(path: &str, why: &str) -> Error {
    Error::Conflict(format!("Nothing was applied, because of {path}. {why}"))
}

fn files_of(count: usize) -> String {
    match count {
        1 => "1 file".into(),
        n => format!("{n} files"),
    }
}

/// What the person chose of a result.
struct Chosen {
    /// Only files that have to be written.
    parts: Vec<Part>,
    files: Vec<FileResult>,
    /// Afterwards the project has everything the agent did.
    all: bool,
}

impl Chosen {
    fn of(looked: &Looked, asked: &RunApply) -> Result<Self> {
        let places = |places: &[u32]| places.iter().map(|place| *place as usize).collect();
        let (wanted, replace): (BTreeSet<_>, BTreeSet<_>) =
            (places(&asked.blocks), places(&asked.replace));
        let count = looked.places.count();
        if wanted.last().is_some_and(|last| *last >= count) || !replace.is_subset(&wanted) {
            return Err(Error::Invalid("This result has no such place."));
        }
        let mut agreed: BTreeSet<&str> = asked.runs_later.iter().map(String::as_str).collect();
        let mut chosen = Self {
            parts: Vec::new(),
            files: Vec::new(),
            all: true,
        };
        let files = looked.places.files.iter().zip(&looked.now);
        for ((file, now), compared) in files.zip(looked.compared()) {
            let first = file.places.start;
            let blocks = wanted.range(file.places.clone());
            let blocks: Vec<usize> = blocks.map(|place| place - first).collect();
            let mut others = (0..compared.stands.len()).filter(|block| !blocks.contains(block));
            chosen.all &= others.all(|block| compared.stands[block] == Stands::AlreadyThere);
            let unclear = |block: &usize| {
                compared.stands[*block] == Stands::ChangedMeanwhile
                    && !replace.contains(&(first + block))
            };
            let result = if blocks.is_empty() {
                FileOutcome::LeftOut
            } else {
                if file.runs_later().is_some() && !agreed.remove(&*file.path) {
                    let why = "It does something without being opened, so it needs a yes of its \
                               own.";
                    return Err(refused(&file.path, why));
                }
                let before = now.clone().map_err(|why| refused(&file.path, &why))?;
                if blocks.iter().any(unclear) {
                    let why = "Your project has something else in the same place now. Decide \
                               which of the two stays.";
                    return Err(refused(&file.path, why));
                }
                let is = before.as_ref().map(|(data, _)| &data[..]);
                let after = compared.with(&blocks);
                match after.filter(|after| after.as_deref() != is) {
                    None => FileOutcome::AlreadyThere,
                    // Undo has to read it again, and larger files are never read.
                    Some(Some(after)) if after.len() > FILE_BYTES => {
                        let why = "Together with what you changed it would be too large to undo.";
                        return Err(refused(&file.path, why));
                    }
                    Some(after) => {
                        let file = AppliedFile {
                            path: file.path.clone(),
                            before: side(is),
                            after: side(after.as_deref()),
                            blocks,
                        };
                        chosen.parts.push(Part {
                            file,
                            before: Ok(before),
                            after: Some(after),
                        });
                        FileOutcome::Applied
                    }
                }
            };
            chosen.files.push(FileResult {
                path: file.path.clone(),
                result,
            });
        }
        if !agreed.is_empty() {
            return Err(Error::Invalid(
                "A yes of its own is only for a chosen file that does something without being \
                 opened.",
            ));
        }
        Ok(chosen)
    }
}

impl Runs {
    /// Puts what the person chose into the project: all of it, or nothing. Choosing nothing
    /// closes the result, and the copy stays.
    pub fn apply(&self, asked: &RunApply) -> Result<RunResult> {
        let office = &self.0;
        let run = &asked.run_id;
        let _applying = self.applying();
        let record = office.record(run)?;
        let project = &*self.place_of(&record)?.project;
        if let Some(why) = not_now(&record) {
            return Err(Error::Conflict(why.into()));
        }
        let looked = Looked::at(&office.store, &record, project)?;
        let (read, is) = (&*asked.revision, &*looked.revision());
        let same = match asked.blocks.is_empty() {
            // Nothing goes in, so it doesn't matter what changed in the project.
            true => read.split('.').next() == is.split('.').next(),
            false => read == is,
        };
        if !same {
            return Err(Error::Conflict(STALE.into()));
        }
        let chosen = Chosen::of(&looked, asked)?;
        if !chosen.parts.is_empty() {
            let applied = self.begin(&record, project, &chosen.parts)?;
            return self.go_in(run, project, applied, chosen);
        }
        let run = if asked.blocks.is_empty() {
            self.done(run, |draft| {
                let because = "You put nothing of it into your project.";
                draft.step(RunStepKind::Stopped, because);
                let because = format!("{because} Its copy is still here.");
                draft.state(RunState::Stopped, because);
                draft.record.refused = true;
            })?
        } else if chosen.all {
            self.done(run, |draft| {
                let because = "The project already has all of it, so nothing had to change.";
                draft.step(RunStepKind::Applied, because);
                draft.state(RunState::Applied, because);
            })?
        } else {
            office.show(run)?
        };
        let files = chosen.files;
        Ok(RunResult { run, files })
    }

    /// Makes sure there is a way back and stores what is about to be written.
    fn begin(&self, record: &Record, project: &dyn Project, parts: &[Part]) -> Result<Applied> {
        let checkpoints = &self.0.checkpoints;
        let paths: Vec<String> = parts.iter().map(|part| part.file.path.clone()).collect();
        let task = record.task.split_whitespace().collect::<Vec<_>>().join(" ");
        let who = named(&record.by, &record.name);
        let note = format!("Before the work of {who} went in: {}", clean(&task, NOTE));
        let checkpoint = checkpoints.keep(project, &paths, &note).map_err(|error| {
            let why = "Nothing was applied, because there would be no way back.";
            Error::Conflict(format!("{why} {error}"))
        })?;
        let applied = Applied {
            files: parts.iter().map(|part| part.file.clone()).collect(),
            folders: new_folders(project, parts),
            complete: false,
            was: record.state,
            checkpoint,
        };
        let is_kept = |part: &Part| {
            let kept = checkpoints.version(&applied.checkpoint, &part.file.path);
            let kept = kept.map(|kept| side(kept.as_ref().map(|kept| &kept.data[..])));
            kept.is_ok_and(|kept| kept.same(&part.file.before))
        };
        let begun = match parts.iter().all(is_kept) {
            true => self.store_applied(&record.run_id, &applied),
            false => Err(Error::Conflict(STALE.into())),
        };
        if begun.is_err() {
            self.forget_checkpoint(&applied.checkpoint);
        }
        begun.map(|()| applied)
    }

    /// The project only changes after this is on disk.
    fn store_applied(&self, run: &RunId, applied: &Applied) -> Result<()> {
        let _alone = self.0.alone();
        let mut draft = self.0.draft(run)?;
        draft.record.applied = Some(applied.clone());
        self.0.save(draft, |_, _| Ok(())).map(|_| ())
    }

    /// For what the person has to see even when it can't be stored.
    fn done(&self, run: &RunId, change: impl FnOnce(&mut Draft)) -> Result<Run> {
        let _alone = self.0.alone();
        let mut draft = self.0.draft(run)?;
        change(&mut draft);
        Ok(self.0.close(draft))
    }

    /// `applied` names the files that have the agent's part now, and `kept` counts those
    /// where the person's version stayed.
    fn end(
        &self,
        run: &RunId,
        applied: Applied,
        kept: usize,
        kind: RunStepKind,
        because: String,
    ) -> Result<Run> {
        let checkpoint = applied.checkpoint.clone();
        let is_in = !applied.files.is_empty();
        let run = self.done(run, |draft| {
            draft.step(kind, &because);
            let state = if is_in {
                RunState::Applied
            } else {
                applied.was
            };
            draft.state(state, because);
            draft.record.applied = is_in.then_some(Applied {
                complete: true,
                ..applied
            });
        })?;
        // Where the person's version stayed, they may still want the one from before.
        if !is_in && kept == 0 {
            self.forget_checkpoint(&checkpoint);
        }
        Ok(run)
    }

    fn go_in(
        &self,
        run: &RunId,
        project: &dyn Project,
        applied: Applied,
        chosen: Chosen,
    ) -> Result<RunResult> {
        let mut parts = chosen.parts.iter().enumerate();
        let failed = parts.find_map(|(at, part)| Some((at, part.put_in(project).err()?)));
        if let Some((at, error)) = failed {
            return self.take_back(run, project, applied, chosen, at, &error);
        }
        let how = match chosen.all {
            true => "You put it into your project.",
            false => "You put a part of it into your project.",
        };
        let because = format!("{how} {} changed.", files_of(chosen.parts.len()));
        let run = self.end(run, applied, 0, RunStepKind::Applied, because)?;
        let files = chosen.files;
        Ok(RunResult { run, files })
    }

    /// One file could not be written, so those before it go out again.
    fn take_back(
        &self,
        run: &RunId,
        project: &dyn Project,
        mut applied: Applied,
        mut chosen: Chosen,
        failed: usize,
        error: &io::Error,
    ) -> Result<RunResult> {
        let is_left = |(at, part): (usize, &Part)| {
            let out = part.out(project);
            // The one that failed may have been written all the same, or its beginning.
            let maybe = at == failed && !just_changed(error) && matches!(out, Out::Put { .. });
            let result = (at < failed || maybe).then(|| part.take(out, project));
            let is_out = matches!(
                result,
                None | Some(FileOutcome::Restored | FileOutcome::AlreadyThere)
            );
            (!is_out).then(|| part.file.clone())
        };
        let parts = chosen.parts.iter().enumerate().take(failed + 1);
        applied.files = parts.filter_map(is_left).collect();
        remove_folders(project, &applied.folders);

        let path = &chosen.parts[failed].file.path;
        let refused = refused(path, why(error));
        if applied.files.is_empty() {
            self.end(run, applied, 0, RunStepKind::Failed, refused.to_string())?;
            return Err(refused);
        }
        for file in &mut chosen.files {
            let is_left = applied.files.iter().any(|left| left.path == file.path);
            if file.result == FileOutcome::Applied && !is_left {
                file.result = FileOutcome::Blocked {
                    why: match file.path == *path {
                        true => why(error).into(),
                        false => format!("It stayed as it was, because of {path}."),
                    },
                };
            }
        }
        let because = format!(
            "{path} could not be changed, and then {} could not be put back. Undo tries that \
             again.",
            files_of(applied.files.len())
        );
        let run = self.end(run, applied, 0, RunStepKind::Applied, because)?;
        let files = chosen.files;
        Ok(RunResult { run, files })
    }

    /// Takes out of the project what was applied, and nothing else.
    pub fn undo(&self, run: &RunId) -> Result<RunResult> {
        let _applying = self.applying();
        let record = self.0.record(run)?;
        let project = &*self.place_of(&record)?.project;
        let mut applied = match &record.applied {
            Some(applied) if record.state == RunState::Applied => applied.clone(),
            _ => return Err(Error::Conflict("There is nothing to undo.".into())),
        };
        let parts = self.parts(&record, &applied)?;
        let outs: Vec<Out> = parts.iter().map(|part| part.out(project)).collect();
        applied.complete = false;
        self.store_applied(run, &applied)?;

        applied.files.clear();
        let (mut files, mut kept) = (Vec::new(), 0);
        for (part, out) in parts.into_iter().zip(outs) {
            let result = part.take(out, project);
            let path = part.file.path.clone();
            match result {
                FileOutcome::Blocked { .. } => applied.files.push(part.file),
                FileOutcome::KeptYours => kept += 1,
                _ => {}
            }
            files.push(FileResult { path, result });
        }
        let (path, result) = (&files[0].path, &files[0].result);
        if let FileOutcome::Blocked { why } = result
            && applied.files.len() == files.len()
        {
            let why = format!("Nothing was undone, because of {path}. {why}");
            applied.complete = true;
            self.done(run, |draft| draft.record.applied = Some(applied))?;
            return Err(Error::Conflict(why));
        }
        remove_folders(project, &applied.folders);
        let because = match (applied.files.len(), kept) {
            (0, 0) => "You undid it. Nothing of it is in your project any more.".into(),
            (0, n) => format!("You undid it. Your own version stayed in {}.", files_of(n)),
            (n, _) => format!("You undid it, but {} could not be changed.", files_of(n)),
        };
        let run = self.end(run, applied, kept, RunStepKind::Undone, because)?;
        Ok(RunResult { run, files })
    }

    fn parts(&self, record: &Record, applied: &Applied) -> Result<Vec<Part>> {
        let mut places = Places::of(&self.0.store, &record.run_id)?;
        let parts = applied.files.iter().map(|file| {
            let kept = self.0.checkpoints.version(&applied.checkpoint, &file.path);
            let before = kept.map(|kept| kept.map(|kept| (kept.data, kept.executable)));
            let mut part = Part {
                file: file.clone(),
                before: before.map_err(|lost| lost.to_string()),
                after: None,
            };
            let mut changed = places.files.iter_mut();
            let changed = changed.find(|changed| changed.path == file.path);
            part.after = changed
                .zip(part.before().ok())
                .and_then(|(changed, before)| {
                    changed.versions.end_like(before);
                    let compared = changed.compared(before);
                    let known = file.blocks.iter().all(|at| *at < compared.stands.len());
                    let after = known.then(|| compared.with(&file.blocks)).flatten()?;
                    side(after.as_deref()).same(&file.after).then_some(after)
                });
            part
        });
        Ok(parts.collect())
    }

    /// AkashOS ended while files were written. What they are now tells how far it came.
    pub(crate) fn settle(&self, record: &Record) -> Result<()> {
        let place = self.0.place(&record.project);
        // Without access nobody can tell. A later start may.
        let (Some(mut applied), Some(place)) = (record.applied.clone(), place) else {
            return Ok(());
        };
        let project = &*place.project;
        let parts = self.parts(record, &applied)?;
        let (all, mut kept) = (parts.len(), 0);
        applied.files.clear();
        for part in parts {
            match part.out(project) {
                Out::Already => {}
                Out::Theirs => kept += 1,
                Out::Put { .. } | Out::Blocked(_) => applied.files.push(part.file),
            }
        }
        if applied.files.is_empty() {
            remove_folders(project, &applied.folders);
        }
        let undoing = record.state == RunState::Applied;
        let what = match undoing {
            true => "you undid it",
            false => "it went into your project",
        };
        let how_far = match (applied.files.len(), kept) {
            (0, 0) => "Nothing of it is there.".into(),
            (0, n) => format!("Your own version stayed in {}.", files_of(n)),
            (n, _) if n == all => "All of it is there.".into(),
            (n, _) => format!("It is in {n} of {all} files."),
        };
        let kind = match (undoing, applied.files.is_empty()) {
            (true, _) => RunStepKind::Undone,
            (false, true) => RunStepKind::Failed,
            (false, false) => RunStepKind::Applied,
        };
        let because = format!("AkashOS was restarted while {what}. {how_far}");
        self.end(&record.run_id, applied, kept, kind, because)?;
        Ok(())
    }
}

/// Folders that these files need and that aren't there yet, the outer ones first.
fn new_folders(project: &dyn Project, parts: &[Part]) -> Vec<String> {
    let mut folders: Vec<String> = Vec::new();
    let new = parts.iter().map(|part| &part.file);
    for file in new.filter(|file| file.before == Side::Missing) {
        for (end, _) in file.path.match_indices('/') {
            let folder = &file.path[..end];
            let known = folders.iter().any(|known| known == folder);
            if !known && matches!(look(project, folder), Ok((Found::Nothing, _))) {
                folders.push(folder.into());
            }
        }
    }
    folders
}

/// Only empty ones go.
fn remove_folders(project: &dyn Project, folders: &[String]) {
    for folder in folders.iter().rev() {
        let _ = project.remove_folder(folder);
    }
}

#[cfg(test)]
mod tests;
