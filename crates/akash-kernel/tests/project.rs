use std::{fs, io::ErrorKind, path::Path, sync::Arc};

use akash_kernel::{Kernel, LinuxKernel, Project};

fn kernel(root: &Path, address: &str) -> LinuxKernel {
    LinuxKernel::new(root.join("data"), root.join("keys"), address).unwrap()
}

fn project(root: &Path) -> Arc<dyn Project> {
    fs::create_dir(root.join("work")).unwrap();
    kernel(root, "127.0.0.1:0")
        .with_project(root.join("work"))
        .unwrap()
        .projects()[0]
        .clone()
}

#[test]
fn the_grant_is_explicit_local_and_separate_from_private_state() {
    let tmp = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = tmp.path();
    let start = || kernel(root, "[::1]:7777");
    assert!(start().projects().is_empty());
    fs::create_dir(root.join("keys").join("child")).unwrap();
    for bad in [
        root.to_owned(),
        root.join("keys/child"),
        root.join("data"),
        ".".into(),
    ] {
        assert!(start().with_project(bad).is_err());
    }
    let grant = project(root);
    assert!(grant.require_separate(&root.join("work")).is_err());
    fs::create_dir(root.join("other")).unwrap();
    let grants = start()
        .with_project(root.join("work"))
        .unwrap()
        .with_project(root.join("other"))
        .unwrap();
    assert_eq!(grants.projects().len(), 2);
    assert!(grants.with_project(root.join("other")).is_err());
}

#[test]
fn only_project_files_can_be_read_or_replaced() {
    let tmp = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = tmp.path();
    let grant = project(root);
    let dir = root.join("work");
    fs::create_dir(dir.join("src")).unwrap();
    fs::create_dir(dir.join(".git")).unwrap();
    fs::write(dir.join(".git/config"), "private").unwrap();
    fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main").unwrap();
    fs::write(root.join("other"), "outside").unwrap();
    fs::hard_link(root.join("other"), dir.join("alias")).unwrap();
    fs::write(dir.join("src/run.rs"), "hello").unwrap();
    fs::write(dir.join("src/wrong\u{202e}txt"), "outside").unwrap();
    for bad in [
        "../other",
        "src/../../other",
        "/other",
        "src\\run.rs",
        "C:other",
        "src/./run.rs",
        "src//run.rs",
        "src/run.rs:stream",
        "src/run.rs.",
        "src/wrong\u{202e}txt",
        "alias",
        ".git/config",
        ".git/HEAD",
        "NUL",
        "src/..",
        "git~1/config",
    ] {
        assert!(grant.read(bad, 100).is_err(), "{bad}");
        assert!(grant.replace(bad, b"outside", b"changed").is_err(), "{bad}");
    }
    assert_eq!(fs::read(root.join("other")).unwrap(), b"outside");
    assert!(grant.git_file("config", 16).is_err());
    assert!(grant.git_file("refs/heads/../../config", 16).is_err());
    assert_eq!(
        grant.git_file("HEAD", 100).unwrap(),
        b"ref: refs/heads/main"
    );
    let listed = grant.list("src").unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "run.rs");
    assert_eq!(grant.read("src/run.rs", 5).unwrap(), b"hello");
    assert_eq!(
        grant.read("src/run.rs", 4).unwrap_err().kind(),
        ErrorKind::FileTooLarge
    );
    grant.replace("src/run.rs", b"hello", b"new").unwrap();
    assert_eq!(
        grant
            .replace("src/run.rs", b"hello", b"lost")
            .unwrap_err()
            .kind(),
        ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(dir.join("src/run.rs")).unwrap(), b"new");
    assert_eq!(fs::read_dir(dir.join("src")).unwrap().count(), 2);
}

#[test]
fn directory_and_file_links_are_not_grants() {
    let tmp = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = tmp.path();
    let grant = project(root);
    let dir = root.join("work");
    let private = root.join("keys");
    fs::write(private.join("other"), "outside").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(&private, dir.join("alias")).unwrap();
        symlink(private.join("other"), dir.join("file")).unwrap();
    }
    #[cfg(windows)]
    {
        // A junction, unlike a symlink, needs no special Windows privilege.
        junction::create(&private, dir.join("alias")).unwrap();
        fs::hard_link(private.join("other"), dir.join("file")).unwrap();
    }
    assert!(grant.list("alias").is_err());
    for path in ["alias/other", "file"] {
        assert!(grant.read(path, 100).is_err());
        assert!(grant.replace(path, b"outside", b"changed").is_err());
    }
    assert_eq!(fs::read(private.join("other")).unwrap(), b"outside");
}
