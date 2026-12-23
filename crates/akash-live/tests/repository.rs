use std::{fs, process::Command, sync::Arc};

use akash_kernel::LinuxKernel;
use akash_live::{Error, SaveOutcome, Workspace};
use akash_proto::{
    ChangeKind, CompareProject, Comparison, DiffIssue, DiffKind, LineEnding, OpenFile,
    ProjectHistory, ProjectPath, ProjectRef, ProjectSearch, SaveFile, SearchHit, SearchKind,
    SearchMore, SearchPage,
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

fn git(root: &tempfile::TempDir) -> impl Fn(&[&str]) -> String {
    git_with_crlf(root, "false")
}

fn git_with_crlf(root: &tempfile::TempDir, mode: &str) -> impl Fn(&[&str]) -> String {
    let work = root.path().join("work");
    let autocrlf = format!("core.autocrlf={mode}");
    move |args: &[&str]| {
        // Only the test uses Git, to produce independent inputs for the Rust reader.
        let output = Command::new("git")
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
                &autocrlf,
                "-c",
                "pack.threads=1",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }
}

#[tokio::test]
async fn status_and_comparisons_follow_real_git_checkouts() {
    for mode in ["true", "false", "input"] {
        let (root, workspace, project) = workspace();
        let work = root.path().join("work");
        let git = git_with_crlf(&root, mode);
        git(&["init", "-q", "-b", "main"]);
        fs::create_dir(work.join("src")).unwrap();
        let path = "src/ferry";
        for name in [path, "kept"] {
            fs::write(work.join(name), "first\r\nboat one\r\nlast\r\n").unwrap();
        }
        git(&["add", "."]);
        git(&["commit", "-qm", "Start"]);
        // Force an actual checkout, rather than testing the bytes we just wrote.
        fs::remove_file(work.join(path)).unwrap();
        fs::remove_file(work.join("kept")).unwrap();
        git(&["restore", "."]);
        let ending = if mode == "input" {
            LineEnding::Lf
        } else {
            LineEnding::CrLf
        };
        let disk = fs::read_to_string(work.join(path)).unwrap();
        assert_eq!(disk.contains("\r\n"), ending == LineEnding::CrLf);
        assert_eq!(
            git(&["show", ":src/ferry"]).contains("\r\n"),
            mode == "false"
        );
        let id = &project.project_id;
        let compare = |comparison, name: Option<&str>| {
            workspace.diff(CompareProject {
                project_id: id.clone(),
                path: name.map(str::to_owned),
                comparison,
                allow_private: false,
            })
        };
        let folder_changed = async || {
            let root = workspace
                .list(ProjectPath {
                    project_id: id.clone(),
                    path: String::new(),
                })
                .await
                .unwrap();
            root.iter().find(|e| e.name == "src").unwrap().changed
        };
        assert_eq!(git(&["status", "--porcelain"]), "");
        let clean = workspace.repository(project.clone()).await.unwrap();
        assert!(
            !clean.partial && clean.changes.is_empty(),
            "{mode}: {clean:?}"
        );
        let checks = [
            (Comparison::Working, None),
            (Comparison::Unstaged, Some(path)),
        ];
        for (kind, name) in checks.clone() {
            let diff = compare(kind, name).await.unwrap();
            assert!(diff.files.is_empty() && !diff.partial);
        }
        assert_eq!(folder_changed().await, Some(false));

        let file = workspace
            .read(OpenFile {
                project_id: id.clone(),
                path: path.into(),
                allow_private: false,
            })
            .await
            .unwrap();
        let saved = workspace
            .save(SaveFile {
                project_id: id.clone(),
                path: path.into(),
                revision: file.revision,
                text: "first\nboat two\nlast\n".into(),
                keep_final_newline: false,
                allow_private: false,
            })
            .await
            .unwrap();
        let SaveOutcome::Saved(saved) = saved else {
            panic!("unexpected conflict")
        };
        assert_eq!(saved.text, disk.replace("one", "two"));
        assert_eq!(git(&["status", "--porcelain"]), " M src/ferry\n");
        let status = workspace.repository(project.clone()).await.unwrap();
        assert_eq!(status.changes.len(), 1);
        assert_eq!(status.changes[0].path, path);
        assert_eq!(status.changes[0].unstaged, Some(ChangeKind::Modified));
        assert_eq!(folder_changed().await, Some(true));
        for (kind, name) in checks {
            let diff = compare(kind, name).await.unwrap();
            assert!(!diff.partial && diff.files.len() == 1);
            let lines = &diff.files[0].hunks[0].lines;
            assert_eq!(lines.len(), 4);
            assert_eq!(lines[0].ending, ending);
            assert_eq!(
                (lines[1].text.as_str(), lines[2].text.as_str()),
                ("boat one", "boat two")
            );
            assert_eq!(lines[2].ending, ending);
            assert_eq!(lines[2].changed[0].start, 5);
        }
        for line in [1, 2, 3] {
            let page = workspace
                .history(ProjectHistory {
                    project_id: id.clone(),
                    path: Some(path.into()),
                    line: Some(line),
                    start: None,
                    allow_private: false,
                })
                .await
                .unwrap();
            assert_eq!(page.uncommitted, line == 2);
            assert_eq!(page.commits[0].line, Some(line));
        }
    }
}

#[tokio::test]
async fn real_ending_changes_are_not_checkout_conversion() {
    let (root, workspace, project) = workspace();
    let work = root.path().join("work");
    let git = git(&root);
    git(&["init", "-q", "-b", "main"]);
    fs::write(work.join("all"), "a\r\nb\r\n").unwrap();
    fs::write(work.join("mixed"), "a\r\nb\n").unwrap();
    fs::write(work.join("final"), "a\nb\nc\n").unwrap();
    fs::write(work.join("staged"), "a\nb\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "Start"]);
    fs::write(work.join("all"), "a\nb\n").unwrap();
    fs::write(work.join("mixed"), "a\r\nb\r\n").unwrap();
    fs::write(work.join("final"), "a\r\nb\r\nc").unwrap();
    fs::write(work.join("staged"), "a\r\nb\r\n").unwrap();
    git(&["add", "staged"]);
    assert_eq!(
        git(&["status", "--porcelain"]),
        " M all\n M final\n M mixed\nM  staged\n"
    );
    let status = workspace.repository(project.clone()).await.unwrap();
    assert!(!status.partial && status.changes.len() == 4);
    assert_eq!(status.changes[3].staged, Some(ChangeKind::Modified));
    assert_eq!(status.changes[3].unstaged, None);
    let compare = |comparison| {
        workspace.diff(CompareProject {
            project_id: project.project_id.clone(),
            path: None,
            comparison,
            allow_private: false,
        })
    };
    let working = compare(Comparison::Working).await.unwrap();
    assert!(!working.partial && working.files.len() == 4);
    for file in &working.files {
        if file.path == "final" {
            assert_eq!(file.kind, DiffKind::Modified);
            let lines = &file.hunks[0].lines;
            assert_eq!(lines.len(), 4);
            assert_eq!(lines[3].ending, LineEnding::None);
        } else {
            assert_eq!(file.kind, DiffKind::LineEndings);
            assert!(file.hunks.is_empty() && file.issue.is_none());
        }
    }
    // Comparisons of stored blobs are exact, even when the working copy would fold.
    let staged = compare(Comparison::Staged).await.unwrap();
    assert_eq!(staged.files.len(), 1);
    assert_eq!(staged.files[0].hunks[0].lines.len(), 4);
}

#[tokio::test]
async fn checkout_matching_recognizes_short_moves_but_never_folds_binary_data() {
    let (root, workspace, project) = workspace();
    let work = root.path().join("work");
    let git = git(&root);
    git(&["init", "-q", "-b", "main"]);
    fs::write(work.join("old"), "one\n").unwrap();
    fs::write(work.join("binary"), b"\0\n").unwrap();
    fs::write(work.join("invalid"), b"\xff\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "Start"]);
    fs::remove_file(work.join("old")).unwrap();
    fs::write(work.join("moved"), "one\r\n").unwrap();
    fs::write(work.join("binary"), b"\0\r\n").unwrap();
    fs::write(work.join("invalid"), b"\xff\r\n").unwrap();
    let status = workspace.repository(project.clone()).await.unwrap();
    assert_eq!(status.changes.len(), 4);
    let diff = workspace
        .diff(CompareProject {
            project_id: project.project_id,
            path: None,
            comparison: Comparison::Working,
            allow_private: false,
        })
        .await
        .unwrap();
    assert_eq!(diff.files.len(), 3);
    assert_eq!(diff.files[0].issue, Some(DiffIssue::Binary));
    assert_eq!(diff.files[1].issue, Some(DiffIssue::NotUtf8));
    assert_eq!(diff.files[2].old_path.as_deref(), Some("old"));
    assert_eq!(diff.files[2].kind, DiffKind::Renamed);
    assert!(diff.files[2].hunks.is_empty());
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

async fn search(
    workspace: &Workspace,
    project: &ProjectRef,
    kind: SearchKind,
    query: &str,
) -> SearchPage {
    let project_id = project.project_id.clone();
    let mut page = workspace
        .search(ProjectSearch {
            project_id: project_id.clone(),
            kind,
            query: query.into(),
            case_sensitive: false,
            include_ignored: false,
        })
        .await
        .unwrap();
    // On a busy computer a page can end before it has found anything.
    while let Some(cursor) = page.cursor {
        let more = workspace
            .search_more(SearchMore {
                project_id: project_id.clone(),
                cursor,
            })
            .await
            .unwrap();
        page.matches.extend(more.matches);
        page.partial |= more.partial;
        page.cursor = more.cursor;
    }
    page
}

#[tokio::test]
async fn oversized_ignore_files_do_not_hide_the_rest_of_the_checkout() {
    let (root, workspace, project) = workspace();
    let work = root.path().join("work");
    let git = git(&root);
    git(&["init", "-q", "-b", "main"]);
    fs::create_dir(work.join("src")).unwrap();
    let large = format!("*.rs\n#{}", "x".repeat(64 * 1024));
    fs::write(work.join(".gitignore"), &large).unwrap();
    fs::write(work.join("src/.gitignore"), &large).unwrap();
    fs::create_dir_all(work.join(".git/info")).unwrap();
    fs::write(work.join(".git/info/exclude"), "*.tmp\n").unwrap();
    fs::write(work.join("tracked"), "before").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "Start"]);
    fs::write(work.join("tracked"), "after").unwrap();
    fs::write(work.join("src/list.rs"), "a line").unwrap();
    fs::write(work.join("src/list.tmp"), "ignored").unwrap();

    let status = workspace.repository(project.clone()).await.unwrap();
    assert!(status.partial);
    assert_eq!(status.changes.len(), 2);
    assert_eq!(status.changes[0].path, "src/list.rs");
    assert_eq!(status.changes[1].unstaged, Some(ChangeKind::Modified));
    let diff = workspace
        .diff(CompareProject {
            project_id: project.project_id.clone(),
            path: None,
            comparison: Comparison::Working,
            allow_private: false,
        })
        .await
        .unwrap();
    assert!(diff.partial && !diff.reasons.is_empty());
    assert_eq!(diff.files.len(), 2);
    assert_eq!(diff.files[0].path, "src/list.rs");

    let page = search(&workspace, &project, SearchKind::Name, "list").await;
    assert!(page.partial);
    assert!(matches!(
        page.matches.as_slice(),
        [SearchHit::Name { path, .. }] if path == "src/list.rs"
    ));

    fs::write(work.join(".git/info/exclude"), large).unwrap();
    let status = workspace.repository(project).await.unwrap();
    assert!(status.partial && status.changes.iter().any(|c| c.path == "src/list.tmp"));
}

#[tokio::test]
async fn working_comparisons_report_files_git_was_told_to_leave_out() {
    let (root, workspace, project) = workspace();
    let work = root.path().join("work");
    let git = git(&root);
    git(&["init", "-q", "-b", "main"]);
    for name in ["local", "sparse", "visible"] {
        fs::write(work.join(name), "before").unwrap();
    }
    git(&["add", "."]);
    git(&["commit", "-qm", "Start"]);
    git(&["update-index", "--assume-unchanged", "local"]);
    git(&["update-index", "--skip-worktree", "sparse"]);
    fs::write(work.join("local"), "different").unwrap();
    fs::remove_file(work.join("sparse")).unwrap();
    assert_eq!(git(&["status", "--porcelain"]), "");
    let status = workspace.repository(project.clone()).await.unwrap();
    assert!(status.changes.is_empty());
    assert_eq!(status.skipped, 2);

    fs::write(work.join("visible"), "after").unwrap();
    let compare = |comparison, path: Option<&str>| {
        workspace.diff(CompareProject {
            project_id: project.project_id.clone(),
            path: path.map(str::to_owned),
            comparison,
            allow_private: false,
        })
    };
    for comparison in [Comparison::Working, Comparison::Unstaged] {
        let diff = compare(comparison.clone(), None).await.unwrap();
        assert_eq!(diff.skipped, 2);
        assert_eq!(diff.files.len(), 1);
        assert_eq!(diff.files[0].path, "visible");
        let one = compare(comparison, Some("local")).await.unwrap();
        assert_eq!(one.skipped, 1);
        assert!(one.files.is_empty());
    }
    let staged = compare(Comparison::Staged, None).await.unwrap();
    assert_eq!(staged.skipped, 0);
    git(&["update-index", "--no-assume-unchanged", "local"]);
    let status = workspace.repository(project).await.unwrap();
    assert_eq!(status.skipped, 1);
    assert_eq!(status.changes.len(), 2);
}

#[tokio::test]
async fn packed_trees_share_one_work_allowance_per_inspection() {
    let (root, workspace, project) = workspace();
    let work = root.path().join("work");
    let git = git(&root);
    git(&["init", "-q", "-b", "main"]);

    // Git can store either timetable as a delta of the other. Reuse both
    // trees, without creating thousands of files in the test checkout.
    let mut trees = Vec::new();
    for name in ["early-departures", "evening-departures", "last-crossing"] {
        fs::write(work.join(name), "Every hour\n").unwrap();
    }
    for time in ["09:00", "09:30, 10:00"] {
        fs::write(work.join("first-crossing"), time).unwrap();
        git(&["add", "."]);
        let tree = git(&["write-tree"]);
        trees.push(gix_hash::ObjectId::from_hex(tree.trim().as_bytes()).unwrap());
    }
    let mut routes = Vec::new();
    let count = 3_000;
    for n in 0..count {
        routes.extend_from_slice(format!("40000 route-{n:04}\0").as_bytes());
        routes.extend_from_slice(trees[n % 2].as_slice());
    }
    fs::write(root.path().join("routes"), routes).unwrap();
    let tree = git(&["hash-object", "-wt", "tree", "../routes"]);
    let commit = git(&["commit-tree", tree.trim(), "-m", "Routes"]);
    git(&["update-ref", "HEAD", commit.trim()]);
    git(&["repack", "-adq"]);
    git(&["prune-packed", "-q"]);
    let start = std::time::Instant::now();
    let status = workspace.repository(project.clone()).await.unwrap();
    let took = start.elapsed();
    let diff = workspace
        .diff(CompareProject {
            project_id: project.project_id.clone(),
            path: None,
            comparison: Comparison::Working,
            allow_private: false,
        })
        .await
        .unwrap();
    eprintln!(
        "packed routes: status {took:?}, comparison {:?}",
        start.elapsed() - took
    );
    assert!(status.partial && status.changes.is_empty());
    assert_eq!(status.branch.as_deref(), Some("main"));
    assert_eq!(status.commits[0].subject, "Routes");
    assert!(diff.partial && diff.files.is_empty());
    assert_eq!(diff.reasons, [DiffIssue::ScanLimit]);

    // The same checkout fits without the repeated delta work. Only now
    // can we truthfully report the staged replacement of all the routes.
    git(&["repack", "-adqf", "--window=0"]);
    let status = workspace.repository(project).await.unwrap();
    assert!(!status.partial);
    assert_eq!(status.changes.len(), count * 4 + 4);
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
    let page = search(&workspace, &project, SearchKind::Text, "sample").await;
    assert!(matches!(
        page.matches.as_slice(),
        [SearchHit::Text { path, .. }] if path == "visible.rs"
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
