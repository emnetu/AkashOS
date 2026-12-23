use std::{fs, process::Command, sync::Arc};

use akash_kernel::LinuxKernel;
use akash_live::{Error, Workspace};
use akash_proto::{ChangeKind, ProjectRef};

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

#[tokio::test]
async fn a_real_checkout_before_and_after_packing() {
    let (root, workspace, project) = workspace();
    let status = || workspace.repository(project.clone());
    let work = root.path().join("work");
    let git = |args: &[&str]| {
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
    };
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
    assert!(workspace.repository(project.clone()).await.is_err());
    let git = root.path().join("work").join(".git");
    fs::remove_file(&git).unwrap();
    fs::create_dir(&git).unwrap();
    fs::write(git.join("HEAD"), "ref: refs/heads/../../config\n").unwrap();
    assert!(matches!(
        workspace.repository(project).await,
        Err(Error::Denied)
    ));
}
