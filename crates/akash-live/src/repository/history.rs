use std::collections::BTreeMap;

use akash_kernel::{Project, check_project_path, private_project_path};
use akash_proto::{BranchList, GitBranch, GitCommit, HistoryCursor, HistoryPage, ProjectHistory};
use gix_hash::{Kind::Sha1, ObjectId};
use gix_object::{CommitRef, Kind, TreeRefIter, bstr::ByteSlice, tree::EntryMode};

use super::{INDEX, Objects, compare, head, oid, optional};
use crate::{Error, Result, files::require_consent};

const PAGE: usize = 32;
const SCAN: usize = 128;
type Entry = (ObjectId, EntryMode);

pub(super) fn branches(project: &dyn Project) -> Result<BranchList> {
    let (current, _) = head(project)?;
    let mut heads = BTreeMap::new();
    if let Some(packed) = optional(project.git_file("packed-refs", INDEX))? {
        for line in packed.lines() {
            let Some((id, name)) = line.split_once_str(" refs/heads/") else {
                continue;
            };
            let name = name.to_str().map_err(|_| Error::Repository)?;
            check_project_path(&format!("refs/heads/{name}"))?;
            heads.insert(name.to_owned(), oid(id)?);
            if heads.len() > 4096 {
                return Err(Error::Limit);
            }
        }
    }
    // A branch update writes a loose ref without rewriting packed-refs.
    for reference in project.git_heads()? {
        let name = reference
            .strip_prefix("refs/heads/")
            .ok_or(Error::Repository)?;
        let id = project.git_file(&reference, 128)?;
        heads.insert(name.to_owned(), oid(id.trim())?);
        if heads.len() > 4096 {
            return Err(Error::Limit);
        }
    }
    let branches = heads
        .into_iter()
        .map(|(name, id)| GitBranch {
            name,
            id: id.to_string(),
        })
        .collect();
    Ok(BranchList { current, branches })
}

pub(super) fn page(project: &dyn Project, request: ProjectHistory) -> Result<HistoryPage> {
    let path = request.path.as_deref();
    if let Some(path) = path {
        require_consent(path, request.allow_private)?;
    } else if request.allow_private {
        return Err(Error::Private);
    }
    if request.line == Some(0) || request.line.is_some() && path.is_none() {
        return Err(Error::HistoryLine);
    }
    let start = match &request.start {
        Some(id) => Some(oid(id.as_bytes())?),
        None => head(project)?.1,
    };
    let mut objects = Objects::new(project);
    let mut page = HistoryPage::default();
    let mut first = start
        .map(|id| Version::read(&mut objects, id, path, request.line))
        .transpose()?;
    if let (Some(path), Some(line)) = (path, request.line) {
        let bytes = blob(&mut objects, first.as_ref().and_then(|at| at.file))?;
        let committed = compare::text(&bytes)?;
        if request.start.is_none() {
            let working = if request.allow_private {
                project.read_private(path, 2 << 20)?
            } else {
                project.read(path, 2 << 20)?
            };
            let (changed, old) = map_line(
                &akash_diff::as_lf(committed),
                &akash_diff::as_lf(compare::text(&working)?),
                line,
            )?;
            page.uncommitted = changed;
            let Some(old) = old else { return Ok(page) };
            if let Some(at) = &mut first {
                at.commit.line = Some(old);
            }
        } else {
            check_line(committed, line)?;
        }
    }
    let Some(mut at) = first else { return Ok(page) };
    let shallow = optional(project.git_file("shallow", 64 << 10))?.unwrap_or_default();
    for scanned in 0..SCAN {
        if shallow.lines().any(|line| line == at.commit.id.as_bytes()) {
            // We can list a boundary commit, but cannot credit it with
            // creating every file or line in the shallow checkout.
            page.shallow = true;
            if path.is_none() {
                page.commits.push(at.commit);
            }
            return Ok(page);
        }
        let (changed, previous) = match at.previous(&mut objects) {
            Ok(step) => step,
            Err(Error::Limit) if scanned > 0 => break,
            Err(e) => return Err(e),
        };
        if changed {
            page.commits.push(at.commit);
        }
        let Some(previous) = previous else {
            return Ok(page);
        };
        at = previous;
        if page.commits.len() == PAGE {
            break;
        }
    }
    page.next = Some(HistoryCursor {
        start: at.commit.id,
        path: at.commit.path,
        line: at.commit.line,
    });
    Ok(page)
}

struct Version {
    commit: GitCommit,
    root: ObjectId,
    file: Option<Entry>,
}

impl Version {
    fn read(
        objects: &mut Objects<'_>,
        id: ObjectId,
        path: Option<&str>,
        line: Option<u32>,
    ) -> Result<Self> {
        let data = objects.read(id, Kind::Commit)?;
        let commit = CommitRef::from_bytes(&data, Sha1).map_err(|_| Error::Repository)?;
        let root = oid(commit.tree)?;
        let file = match path {
            Some(path) => find(objects, root, path)?,
            None => None,
        };
        let author = commit.author().map_err(|_| Error::Repository)?;
        let authored_ms = author
            .time()
            .map_err(|_| Error::Repository)?
            .seconds
            .checked_mul(1000)
            .ok_or(Error::Repository)?;
        Ok(Self {
            root,
            file,
            commit: GitCommit {
                id: id.to_string(),
                parent: commit
                    .parents
                    .first()
                    .map(|id| oid(id))
                    .transpose()?
                    .map(|v| v.to_string()),
                author: author.name.to_str_lossy().chars().take(256).collect(),
                authored_ms,
                message: commit
                    .message
                    .to_str_lossy()
                    .trim_end()
                    .chars()
                    .take(1024)
                    .collect(),
                path: path.map(str::to_owned),
                line,
            },
        })
    }

    fn previous(&self, objects: &mut Objects<'_>) -> Result<(bool, Option<Self>)> {
        let Some(parent) = &self.commit.parent else {
            return Ok((self.commit.path.is_none() || self.file.is_some(), None));
        };
        let path = self.commit.path.as_deref();
        let mut old = Self::read(objects, oid(parent.as_bytes())?, path, self.commit.line)?;
        let Some(path) = path else {
            return Ok((true, Some(old)));
        };
        if self.file == old.file {
            return Ok((false, Some(old)));
        }
        if old.file.is_none() {
            if !private_project_path(path)
                && let Some(name) = compare::previous_name(objects, old.root, self.root, path)?
            {
                old.file = find(objects, old.root, &name)?;
                old.commit.path = Some(name);
            } else {
                return Ok((true, None));
            }
        }
        let Some(line) = self.commit.line else {
            return Ok((true, Some(old)));
        };
        if old.file.map(|f| f.0) == self.file.map(|f| f.0) {
            return Ok((false, Some(old)));
        }
        let before = blob(objects, old.file)?;
        let after = blob(objects, self.file)?;
        let (changed, previous) = map_line(compare::text(&before)?, compare::text(&after)?, line)?;
        old.commit.line = previous;
        Ok((changed, previous.map(|_| old)))
    }
}

// Walk only the requested path. A full pair of trees is needed only when
// the path first appears and might be a rename.
fn find(objects: &mut Objects<'_>, mut tree: ObjectId, path: &str) -> Result<Option<Entry>> {
    let mut parts = path.split('/').peekable();
    while let Some(name) = parts.next() {
        let bytes = objects.read(tree, Kind::Tree)?;
        let mut found = None;
        for entry in TreeRefIter::from_bytes(&bytes, Sha1) {
            let entry = entry.map_err(|_| Error::Repository)?;
            if entry.filename == name.as_bytes() {
                found = Some(entry);
                break;
            }
        }
        let Some(entry) = found else { return Ok(None) };
        if !entry.mode.is_tree() {
            return Ok(parts
                .peek()
                .is_none()
                .then(|| (entry.oid.to_owned(), entry.mode.normalized())));
        }
        tree = entry.oid.to_owned();
    }
    Ok(None)
}

fn blob(objects: &mut Objects<'_>, file: Option<Entry>) -> Result<Vec<u8>> {
    match file {
        Some((id, mode)) if mode.is_blob() => objects.read(id, Kind::Blob),
        Some(_) => Err(Error::HistoryLine),
        None => Ok(Vec::new()),
    }
}

fn check_line(text: &str, line: u32) -> Result<()> {
    if text.split_inclusive('\n').nth(line as usize - 1).is_none() {
        return Err(Error::HistoryLine);
    }
    Ok(())
}

/// Trace equal lines across insertions. Pair replacements by position, as
/// in the word diff. An unpaired addition has no earlier attribution.
fn map_line(before: &str, after: &str, line: u32) -> Result<(bool, Option<u32>)> {
    check_line(after, line)?;
    let pos = line - 1;
    let (mut removed, mut added) = (0, 0);
    for edit in akash_diff::line_diff(before, after)?.hunks() {
        if pos < edit.after.start {
            break;
        }
        if pos < edit.after.end {
            let offset = pos - edit.after.start;
            let old = (offset < edit.before.len() as u32).then_some(edit.before.start + offset + 1);
            return Ok((true, old));
        }
        (removed, added) = (edit.before.end, edit.after.end);
    }
    Ok((false, Some(removed + (line - added))))
}
