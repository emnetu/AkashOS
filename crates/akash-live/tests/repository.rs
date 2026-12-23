use std::{fs, process::Command, sync::Arc};

use akash_kernel::LinuxKernel;
use akash_live::{Error, Workspace};
use akash_proto::{
    ChangeKind, CompareProject, Comparison, DiffIssue, DiffKind, ProjectHistory, ProjectRef,
};

fn workspace() -> (tempfile::TempDir, Workspace, ProjectRef) {
    let root = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let path = root.path();
    fs::create_dir(path.join("work")).unwrap();
    let kernel = LinuxKernel::new(path.join("data"), path.join("keys"), "127.0.0.1:0")
        .unwrap()
        .with_project(path.join("work"))
        .unwrap();
    let workspace = Workspace::new(Arc::new(kernel)).unwrap();
    let project_id = workspace.catalog().projects[0].project_id.clone();
    (root, workspace, ProjectRef { project_id })
}

fn git(root: &tempfile::TempDir) -> impl Fn(&[&str]) {
    let work = root.path().join("work");
    move |args: &[&str]| {
        // Only the test uses Git, to produce independent inputs for the Rust reader.
        let status = Command::new("git")
            .env_clear()
            .env("HOME", root.path())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .current_dir(&work)
            .args([
                "--no-pager",
                "-c",
                "user.name=River",
                "-c",
                "user.email=river@example.invalid",
                "-c",
                "core.autocrlf=false",
                "-c",
                "pack.threads=1",
            ])
            .args(args)
            .status()
            .unwrap();
        assert!(status.success());
    }
}

#[tokio::test]
async fn a_real_checkout_before_and_after_packing() {
    let (root, workspace, project) = workspace();
    let status = || workspace.repository(project.clone());
    let work = root.path().join("work");
    let git = git(&root);
    git(&["init", "-q", "-b", "trunk"]);
    let unborn = status().await.unwrap();
    assert_eq!(unborn.branch.as_deref(), Some("trunk"));
    assert!(unborn.commits.is_empty());
    fs::create_dir(work.join("src")).unwrap();
    fs::write(work.join(".gitignore"), "*.tmp\n").unwrap();
    fs::write(work.join("src").join(".gitignore"), "/generated/\n").unwrap();
    fs::write(work.join("src").join("main"), "one").unwrap();
    fs::write(work.join("gone"), "old").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "Start"]);
    fs::write(work.join("src").join("main"), "two").unwrap();
    git(&["commit", "-qam", "Second"]);
    assert!(status().await.unwrap().changes.is_empty());
    fs::write(work.join("src").join("main"), "three").unwrap();
    git(&["add", "."]);
    fs::write(work.join("src").join("main"), "four").unwrap();
    fs::write(work.join("src").join("ignore.tmp"), "temp").unwrap();
    let generated = work.join("src").join("generated");
    fs::create_dir(&generated).unwrap();
    fs::write(generated.join("artifact"), "tmp").unwrap();
    fs::remove_file(work.join("gone")).unwrap();
    fs::write(work.join("extra"), "added").unwrap();
    let snapshot = status().await.unwrap();
    assert!(!snapshot.partial);
    assert_eq!(snapshot.branch.as_deref(), Some("trunk"));
    assert_eq!(
        snapshot
            .commits
            .iter()
            .map(|c| c.subject.as_str())
            .collect::<Vec<_>>(),
        ["Second", "Start"]
    );
    use ChangeKind::*;
    assert_eq!(
        snapshot
            .changes
            .iter()
            .map(|c| (c.path.as_str(), c.staged, c.unstaged))
            .collect::<Vec<_>>(),
        [
            ("extra", None, Some(Untracked)),
            ("gone", None, Some(Deleted)),
            ("src/main", Some(Modified), Some(Modified))
        ]
    );
    git(&["add", "-N", "extra"]);
    let intent = status().await.unwrap();
    assert_eq!(intent.changes[0].unstaged, Some(Added));
    assert_eq!(intent.changes[0].staged, None);
    git(&["reset", "-q", "HEAD", "--", "extra"]);
    git(&["update-index", "--index-version=4"]);
    assert_eq!(status().await.unwrap(), snapshot);
    let disguised = "file\u{202e}txt";
    fs::write(work.join(disguised), "new").unwrap();
    git(&["add", "--", disguised]);
    fs::remove_file(work.join(disguised)).unwrap();
    assert!(matches!(status().await, Err(Error::Repository)));
    git(&["reset", "-q", "HEAD", "--", disguised]);
    git(&["pack-refs", "--all"]);
    git(&["repack", "-adq"]);
    git(&["prune-packed", "-q"]);
    assert_eq!(status().await.unwrap(), snapshot);
    let metadata = work.join(".git");
    // No configuration, helpers or alternates are needed to read local data.
    fs::write(metadata.join("config"), "invalid configuration").unwrap();
    assert_eq!(status().await.unwrap(), snapshot);
    fs::write(
        metadata.join("shallow"),
        format!("{}\n", snapshot.commits[0].id),
    )
    .unwrap();
    assert_eq!(status().await.unwrap().commits.len(), 1);
    fs::write(
        metadata.join("HEAD"),
        format!("{}\n", snapshot.commits[0].id),
    )
    .unwrap();
    assert_eq!(status().await.unwrap().branch, None);
    fs::hard_link(work.join("src").join("main"), root.path().join("outside")).unwrap();
    assert!(status().await.unwrap().partial);
    let mut index = fs::read(metadata.join("index")).unwrap();
    index[12] ^= 1;
    fs::write(metadata.join("index"), index).unwrap();
    assert!(matches!(status().await, Err(Error::Repository)));
    fs::write(metadata.join("index"), b"damaged").unwrap();
    assert!(matches!(status().await, Err(Error::Repository)));
    fs::File::create(metadata.join("index"))
        .unwrap()
        .set_len(4 * 1024 * 1024 + 1)
        .unwrap();
    assert!(matches!(status().await, Err(Error::Limit)));
}

#[tokio::test]
async fn compare_index_head_worktree_and_commits_with_renames() {
    let (root, workspace, project) = workspace();
    let work = root.path().join("work");
    let git = git(&root);
    git(&["init", "-q", "-b", "trunk"]);
    fs::write(work.join("one"), "the first value\nunchanged\n").unwrap();
    fs::write(work.join("two"), "a separate file").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "First"]);
    fs::rename(work.join("one"), work.join("moved")).unwrap();
    fs::rename(work.join("two"), work.join("other")).unwrap();
    fs::write(work.join("moved"), "the second value\nunchanged\n").unwrap();
    git(&["add", "-A"]);
    let compare = |comparison, path: Option<&str>| {
        workspace.diff(CompareProject {
            project_id: project.project_id.clone(),
            path: path.map(str::to_owned),
            comparison,
            allow_private: false,
        })
    };
    let staged = compare(Comparison::Staged, None).await.unwrap();
    assert!(!staged.partial);
    assert_eq!(staged.files.len(), 2);
    let moved = &staged.files[0];
    assert_eq!(moved.kind, DiffKind::Renamed);
    assert_eq!(moved.old_path.as_deref(), Some("one"));
    assert_eq!(moved.path, "moved");
    assert_eq!(moved.hunks[0].lines[1].changed[0].start, 4);
    assert_eq!(staged.files[1].old_path.as_deref(), Some("two"));
    assert!(staged.files[1].hunks.is_empty());
    fs::write(work.join("moved"), "the third value\nunchanged\n").unwrap();
    let unstaged = compare(Comparison::Unstaged, Some("moved")).await.unwrap();
    assert_eq!(unstaged.files.len(), 1);
    let lines = &unstaged.files[0].hunks[0].lines;
    assert_eq!(lines[0].text, "the second value");
    assert_eq!(lines[1].text, "the third value");
    let working = compare(Comparison::Working, Some("one")).await.unwrap();
    assert_eq!(working.files.len(), 1);
    assert_eq!(working.files[0].path, "moved");
    assert_eq!(working.files[0].hunks[0].lines[0].text, "the first value");
    git(&["commit", "-qm", "Second"]);
    git(&["repack", "-adq"]);
    git(&["prune-packed", "-q"]);
    let commits = workspace.repository(project.clone()).await.unwrap().commits;
    let between = compare(
        Comparison::Commits {
            from: commits[1].id.clone(),
            to: commits[0].id.clone(),
        },
        Some("moved"),
    )
    .await
    .unwrap();
    assert_eq!(between.files[0].kind, DiffKind::Renamed);
    assert!(between.files[0].hunks == moved.hunks);
    assert!(matches!(
        compare(
            Comparison::Commits {
                from: "HEAD".into(),
                to: commits[0].id.clone()
            },
            None
        )
        .await,
        Err(Error::Repository)
    ));
}

#[tokio::test]
async fn omitted_hunks_have_reasons_and_private_blobs_require_an_exact_request() {
    let (root, workspace, project) = workspace();
    let work = root.path().join("work");
    let git = git(&root);
    git(&["init", "-q", "-b", "trunk"]);
    fs::write(work.join(".env.example"), "a sample").unwrap();
    fs::write(work.join("binary"), [0, 1]).unwrap();
    fs::write(work.join("invalid"), [255]).unwrap();
    for i in 0..70 {
        fs::write(work.join(format!("item{i:02}")), "new").unwrap();
    }
    git(&["add", "."]);
    let compare = |path: Option<&str>, allow_private| {
        workspace.diff(CompareProject {
            project_id: project.project_id.clone(),
            path: path.map(str::to_owned),
            comparison: Comparison::Staged,
            allow_private,
        })
    };
    let all = compare(None, false).await.unwrap();
    assert!(all.partial);
    for reason in [
        DiffIssue::Private,
        DiffIssue::Binary,
        DiffIssue::NotUtf8,
        DiffIssue::FileRequired,
    ] {
        assert!(all.reasons.contains(&reason));
    }
    assert!(all.files[0].hunks.is_empty());
    assert!(matches!(compare(None, true).await, Err(Error::Private)));
    assert!(matches!(
        compare(Some(".env.example"), false).await,
        Err(Error::Private)
    ));
    let private = compare(Some(".env.example"), true).await.unwrap();
    assert_eq!(private.files[0].hunks[0].lines[0].text, "a sample");
    let last = compare(Some("item69"), false).await.unwrap();
    assert!(!last.partial);
    assert_eq!(last.files[0].hunks[0].lines[0].text, "new");
}

#[tokio::test]
async fn changes_to_code_about_secrets_show_unless_git_is_told_to_leave_the_file_out() {
    let (root, workspace, project) = workspace();
    let work = root.path().join("work");
    let git = git(&root);
    git(&["init", "-q", "-b", "trunk"]);
    let write = |text: &str| {
        for name in ["my_secret.py", "token.rs"] {
            fs::write(work.join(name), text).unwrap();
        }
    };
    write("one\n");
    git(&["add", "."]);
    git(&["commit", "-qm", "Start"]);
    fs::write(work.join(".gitignore"), "my_*\n").unwrap();
    write("two\n");
    let compare = |path: Option<&str>, allow_private| {
        workspace.diff(CompareProject {
            project_id: project.project_id.clone(),
            path: path.map(str::to_owned),
            comparison: Comparison::Working,
            allow_private,
        })
    };
    let all = compare(None, false).await.unwrap().files;
    let told = |file: &akash_proto::FileDiff| (file.path.clone(), file.issue, file.hunks.len());
    assert_eq!(
        all.iter().map(told).collect::<Vec<_>>(),
        [
            (".gitignore".into(), None, 1),
            ("my_secret.py".into(), Some(DiffIssue::Private), 0),
            ("token.rs".into(), None, 1),
        ]
    );
    assert!(matches!(
        compare(Some("my_secret.py"), false).await,
        Err(Error::Private)
    ));
    let asked_for = compare(Some("my_secret.py"), true).await.unwrap();
    assert_eq!(asked_for.files[0].hunks[0].lines[1].text, "two");
}

#[tokio::test]
async fn a_large_change_is_only_returned_when_its_file_opens() {
    let (root, workspace, project) = workspace();
    let git = git(&root);
    git(&["init", "-q", "-b", "main"]);
    fs::write(
        root.path().join("work").join("grid"),
        "one\n".repeat(20_000),
    )
    .unwrap();
    let compare = |path| {
        workspace.diff(CompareProject {
            project_id: project.project_id.clone(),
            path,
            comparison: Comparison::Working,
            allow_private: false,
        })
    };
    let preview = compare(None).await.unwrap();
    assert_eq!(preview.files[0].issue, Some(DiffIssue::FileRequired));
    assert!(preview.files[0].hunks.is_empty());
    let opened = compare(Some("grid".into())).await.unwrap();
    assert!(!opened.partial);
    let lines = &opened.files[0].hunks[0].lines;
    assert_eq!(lines.len(), 20_000);
    assert_eq!(lines[19_999].new_line, Some(20_000));
}

#[tokio::test]
async fn a_line_follows_edits_and_moves_without_crediting_uncommitted_or_shallow_lines() {
    let (root, workspace, project) = workspace();
    let work = root.path().join("work");
    let git = git(&root);
    git(&["init", "-q", "-b", "trunk"]);
    fs::create_dir(work.join("src")).unwrap();
    fs::write(work.join("src/old"), "first\nkey: red\ntail\n").unwrap();
    fs::write(work.join(".env.example"), "sample").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "Start"]);
    fs::write(work.join("src/old"), "intro\nfirst\nkey: red\ntail\n").unwrap();
    git(&["commit", "-qam", "Insert a line"]);
    git(&["mv", "src/old", "src/new"]);
    fs::write(work.join("src/new"), "intro\nfirst\nkey: green\ntail\n").unwrap();
    git(&[
        "commit",
        "--author=Finch <finch@example.invalid>",
        "--date=2023-11-14T22:13:20Z",
        "-qam",
        "Move and edit",
        "-m",
        "Second paragraph",
    ]);
    git(&["commit", "--allow-empty", "-qm", "No change"]);
    git(&["repack", "-adq"]);
    git(&["prune-packed", "-q"]);
    fs::write(
        work.join("src/new"),
        "local\nintro\nfirst\nkey: green\ntail\n",
    )
    .unwrap();
    let request = |line| ProjectHistory {
        project_id: project.project_id.clone(),
        path: Some("src/new".into()),
        line,
        start: None,
        allow_private: false,
    };
    let file = workspace.history(request(None)).await.unwrap();
    assert_eq!(file.commits.len(), 3);
    assert_eq!(file.commits[1].path.as_deref(), Some("src/old"));
    let line = workspace.history(request(Some(4))).await.unwrap();
    assert!(!line.uncommitted && line.next.is_none());
    assert_eq!(line.commits.len(), 2);
    let last = &line.commits[0];
    assert_eq!(last.author, "Finch");
    assert_eq!(last.authored_ms, 1_700_000_000_000);
    assert_eq!(last.message, "Move and edit\n\nSecond paragraph");
    assert_eq!(last.line, Some(3));
    assert_eq!(line.commits[1].message, "Start");
    assert_eq!(line.commits[1].line, Some(2));
    assert_eq!(line.commits[1].path.as_deref(), Some("src/old"));
    let inserted = workspace.history(request(Some(1))).await.unwrap();
    assert!(inserted.uncommitted && inserted.commits.is_empty());
    for invalid in [0, 6] {
        assert!(matches!(
            workspace.history(request(Some(invalid))).await,
            Err(Error::HistoryLine)
        ));
    }
    let mut private = request(Some(1));
    private.path = Some(".env.example".into());
    assert!(matches!(
        workspace.history(private.clone()).await,
        Err(Error::Private)
    ));
    private.allow_private = true;
    assert_eq!(workspace.history(private).await.unwrap().commits.len(), 1);
    fs::write(work.join(".git/shallow"), format!("{}\n", last.id)).unwrap();
    let shallow = workspace.history(request(Some(4))).await.unwrap();
    assert!(shallow.shallow && shallow.commits.is_empty());
}

#[tokio::test]
async fn log_pages_and_loose_heads_supersede_packed_tips() {
    let (root, workspace, project) = workspace();
    let git = git(&root);
    git(&["init", "-q", "-b", "trunk"]);
    git(&["commit", "--allow-empty", "-qm", "Base"]);
    git(&["branch", "feature/packed"]);
    git(&["pack-refs", "--all"]);
    for n in 1..=33 {
        git(&["commit", "--allow-empty", "-qm", &format!("Change {n}")]);
    }
    git(&["branch", "feature/loose"]);
    let request = ProjectHistory {
        project_id: project.project_id.clone(),
        start: None,
        path: None,
        line: None,
        allow_private: false,
    };
    let mut first = workspace.history(request.clone()).await.unwrap();
    assert!(first.commits.len() > 10);
    let next = first.next.unwrap();
    assert_eq!(
        first.commits.last().unwrap().parent.as_deref(),
        Some(next.start.as_str())
    );
    let second = workspace
        .history(ProjectHistory {
            start: Some(next.start),
            ..request
        })
        .await
        .unwrap();
    assert!(second.next.is_none());
    first.commits.extend(second.commits);
    assert_eq!(first.commits.len(), 34);
    assert_eq!(first.commits.last().unwrap().message, "Base");
    let heads = workspace.branches(project).await.unwrap();
    assert_eq!(heads.current.as_deref(), Some("trunk"));
    assert_eq!(
        heads
            .branches
            .iter()
            .map(|b| b.name.as_str())
            .collect::<Vec<_>>(),
        ["feature/loose", "feature/packed", "trunk"]
    );
    assert_eq!(heads.branches[0].id, first.commits[0].id);
    assert_eq!(heads.branches[1].id, first.commits[33].id);
    assert_eq!(heads.branches[2].id, first.commits[0].id);
}

#[tokio::test]
async fn local_clones_read_shared_loose_objects_and_packs() {
    let (root, _, _) = workspace();
    let git = git(&root);
    git(&["init", "-q", "-b", "trunk"]);
    fs::write(root.path().join("work").join("source"), "before").unwrap();
    git(&["add", "source"]);
    git(&["commit", "-qm", "Start"]);
    git(&["clone", "--local", "-q", ".", "../loose"]);
    git(&["repack", "-adq"]);
    git(&["prune-packed", "-q"]);
    git(&["clone", "--local", "-q", ".", "../packed"]);
    for name in ["loose", "packed"] {
        let copy = root.path().join(name);
        let objects = copy.join(".git").join("objects");
        // Also exercise the shared-file path when Git chose to copy a file.
        for folder in fs::read_dir(objects).unwrap() {
            let folder = folder.unwrap();
            if folder.file_name() == "info" {
                continue;
            }
            for item in fs::read_dir(folder.path()).unwrap() {
                let item = item.unwrap();
                fs::hard_link(item.path(), root.path().join(item.file_name())).unwrap();
            }
        }
        let kernel = LinuxKernel::new(
            root.path().join("data"),
            root.path().join("keys"),
            "127.0.0.1:0",
        )
        .unwrap()
        .with_project(&copy)
        .unwrap();
        let workspace = Workspace::new(Arc::new(kernel)).unwrap();
        let project_id = workspace.catalog().projects[0].project_id.clone();
        let status = workspace
            .repository(ProjectRef {
                project_id: project_id.clone(),
            })
            .await
            .unwrap();
        assert!(status.changes.is_empty() && !status.partial);
        assert_eq!(status.commits[0].subject, "Start");
        fs::write(copy.join("source"), "after").unwrap();
        let diff = workspace
            .diff(CompareProject {
                project_id,
                path: Some("source".into()),
                comparison: Comparison::Working,
                allow_private: false,
            })
            .await
            .unwrap();
        assert_eq!(diff.files[0].hunks[0].lines[0].text, "before");
        assert_eq!(diff.files[0].hunks[0].lines[1].text, "after");
    }
}

#[tokio::test]
async fn git_never_discovers_a_parent_or_follows_a_gitdir_pointer() {
    let (root, workspace, project) = workspace();
    fs::create_dir(root.path().join(".git")).unwrap();
    fs::write(
        root.path().join(".git").join("HEAD"),
        "ref: refs/heads/private",
    )
    .unwrap();
    assert!(workspace.repository(project.clone()).await.is_err());
    fs::write(root.path().join("work").join(".git"), "gitdir: ../.git").unwrap();
    assert!(matches!(
        workspace.repository(project.clone()).await,
        Err(Error::GitGrant)
    ));
    fs::write(root.path().join("work").join("visible.rs"), "sample").unwrap();
    let mut page = workspace
        .search(akash_proto::ProjectSearch {
            project_id: project.project_id.clone(),
            kind: akash_proto::SearchKind::Text,
            query: "sample".into(),
            case_sensitive: false,
            include_ignored: false,
        })
        .await
        .unwrap();
    // On a busy computer a page can end before it has found anything.
    let mut matches = page.matches;
    while let Some(cursor) = page.cursor {
        let project_id = project.project_id.clone();
        let more = akash_proto::SearchMore { project_id, cursor };
        page = workspace.search_more(more).await.unwrap();
        matches.extend(page.matches);
    }
    assert!(matches!(
        matches.as_slice(),
        [akash_proto::SearchHit::Text { path, .. }] if path == "visible.rs"
    ));
    let git = root.path().join("work").join(".git");
    fs::remove_file(&git).unwrap();
    fs::create_dir(&git).unwrap();
    fs::write(git.join("HEAD"), "ref: refs/heads/../../config\n").unwrap();
    assert!(matches!(
        workspace.repository(project).await,
        Err(Error::Denied)
    ));
}
