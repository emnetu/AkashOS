//! Git's data formats, not a Git process. All parsers get bytes from the
//! project capability. A checkout cannot supply config, hooks or programs.

mod index;
mod objects;

use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, ErrorKind},
    path::Path,
};

use akash_kernel::Project;
use akash_proto::{Change, ChangeKind, ProjectRef, RecentCommit, Repository};
use gix_hash::{Kind::Sha1, ObjectId};
use gix_object::{CommitRef, Kind, TreeRefIter, bstr::ByteSlice, tree::EntryMode};

use crate::{Error, Result, Workspace};
use objects::Objects;

const FILES: usize = 16_384;
const INDEX: usize = 4 * 1024 * 1024;
const WORKTREE: usize = 64 * 1024 * 1024;
type Tree = BTreeMap<String, (ObjectId, EntryMode)>;

impl Workspace {
    pub async fn repository(&self, request: ProjectRef) -> Result<Repository> {
        let inspecting = self.inspecting.clone();
        self.work(request.project_id, move |project, _| {
            let _slot = inspecting.try_acquire().map_err(|_| Error::Busy)?;
            inspect(project)
        })
        .await
    }
}

fn inspect(project: &dyn Project) -> Result<Repository> {
    let (branch, head) = head(project)?;
    let (commits, mut tree) = history(project, head)?;
    let mut changes = BTreeMap::new();
    let mut tracked = BTreeSet::new();
    let mut budget = Budget {
        files: FILES,
        rules: 1024 * 1024,
        bytes: WORKTREE,
        partial: false,
    };
    if let Some(bytes) = optional(project.git_file("index", INDEX))? {
        for entry in index::read(&bytes)? {
            let staged = match tree.remove(&entry.path) {
                _ if entry.stage != 0 => Some(ChangeKind::Conflict),
                _ if entry.intent => None,
                None => Some(ChangeKind::Added),
                Some(old) if old != (entry.id, entry.mode) => Some(ChangeKind::Modified),
                _ => None,
            };
            let unstaged = budget.compare(project, &entry)?;
            let path = entry.path;
            tracked.insert(path.clone());
            if staged.is_some() || unstaged.is_some() {
                changes.insert(
                    path.clone(),
                    Change {
                        path,
                        staged,
                        unstaged,
                    },
                );
            }
        }
    }
    for path in tree.into_keys() {
        changes.insert(
            path.clone(),
            Change {
                path,
                staged: Some(ChangeKind::Deleted),
                unstaged: None,
            },
        );
    }
    let mut ignore = gix_ignore::Search::default();
    if let Some(bytes) = optional(project.git_file("info/exclude", 64 * 1024))? {
        ignore.add_patterns_buffer(&bytes, "info/exclude", None, Default::default())?;
    }
    untracked(
        project,
        "",
        &tracked,
        &mut changes,
        &mut ignore,
        &mut budget,
    )?;
    Ok(Repository {
        branch,
        changes: changes.into_values().collect(),
        commits,
        partial: budget.partial,
    })
}

fn optional<T>(value: io::Result<T>) -> Result<Option<T>> {
    match value {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn oid(bytes: &[u8]) -> Result<ObjectId> {
    ObjectId::from_hex(bytes).map_err(|_| Error::Repository)
}

fn head(project: &dyn Project) -> Result<(Option<String>, Option<ObjectId>)> {
    let head = project.git_file("HEAD", 4096)?;
    let head = std::str::from_utf8(&head)
        .map_err(|_| Error::Repository)?
        .trim();
    let Some(name) = head.strip_prefix("ref: ") else {
        return Ok((None, Some(oid(head.as_bytes())?)));
    };
    let branch = name.strip_prefix("refs/heads/").ok_or(Error::Repository)?;
    let id = if let Some(loose) = optional(project.git_file(name, 128))? {
        Some(oid(loose.trim())?)
    } else if let Some(packed) = optional(project.git_file("packed-refs", INDEX))? {
        packed
            .lines()
            .filter_map(|line| line.split_once_str(" "))
            .find(|(_, reference)| *reference == name.as_bytes())
            .map(|(hash, _)| oid(hash))
            .transpose()?
    } else {
        None // An unborn branch.
    };
    Ok((Some(branch.to_owned()), id))
}

fn history(project: &dyn Project, mut head: Option<ObjectId>) -> Result<(Vec<RecentCommit>, Tree)> {
    let shallow = optional(project.git_file("shallow", 64 * 1024))?.unwrap_or_default();
    let mut objects = Objects::new(project);
    let mut commits = Vec::new();
    let mut pending = Vec::new();
    while let Some(id) = head {
        let data = objects.read(id, Kind::Commit)?;
        let commit = CommitRef::from_bytes(&data, Sha1).map_err(|_| Error::Repository)?;
        if commits.is_empty() {
            pending.push((String::new(), oid(commit.tree)?));
        }
        let subject = commit
            .message_summary()
            .to_str_lossy()
            .chars()
            .take(256)
            .collect();
        let hex = id.to_string();
        let boundary = shallow.lines().any(|line| line == hex.as_bytes());
        commits.push(RecentCommit { id: hex, subject });
        if commits.len() == 10 || boundary {
            break;
        }
        head = commit.parents.first().map(|id| oid(id)).transpose()?;
    }

    let mut tree = Tree::new();
    let mut budget = FILES;
    while let Some((prefix, id)) = pending.pop() {
        let data = objects.read(id, Kind::Tree)?;
        for entry in TreeRefIter::from_bytes(&data, Sha1) {
            budget = budget.checked_sub(1).ok_or(Error::Limit)?;
            let entry = entry.map_err(|_| Error::Repository)?;
            let name = entry.filename.to_str().map_err(|_| Error::Repository)?;
            let path = format!("{prefix}{name}");
            if path.len() > 1024 {
                return Err(Error::Limit);
            }
            if name.contains('/') || akash_kernel::check_project_path(&path).is_err() {
                return Err(Error::Repository);
            }
            if entry.mode.is_tree() {
                pending.push((format!("{path}/"), entry.oid.to_owned()));
            } else {
                tree.insert(path, (entry.oid.to_owned(), entry.mode.normalized()));
            }
        }
    }
    Ok((commits, tree))
}

struct Budget {
    files: usize,
    rules: usize,
    bytes: usize,
    partial: bool,
}

impl Budget {
    fn compare(
        &mut self,
        project: &dyn Project,
        entry: &index::Entry,
    ) -> Result<Option<ChangeKind>> {
        if entry.stage != 0 || entry.skip {
            return Ok(None);
        }
        if !entry.mode.is_blob() {
            self.partial = true;
            return Ok(None);
        }
        match project.read_tracked(&entry.path, self.bytes.min(8 * 1024 * 1024)) {
            Ok((bytes, executable)) => {
                self.bytes -= bytes.len();
                if entry.intent {
                    return Ok(Some(ChangeKind::Added));
                }
                let id = gix_object::compute_hash(Sha1, Kind::Blob, &bytes)
                    .map_err(|_| Error::Repository)?;
                let changed = executable.is_some_and(|x| x != entry.mode.is_executable());
                Ok((changed || id != entry.id).then_some(ChangeKind::Modified))
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Some(ChangeKind::Deleted)),
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::PermissionDenied | ErrorKind::FileTooLarge
                ) =>
            {
                self.partial = true;
                Ok(None)
            }
            Err(e) => Err(e.into()),
        }
    }
}

fn untracked(
    project: &dyn Project,
    dir: &str,
    tracked: &BTreeSet<String>,
    changes: &mut BTreeMap<String, Change>,
    ignore: &mut gix_ignore::Search,
    budget: &mut Budget,
) -> Result<()> {
    let files = project.list(dir)?;
    budget.files = budget.files.checked_sub(files.len()).ok_or(Error::Limit)?;
    let before = ignore.patterns.len();
    let path = |name: &str| {
        if dir.is_empty() {
            name.to_owned()
        } else {
            format!("{dir}/{name}")
        }
    };
    if files.iter().any(|e| e.name == ".gitignore" && !e.directory) {
        let rules = path(".gitignore");
        let bytes = project.read(&rules, budget.rules.min(64 * 1024))?;
        budget.rules -= bytes.len();
        let base = Path::new("project");
        ignore.add_patterns_buffer(&bytes, base.join(rules), Some(base), Default::default())?;
    }
    for file in files {
        let path = path(&file.name);
        if akash_kernel::check_project_path(&path).is_err() {
            budget.partial = true;
            continue;
        }
        if tracked.contains(&path)
            || ignore
                .pattern_matching_relative_path(
                    path.as_bytes().as_bstr(),
                    Some(file.directory),
                    gix_glob::pattern::Case::Sensitive,
                )
                .is_some_and(|m| !m.pattern.is_negative())
        {
            continue;
        }
        if file.directory {
            untracked(project, &path, tracked, changes, ignore, budget)?;
        } else {
            changes
                .entry(path.clone())
                .or_insert(Change {
                    path,
                    staged: None,
                    unstaged: None,
                })
                .unstaged = Some(ChangeKind::Untracked);
        }
    }
    ignore.patterns.truncate(before);
    Ok(())
}
