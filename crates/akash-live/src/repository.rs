//! Git's data formats, not a Git process. All parsers get bytes from the
//! project capability. A checkout cannot supply config, hooks or programs.

mod compare;
mod history;
mod index;
mod objects;

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    io::{self, ErrorKind},
    time::Duration,
};

use akash_kernel::{Project, ProjectReader};
use akash_proto::{
    BranchList, Change, ChangeKind, CompareProject, DiffIssue, HistoryPage, ProjectDiff,
    ProjectEntry, ProjectHistory, ProjectRef, RecentCommit, Repository,
};
use gix_hash::{Kind::Sha1, ObjectId};
use gix_object::{CommitRef, Kind, TreeRefIter, bstr::ByteSlice, tree::EntryMode};

use crate::{
    Error, Result, Workspace,
    search::walk::{Step, Walk},
};
use objects::Objects;

const FILES: usize = 16_384;
const INDEX: usize = 4 * 1024 * 1024;
const WORKTREE: usize = 64 * 1024 * 1024;
type Tree = BTreeMap<String, (ObjectId, EntryMode)>;

impl Workspace {
    async fn inspect<T: Send + 'static>(
        &self,
        id: akash_proto::ProjectId,
        operation: impl FnOnce(&dyn Project) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.project(&id)?;
        // The window can ask for a comparison while the project overview is still
        // reading Git. Wait our turn without occupying a file worker.
        let turn = tokio::time::timeout(
            Duration::from_secs(2),
            self.inspecting.clone().acquire_owned(),
        )
        .await
        .map_err(|_| Error::Busy)?
        .map_err(|_| Error::Busy)?;
        self.work(id, move |project, _| {
            let _turn = turn;
            operation(project)
        })
        .await
    }

    pub async fn repository(&self, request: ProjectRef) -> Result<Repository> {
        self.inspect(request.project_id, |project| inspect(project, FILES))
            .await
    }

    pub async fn diff(&self, request: CompareProject) -> Result<ProjectDiff> {
        self.inspect(request.project_id, move |project| {
            let mut objects = Objects::new(project);
            match compare::compare(
                &mut objects,
                request.comparison,
                request.path.as_deref(),
                request.allow_private,
            ) {
                Err(Error::Limit) if objects.exhausted() => Ok(ProjectDiff {
                    files: Vec::new(),
                    skipped: 0,
                    partial: true,
                    reasons: vec![DiffIssue::ScanLimit],
                }),
                result => result,
            }
        })
        .await
    }

    pub async fn history(&self, request: ProjectHistory) -> Result<HistoryPage> {
        self.inspect(request.project_id.clone(), move |project| {
            history::page(project, request)
        })
        .await
    }

    pub async fn branches(&self, request: ProjectRef) -> Result<BranchList> {
        self.inspect(request.project_id, history::branches).await
    }
}

pub(super) fn mark_changes(
    project: &dyn Project,
    dir: &str,
    entries: &mut [ProjectEntry],
) -> Result<()> {
    // Do not make opening a directory depend on an unbounded status scan.
    let status = inspect(project, 1024)?;
    let prefix = if dir.is_empty() {
        String::new()
    } else {
        format!("{dir}/")
    };
    let changed = status
        .changes
        .iter()
        .filter_map(|change| change.path.strip_prefix(&prefix)?.split('/').next())
        .collect::<BTreeSet<_>>();
    for entry in entries {
        if entry.blocked || entry.private {
            continue;
        }
        if changed.contains(entry.name.as_str()) {
            entry.changed = Some(true);
        } else if !status.partial && status.skipped == 0 {
            entry.changed = Some(false);
        }
    }
    Ok(())
}

fn inspect(project: &dyn Project, limit: usize) -> Result<Repository> {
    let (branch, head) = head(project)?;
    let mut commits = Vec::new();
    let mut tree = {
        let mut objects = Objects::new(project);
        match recent(&mut objects, head, &mut commits) {
            // An incomplete base would turn unseen paths into apparent additions.
            Err(Error::Limit) if objects.exhausted() => {
                return Ok(Repository {
                    branch,
                    commits,
                    changes: Vec::new(),
                    skipped: 0,
                    partial: true,
                });
            }
            result => result?,
        }
    };
    let mut changes = BTreeMap::new();
    let mut tracked = BTreeSet::new();
    let mut skipped = 0;
    let mut budget = Budget {
        bytes: WORKTREE,
        partial: false,
    };
    if let Some(bytes) = optional(project.git_file("index", INDEX))? {
        let mut reader = project.reader();
        let index = index::read(&bytes)?;
        if index.len() > limit {
            return Err(Error::Limit);
        }
        for entry in index {
            skipped += usize::from(entry.stage == 0 && entry.skip);
            let staged = match tree.remove(&entry.path) {
                _ if entry.stage != 0 => Some(ChangeKind::Conflict),
                _ if entry.intent => None,
                None => Some(ChangeKind::Added),
                Some(old) if old != (entry.id, entry.mode) => Some(ChangeKind::Modified),
                _ => None,
            };
            let unstaged = budget.compare(&mut reader, &entry)?;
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
    let mut walk = Walk::start(project, false, limit)?;
    let mut reader = project.reader();
    loop {
        match walk.step(&mut reader, |path| tracked.contains(path))? {
            Step::File { path, .. } => {
                changes
                    .entry(path.clone())
                    .or_insert(Change {
                        path,
                        staged: None,
                        unstaged: None,
                    })
                    .unstaged = Some(ChangeKind::Untracked);
            }
            Step::Continue => {}
            Step::Done => break,
        }
    }
    Ok(Repository {
        branch,
        changes: changes.into_values().collect(),
        commits,
        skipped,
        partial: budget.partial || walk.partial,
    })
}

fn optional<T>(value: io::Result<T>) -> Result<Option<T>> {
    match value {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) if e.kind() == ErrorKind::Unsupported => Err(Error::GitGrant),
        Err(e) => Err(e.into()),
    }
}

fn oid(bytes: &[u8]) -> Result<ObjectId> {
    ObjectId::from_hex(bytes).map_err(|_| Error::Repository)
}

fn blob_id(bytes: &[u8]) -> Result<ObjectId> {
    gix_object::compute_hash(Sha1, Kind::Blob, bytes).map_err(|_| Error::Repository)
}

fn lf_id(bytes: &[u8]) -> Result<Option<ObjectId>> {
    if let Ok(text) = compare::text(bytes)
        && let Cow::Owned(lf) = akash_diff::as_lf(text)
        // CR CR LF contains a literal CR, not a checkout of a stored CRLF.
        && !lf.contains("\r\n")
    {
        return blob_id(lf.as_bytes()).map(Some);
    }
    Ok(None)
}

// Prefer an exact index match, including a deliberately staged change of endings.
// Only accept conversion if the resulting bytes identify a known Git blob.
fn working_id(
    bytes: &[u8],
    indexed: Option<ObjectId>,
    committed: Option<ObjectId>,
) -> Result<ObjectId> {
    let id = blob_id(bytes)?;
    if let Some(stored) = indexed.or(committed)
        && id != stored
        && let Some(lf) = lf_id(bytes)?
        && (lf == stored || Some(lf) == committed)
    {
        return Ok(lf);
    }
    Ok(id)
}

fn head(project: &dyn Project) -> Result<(Option<String>, Option<ObjectId>)> {
    let head = optional(project.git_file("HEAD", 4096))?.ok_or(Error::Missing)?;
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

fn recent(
    objects: &mut Objects<'_>,
    mut head: Option<ObjectId>,
    commits: &mut Vec<RecentCommit>,
) -> Result<Tree> {
    let shallow = optional(objects.project.git_file("shallow", 64 * 1024))?.unwrap_or_default();
    let mut root = None;
    while let Some(id) = head {
        let data = objects.read(id, Kind::Commit)?;
        let commit = CommitRef::from_bytes(&data, Sha1).map_err(|_| Error::Repository)?;
        if commits.is_empty() {
            root = Some(oid(commit.tree)?);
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

    read_tree(objects, root)
}

fn read_tree(objects: &mut Objects<'_>, root: Option<ObjectId>) -> Result<Tree> {
    let mut pending = root
        .into_iter()
        .map(|id| (String::new(), id))
        .collect::<Vec<_>>();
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
    Ok(tree)
}

struct Budget {
    bytes: usize,
    partial: bool,
}

impl Budget {
    fn compare(
        &mut self,
        reader: &mut ProjectReader<'_>,
        entry: &index::Entry,
    ) -> Result<Option<ChangeKind>> {
        if entry.stage != 0 || entry.skip {
            return Ok(None);
        }

        if !entry.mode.is_blob() {
            self.partial = true;
            return Ok(None);
        }
        match reader.read_tracked(&entry.path, self.bytes.min(8 * 1024 * 1024)) {
            Ok((bytes, executable)) => {
                self.bytes -= bytes.len();
                if entry.intent {
                    return Ok(Some(ChangeKind::Added));
                }
                let id = working_id(&bytes, Some(entry.id), None)?;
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

#[tokio::test(start_paused = true)]
async fn a_second_inspection_waits_briefly_without_holding_a_file_worker() {
    use std::sync::Arc;

    let root = tempfile::tempdir().unwrap();
    let path = root.path();
    std::fs::create_dir(path.join("work")).unwrap();
    let kernel =
        akash_kernel::LinuxKernel::new(path.join("data"), path.join("keys"), "127.0.0.1:0")
            .unwrap()
            .with_project(path.join("work"))
            .unwrap();
    let workspace = Workspace::new(Arc::new(kernel)).unwrap();
    let id = workspace.catalog().projects[0].project_id.clone();
    let first = workspace.inspecting.try_acquire().unwrap();
    let free = workspace.workers.available_permits();
    let (asked, ()) = tokio::join!(workspace.inspect(id.clone(), |_| Ok(())), async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(workspace.workers.available_permits(), free);
        drop(first);
    });
    asked.unwrap();

    let _busy = workspace.inspecting.try_acquire().unwrap();
    let asked = workspace.inspect(id, |_| Ok(())).await;
    assert!(matches!(asked, Err(Error::Busy)));
}
