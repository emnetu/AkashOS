use std::{
    collections::{BTreeMap, BTreeSet},
    io::ErrorKind,
};

use akash_kernel::{Project, ProjectReader, private_project_path};
use akash_proto::{Comparison, DiffIssue, DiffKind, FileDiff, ProjectDiff};
use gix_hash::{Kind::Sha1, ObjectId};
use gix_object::{
    CommitRef, Kind,
    tree::{EntryKind, EntryMode},
};

use super::{
    FILES, INDEX, Objects, Tree, WORKTREE, head, index, lf_id, oid, optional, read_tree, working_id,
};
use crate::{
    Error, Result, diff_text,
    search::walk::{Step, Walk},
};

const MAX_FILE: usize = 2 << 20;
const MAX_PREVIEW: usize = 1 << 20;
const MAX_FILES: usize = 4096;

#[derive(Default)]
struct Snapshot {
    files: Tree,
    // Changed working bytes only. Never reopen a path after comparing its hash.
    working: BTreeMap<String, Vec<u8>>,
    skipped: BTreeSet<String>,
    problems: BTreeMap<String, DiffIssue>,
    reasons: BTreeSet<DiffIssue>,
}

pub(super) fn commit_root(objects: &mut Objects<'_>, id: ObjectId) -> Result<ObjectId> {
    let bytes = objects.read(id, Kind::Commit)?;
    let commit = CommitRef::from_bytes(&bytes, Sha1).map_err(|_| Error::Repository)?;
    oid(commit.tree)
}

fn committed(objects: &mut Objects<'_>, id: Option<ObjectId>) -> Result<Tree> {
    let root = id.map(|id| commit_root(objects, id)).transpose()?;
    read_tree(objects, root)
}

pub(super) fn compare(
    objects: &mut Objects<'_>,
    comparison: Comparison,
    path: Option<&str>,
    allow_private: bool,
) -> Result<ProjectDiff> {
    if let Some(path) = path {
        crate::files::require_consent(path, allow_private)?;
    } else if allow_private {
        return Err(Error::Private);
    }
    let project = objects.project;
    let mut after = Snapshot::default();
    let before = match comparison {
        Comparison::Commits { from, to } => {
            let a = committed(objects, Some(oid(from.as_bytes())?))?;
            after.files = committed(objects, Some(oid(to.as_bytes())?))?;
            a
        }
        kind => {
            let (_, head) = head(project)?;
            let mut index = Tree::new();
            let staged = matches!(kind, Comparison::Staged);
            if let Some(bytes) = optional(project.git_file("index", INDEX))? {
                for entry in index::read(&bytes)? {
                    if entry.stage != 0 {
                        after.problems.insert(entry.path, DiffIssue::Conflict);
                        continue;
                    }
                    if entry.skip && !staged {
                        after.skipped.insert(entry.path.clone());
                    }
                    if !entry.intent {
                        index.insert(entry.path, (entry.id, entry.mode));
                    }
                }
            }
            let before = if matches!(kind, Comparison::Unstaged) {
                index.clone()
            } else {
                committed(objects, head)?
            };
            if staged {
                after.files = index;
            } else {
                if let Some(path) = path
                    && !allow_private
                    && project.is_private(path)
                {
                    return Err(Error::Private);
                }
                after.worktree(project, &before, index, path)?;
            }
            before
        }
    };
    render(objects, &before, after, path)
}

impl Snapshot {
    fn worktree(
        &mut self,
        project: &dyn Project,
        before: &Tree,
        index: Tree,
        requested: Option<&str>,
    ) -> Result<()> {
        let mut reader = project.reader();
        let mut budget = WORKTREE;
        // An existing file on both sides cannot be half of an add/delete
        // rename. Avoid reading any other working file in the common case.
        if let Some(path) = requested
            && let Some(&(_, mode)) = before.get(path)
            && mode.is_blob()
            && !self.skipped.contains(path)
            && !self.problems.contains_key(path)
        {
            self.working_file(
                &mut reader,
                path,
                before,
                index.get(path),
                &mut budget,
                requested,
            )?;
            if self.files.contains_key(path) || self.problems.contains_key(path) {
                return Ok(());
            }
        }
        for (path, entry) in &index {
            let (id, mode) = *entry;
            if self.skipped.contains(path) {
                self.files.insert(path.clone(), (id, mode));
            } else if !mode.is_blob() {
                self.problems.insert(path.clone(), non_file(mode));
            } else {
                self.working_file(
                    &mut reader,
                    path,
                    before,
                    Some(entry),
                    &mut budget,
                    requested,
                )?;
            }
        }
        let mut walk = Walk::start(project, false, FILES)?;
        loop {
            match walk.step(&mut reader, |p| {
                index.contains_key(p) || self.skipped.contains(p) || self.problems.contains_key(p)
            }) {
                Ok(Step::Done) => break,
                Ok(Step::Continue) => {}
                Ok(Step::File { path, .. }) => {
                    self.working_file(&mut reader, &path, before, None, &mut budget, requested)?;
                }
                Err(Error::Limit) => {
                    self.reasons.insert(DiffIssue::ScanLimit);
                    break;
                }
                Err(e) => return Err(e),
            }
        }
        if walk.partial {
            self.reasons.insert(DiffIssue::Inaccessible);
        }
        Ok(())
    }

    fn working_file(
        &mut self,
        reader: &mut ProjectReader<'_>,
        path: &str,
        before: &Tree,
        indexed: Option<&(ObjectId, EntryMode)>,
        remaining: &mut usize,
        requested: Option<&str>,
    ) -> Result<()> {
        let limit = (*remaining).min(8 << 20);
        if requested != Some(path) && reader.is_private(path) {
            self.problems.insert(path.into(), DiffIssue::Private);
            return Ok(());
        }
        let (bytes, executable) = match reader.read_private(path, limit) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => {
                let issue = match e.kind() {
                    ErrorKind::FileTooLarge if limit < 8 << 20 => DiffIssue::ScanLimit,
                    ErrorKind::FileTooLarge => DiffIssue::TooLarge,
                    ErrorKind::PermissionDenied | ErrorKind::NotADirectory => {
                        DiffIssue::Inaccessible
                    }
                    _ => return Err(e.into()),
                };
                self.problems.insert(path.into(), issue);
                return Ok(());
            }
        };
        *remaining -= bytes.len();
        let old = before.get(path);
        let id = working_id(&bytes, indexed.map(|e| e.0), old.map(|e| e.0))?;
        let mode = match executable {
            Some(true) => EntryKind::BlobExecutable.into(),
            Some(false) => EntryKind::Blob.into(),
            None => indexed.or(old).map_or(EntryKind::Blob.into(), |e| e.1),
        };
        if old.is_none_or(|old| old.0 != id) {
            if bytes.len() > MAX_FILE {
                self.problems.insert(path.into(), DiffIssue::TooLarge);
            } else {
                self.working.insert(path.into(), bytes);
            }
        }
        self.files.insert(path.into(), (id, mode));
        Ok(())
    }
}

fn non_file(mode: EntryMode) -> DiffIssue {
    if mode.is_link() {
        DiffIssue::Link
    } else {
        DiffIssue::Submodule
    }
}

fn render(
    objects: &mut Objects<'_>,
    before: &Tree,
    mut after: Snapshot,
    requested: Option<&str>,
) -> Result<ProjectDiff> {
    let renames = renames(objects, before, &after)?;
    let sources: BTreeSet<_> = renames.values().collect();
    let names: BTreeSet<_> = before
        .keys()
        .chain(after.files.keys())
        .chain(after.problems.keys())
        .collect();
    let mut files = Vec::new();
    let mut preview = MAX_PREVIEW;
    for path in names {
        let old_path = renames.get(path);
        if sources.contains(path)
            || requested.is_some_and(|p| p != path && old_path.is_none_or(|old| p != old))
        {
            continue;
        }
        let a = before.get(old_path.unwrap_or(path));
        let b = after.files.get(path);
        let problem = after.problems.get(path).copied();
        if problem.is_none() && a == b && old_path.is_none() {
            continue;
        }
        if files.len() == MAX_FILES {
            after.reasons.insert(DiffIssue::ScanLimit);
            break;
        }
        let kind = match (a, b) {
            _ if problem.is_some() => DiffKind::Unavailable,
            _ if old_path.is_some() => DiffKind::Renamed,
            (None, _) => DiffKind::Added,
            (_, None) => DiffKind::Deleted,
            _ => DiffKind::Modified,
        };
        let mut file = FileDiff {
            path: path.clone(),
            old_path: old_path.cloned(),
            kind,
            old_executable: a.map(|(_, mode)| mode.is_executable()),
            new_executable: b.map(|(_, mode)| mode.is_executable()),
            hunks: Vec::new(),
            issue: problem,
        };
        if file.issue.is_none() {
            file.issue = if requested.is_none() && private_project_path(path) {
                Some(DiffIssue::Private)
            } else if let Some((_, mode)) = a.into_iter().chain(b).find(|(_, mode)| !mode.is_blob())
            {
                Some(non_file(*mode))
            } else if a.map(|v| v.0) == b.map(|v| v.0) {
                None
            } else if requested.is_none() && (preview == 0 || files.len() >= 64) {
                Some(DiffIssue::FileRequired)
            } else {
                match hunks(
                    objects,
                    a,
                    b,
                    after.working.remove(path),
                    requested.is_some(),
                ) {
                    Ok(hunks) => {
                        if hunks.is_empty()
                            && file.kind == DiffKind::Modified
                            && file.old_executable == file.new_executable
                        {
                            file.kind = DiffKind::LineEndings;
                        }
                        let cost = hunks
                            .iter()
                            .flat_map(|h| &h.lines)
                            .map(|l| l.text.len() + 128 + l.changed.len() * 40)
                            .sum::<usize>();
                        if requested.is_none() && cost > preview {
                            preview = 0;
                            Some(DiffIssue::FileRequired)
                        } else {
                            preview = preview.saturating_sub(cost);
                            file.hunks = hunks;
                            None
                        }
                    }
                    Err(Error::Binary) => Some(DiffIssue::Binary),
                    Err(Error::Encoding) => Some(DiffIssue::NotUtf8),
                    Err(Error::Limit) if objects.exhausted() => Some(DiffIssue::ScanLimit),
                    Err(Error::Limit) if requested.is_none() => Some(DiffIssue::FileRequired),
                    Err(Error::Limit) => Some(DiffIssue::TooLarge),
                    Err(e) => return Err(e),
                }
            };
        }
        if let Some(issue) = file.issue {
            after.reasons.insert(issue);
        }
        files.push(file);
    }
    Ok(ProjectDiff {
        files,
        skipped: requested.map_or(after.skipped.len(), |p| {
            usize::from(after.skipped.contains(p))
        }),
        partial: !after.reasons.is_empty(),
        reasons: after.reasons.into_iter().collect(),
    })
}

fn hunks(
    objects: &mut Objects<'_>,
    a: Option<&(ObjectId, EntryMode)>,
    b: Option<&(ObjectId, EntryMode)>,
    disk: Option<Vec<u8>>,
    one_file: bool,
) -> Result<Vec<akash_proto::DiffHunk>> {
    let mut blob = |entry: Option<&(ObjectId, EntryMode)>| match entry {
        Some((id, _)) => objects.read(*id, Kind::Blob),
        None => Ok(Vec::new()),
    };
    let old = blob(a)?;
    let checkout = disk.is_some() && a.is_some();
    let new = match disk {
        Some(bytes) => bytes,
        None => blob(b)?,
    };
    let (old, new) = (text(&old)?, text(&new)?);
    if checkout {
        akash_diff::diff_checkout(old, new, one_file).map_err(Error::from)
    } else if one_file {
        akash_diff::diff_file(old, new).map_err(Error::from)
    } else {
        diff_text(old, new)
    }
}

pub(super) fn text(bytes: &[u8]) -> Result<&str> {
    if bytes.contains(&0) {
        return Err(Error::Binary);
    }
    std::str::from_utf8(bytes).map_err(|_| Error::Encoding)
}

pub(super) fn previous_name(
    objects: &mut Objects<'_>,
    old: ObjectId,
    new: ObjectId,
    path: &str,
) -> Result<Option<String>> {
    let before = read_tree(objects, Some(old))?;
    let after = Snapshot {
        files: read_tree(objects, Some(new))?,
        ..Snapshot::default()
    };
    Ok(renames(objects, &before, &after)?.remove(path))
}

// Exact object identity is cheap even for thousands of moves. Bound the
// second pass for renames edited at the same time; never try every pair.
fn renames(
    objects: &mut Objects<'_>,
    before: &Tree,
    after: &Snapshot,
) -> Result<BTreeMap<String, String>> {
    let candidate = |p: &String, mode: &EntryMode| {
        mode.is_blob() && !private_project_path(p) && !after.problems.contains_key(p)
    };
    let mut removed = BTreeMap::<ObjectId, Vec<&String>>::new();
    for (p, (id, mode)) in before {
        if !after.files.contains_key(p) && candidate(p, mode) {
            removed.entry(*id).or_default().push(p);
        }
    }
    let mut pairs = BTreeMap::new();
    let mut added = Vec::new();
    for (p, (id, mode)) in &after.files {
        if before.contains_key(p) || !candidate(p, mode) {
            continue;
        }
        let mut source = removed.get_mut(id).and_then(Vec::pop);
        if source.is_none()
            && !removed.is_empty()
            && let Some(bytes) = after.working.get(p)
            && let Some(lf) = lf_id(bytes)?
        {
            source = removed.get_mut(&lf).and_then(Vec::pop);
        }
        if let Some(old) = source {
            pairs.insert(p.clone(), old.clone());
        } else {
            added.push((p, *id));
        }
    }
    let deleted = removed.into_values().flatten().collect::<Vec<_>>();
    if added.is_empty() || deleted.is_empty() || added.len() > 8 || deleted.len() > 8 {
        return Ok(pairs);
    }
    let mut originals = Vec::new();
    for old in deleted {
        let bytes = objects.read(before[old].0, Kind::Blob)?;
        if bytes.len() <= 128 << 10 && text(&bytes).is_ok() {
            originals.push((old, bytes));
        }
    }
    for (path, id) in added {
        let stored;
        let bytes = match after.working.get(path) {
            Some(bytes) => bytes,
            None => {
                stored = objects.read(id, Kind::Blob)?;
                &stored
            }
        };
        if bytes.len() > 128 << 10 {
            continue;
        }
        let Ok(new) = text(bytes) else { continue };
        let best = originals
            .iter()
            .enumerate()
            .map(|(i, (_, old))| Ok((i, akash_diff::word_similarity(text(old)?, new))))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .max_by_key(|(_, score)| *score);
        if let Some((i, score)) = best
            && score >= 60
        {
            pairs.insert(path.clone(), originals.remove(i).0.clone());
        }
    }
    Ok(pairs)
}
