use std::{fs, io::ErrorKind, path::Path, sync::Arc};

use akash_kernel::{Kernel, LinuxKernel, Project, private_project_path};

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
    let all = grant.browse("src").unwrap();
    assert_eq!(all.len(), 2);
    assert!(all[1].blocked);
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
fn a_hard_link_does_not_turn_arbitrary_bytes_into_a_git_object() {
    let tmp = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = tmp.path();
    let grant = project(root);
    let git = root.join("work").join(".git");
    let outside = root.join("outside");
    fs::write(&outside, "ordinary bytes").unwrap();
    for path in [
        "HEAD".to_owned(),
        "index".into(),
        "refs/heads/trunk".into(),
        format!("objects/ab/{}", "1".repeat(38)),
        format!("objects/pack/pack-{}.idx", "2".repeat(40)),
        format!("objects/pack/pack-{}.pack", "2".repeat(40)),
    ] {
        let name = git.join(&path);
        fs::create_dir_all(name.parent().unwrap()).unwrap();
        fs::hard_link(&outside, name).unwrap();
        assert_eq!(
            grant.git_file(&path, 128).unwrap_err().kind(),
            ErrorKind::PermissionDenied
        );
    }
}

#[test]
fn a_shared_loose_object_must_match_both_its_name_and_its_entire_stream() {
    use std::io::Write;
    let tmp = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = tmp.path();
    let grant = project(root);
    let git = root.join("work").join(".git");
    let object = "objects/b6/fc4c620b67d95f953a5c1c1230aaab5db5a1b0";
    let wrong = "objects/b6/fc4c620b67d95f953a5c1c1230aaab5db5a1b1";
    let outside = root.join("shared");
    let mut stream = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    stream.write_all(b"blob 5\0hello").unwrap();
    let mut bytes = stream.finish().unwrap();
    fs::write(&outside, &bytes).unwrap();
    fs::create_dir_all(git.join(object).parent().unwrap()).unwrap();
    fs::hard_link(&outside, git.join(object)).unwrap();
    fs::hard_link(&outside, git.join(wrong)).unwrap();
    assert_eq!(grant.git_file(object, 256).unwrap(), bytes);
    assert!(grant.git_file(wrong, 256).is_err());
    bytes.extend_from_slice(b"trailing bytes");
    fs::write(outside, bytes).unwrap();
    assert!(grant.git_file(object, 256).is_err());
}

#[test]
fn dotfiles_are_visible_and_only_the_editor_can_opt_into_private_bytes() {
    let tmp = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let grant = project(tmp.path());
    let dir = tmp.path().join("work");
    for name in [".github", ".git", ".ssh"] {
        fs::create_dir(dir.join(name)).unwrap();
    }
    for name in [
        ".env.example",
        ".eslintrc.json",
        ".ssh/config",
        ".git/HEAD",
        "tokens.css",
        "auth-tokens.css",
        "tokens.json",
        ".tokens.css",
    ] {
        fs::write(dir.join(name), "example").unwrap();
    }
    let names = grant.browse("").unwrap();
    assert_eq!(names.len(), 9);
    assert!(names.iter().any(|e| e.name == ".git" && e.blocked));
    assert!(names.iter().any(|e| e.name == ".env.example" && e.private));
    assert!(grant.browse(".ssh").unwrap()[0].private);
    assert_eq!(grant.list("").unwrap().len(), 3);
    assert!(grant.browse(".git").is_err());
    assert!(grant.read_private(".git/HEAD", 10).is_err());
    assert_eq!(grant.read(".eslintrc.json", 10).unwrap(), b"example");
    assert_eq!(grant.read("tokens.css", 10).unwrap(), b"example");
    for name in [
        ".env.example",
        ".ssh/config",
        "auth-tokens.css",
        "tokens.json",
        ".tokens.css",
    ] {
        assert!(grant.read(name, 10).is_err());
        assert_eq!(grant.read_private(name, 10).unwrap(), b"example");
    }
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
    let entries = grant.browse("").unwrap();
    assert!(entries.iter().all(|e| e.blocked && e.link));
    for path in ["alias/other", "file"] {
        assert!(grant.read(path, 100).is_err());
        assert!(grant.read_private(path, 100).is_err());
        assert!(grant.replace(path, b"outside", b"changed").is_err());
    }
    assert_eq!(fs::read(private.join("other")).unwrap(), b"outside");
}

#[test]
fn what_probably_holds_a_sign_in_or_a_key_is_private_and_ordinary_code_is_not() {
    for path in [
        ".env",
        ".envrc",
        "config/.env.local",
        "prod.env",
        "API-Key.txt",
        "private_key.txt",
        "ops/service-account-prod.json",
        "a/.ssh/config",
        ".aws/config",
        "home/_netrc",
        ".pgpass",
        ".my.cnf",
        ".boto",
        "certs/server.pem",
        "certs/AuthKey.p8",
        "android/release.keystore",
        "office.ovpn",
        "deploy/prod.tfstate",
        "deploy/prod.tfstate.backup",
        "deploy/PROD.tfvars",
        "deploy/prod.tfvars.json",
    ] {
        assert!(private_project_path(path), "{path}");
    }
    for path in [
        "src/main.rs",
        "src/keyboard.rs",
        "docs/environment.md",
        "design/tokens.css",
        "deploy/main.tf",
        "boto/session.py",
    ] {
        assert!(!private_project_path(path), "{path}");
    }
}

#[test]
fn a_new_file_replaces_nothing_and_only_known_contents_are_removed() {
    let tmp = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = tmp.path();
    let grant = project(root);
    let dir = root.join("work");
    let outside = root.join("keys");
    fs::write(outside.join("other"), "outside").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, dir.join("alias")).unwrap();
    #[cfg(windows)]
    junction::create(&outside, dir.join("alias")).unwrap();
    let kept = fs::read_dir(&outside).unwrap().count();

    grant.create("new/deep/run.sh", b"one", true).unwrap();
    assert_eq!(fs::read(dir.join("new/deep/run.sh")).unwrap(), b"one");
    #[cfg(unix)]
    assert_eq!(
        grant.read_tracked("new/deep/run.sh", 10).unwrap().1,
        Some(true)
    );
    assert_eq!(
        grant
            .create("new/deep/run.sh", b"two", false)
            .unwrap_err()
            .kind(),
        ErrorKind::AlreadyExists
    );
    for bad in [
        "new/deep",
        "alias",
        "alias/new",
        "new/deep/run.sh/below",
        "../new",
        ".git/hooks/pre-commit",
        ".env",
        "new/NUL",
    ] {
        assert!(grant.create(bad, b"two", false).is_err(), "{bad}");
    }

    assert_eq!(
        grant.remove("new/deep/run.sh", b"on").unwrap_err().kind(),
        ErrorKind::AlreadyExists
    );
    for bad in ["alias/other", "alias", "new", "../keys/other"] {
        assert!(grant.remove(bad, b"outside").is_err(), "{bad}");
        assert!(grant.remove_folder(bad).is_err(), "{bad}");
    }
    assert_eq!(fs::read(dir.join("new/deep/run.sh")).unwrap(), b"one");
    grant.remove("new/deep/run.sh", b"one").unwrap();
    grant.remove_folder("new/deep").unwrap();
    grant.remove_folder("new").unwrap();
    assert!(!dir.join("new").exists());

    assert!(dir.join("alias").exists());
    assert_eq!(fs::read(outside.join("other")).unwrap(), b"outside");
    assert_eq!(fs::read_dir(&outside).unwrap().count(), kept);
}

#[test]
fn a_folder_removal_rechecks_every_name_and_file_before_removing_anything() {
    let tmp = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let grant = project(tmp.path());
    let edit = grant.editor(false);
    grant.create("src/a", b"first", false).unwrap();
    grant.create("src/z/b", b"other", false).unwrap();
    let src = tmp.path().join("work").join("src");
    let plan = edit.plan_folder_removal("src").unwrap();
    fs::write(src.join("z/b"), b"newer").unwrap();
    assert_eq!(plan.remove().unwrap_err().kind(), ErrorKind::AlreadyExists);
    assert_eq!(grant.read("src/a", 10).unwrap(), b"first");
    assert_eq!(grant.read("src/z/b", 10).unwrap(), b"newer");

    let plan = edit.plan_folder_removal("src").unwrap();
    fs::create_dir(src.join("new")).unwrap();
    assert_eq!(plan.remove().unwrap_err().kind(), ErrorKind::AlreadyExists);
    assert!(src.join("new").is_dir());
    assert!(src.join("a").is_file());

    let outside = tmp.path().join("other");
    fs::write(&outside, "outside").unwrap();
    fs::hard_link(&outside, src.join("alias")).unwrap();
    assert!(grant.editor(true).plan_folder_removal("src").is_err());
    fs::remove_file(src.join("alias")).unwrap();
    fs::create_dir(src.join(".git")).unwrap();
    assert!(grant.editor(true).plan_folder_removal("src").is_err());
    fs::remove_dir(src.join(".git")).unwrap();
    fs::File::create(src.join("large"))
        .unwrap()
        .set_len((16 << 20) + 1)
        .unwrap();
    assert!(matches!(
        edit.plan_folder_removal("src"),
        Err(e) if e.kind() == ErrorKind::FileTooLarge
    ));
    assert_eq!(fs::read(outside).unwrap(), b"outside");
    assert!(edit.plan_folder_removal("").is_err());
}

#[test]
fn moves_never_replace_another_entry_or_change_which_bytes_are_private() {
    let tmp = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let grant = project(tmp.path());
    let edit = grant.editor(false);
    edit.create_folder("src").unwrap();
    grant.create("old", b"hello", true).unwrap();
    grant.create("src/kept", b"untouched", false).unwrap();
    for dest in ["src/kept", "src", ".git", ".env", "../new"] {
        assert!(edit.rename("old", dest, Some(b"hello")).is_err());
    }
    assert!(edit.rename("old", "src/new", Some(b"stale")).is_err());
    assert!(edit.rename("old", "src/new", None).is_err());
    edit.rename("old", "src/new", Some(b"hello")).unwrap();
    assert!(grant.read("old", 10).is_err());
    assert!(edit.remove_folder("src").is_err());
    edit.create_folder("existing").unwrap();
    assert!(edit.rename("src", "existing", None).is_err());
    edit.rename("src", "dest", None).unwrap();
    assert_eq!(grant.read("dest/kept", 10).unwrap(), b"untouched");
    assert_eq!(grant.read("dest/new", 10).unwrap(), b"hello");
    grant.replace("dest/new", b"hello", b"saved").unwrap();
    #[cfg(unix)]
    assert_eq!(grant.read_tracked("dest/new", 10).unwrap().1, Some(true));
    grant
        .editor(true)
        .create(".env.example", b"sample", false)
        .unwrap();
    assert!(grant.replace(".env.example", b"sample", b"wrong").is_err());
    grant
        .editor(true)
        .replace(".env.example", b"sample", b"demo")
        .unwrap();
    assert_eq!(grant.read_private(".env.example", 10).unwrap(), b"demo");
}
