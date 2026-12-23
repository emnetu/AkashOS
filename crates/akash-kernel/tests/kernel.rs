use std::{
    fs,
    path::{Path, PathBuf},
    thread,
};

use akash_kernel::{Kernel, KernelError, LinuxKernel, MemoryKernel};

/// A folder of its own per test, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&path);
        Self(path)
    }

    fn start(&self) -> LinuxKernel {
        LinuxKernel::new(self.0.join("volumes"), self.0.join("keys"), "127.0.0.1:0").unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Every kernel must keep the promises written on `Volume`.
fn keeps_the_volume_promises(kernel: &dyn Kernel) {
    let volume = kernel.volume("store").unwrap();
    assert!(volume.is_empty().unwrap());
    volume.set_len(8).unwrap();
    volume.write_at(6, b"moth").unwrap();
    assert_eq!(volume.len().unwrap(), 10);

    let mut all = [0xff; 10];
    volume.read_at(0, &mut all).unwrap();
    assert_eq!(&all, b"\0\0\0\0\0\0moth");
    let mut beyond = [0; 4];
    assert!(volume.read_at(8, &mut beyond).is_err());
    volume.sync().unwrap();

    assert!(matches!(
        kernel.volume("store"),
        Err(KernelError::VolumeBusy(name)) if name == "store"
    ));
    drop(volume);
    let again = kernel.volume("store").unwrap();
    again.read_at(0, &mut all).unwrap();
    assert_eq!(&all, b"\0\0\0\0\0\0moth");

    for name in ["", "../store", "a/b", "a\\b", "c:", "store.akv"] {
        assert!(matches!(
            kernel.volume(name),
            Err(KernelError::VolumeName(_))
        ));
    }
}

#[test]
fn volumes_on_a_real_system() {
    let folder = Folder::new("volumes");
    keeps_the_volume_promises(&folder.start());
}

#[test]
fn a_volume_knows_the_room_around_it() {
    let folder = Folder::new("room");
    let volume = folder.start().volume("store").unwrap();
    let before = volume.room().unwrap();
    assert!((1..=before.size).contains(&before.free), "{before:?}");

    let data: Vec<_> = (0u32..8 << 20).map(|at| (at ^ (at >> 9)) as u8).collect();
    volume.write_at(0, &data).unwrap();
    volume.sync().unwrap();
    let after = volume.room().unwrap();
    println!("{before:?}\n{after:?}");
    assert_eq!(after.size, before.size);
    let grown = after.taken - before.taken;
    assert!((8 << 20..16 << 20).contains(&grown), "{grown}");

    // What was never written takes nothing.
    volume.set_len(1 << 30).unwrap();
    if cfg!(target_os = "linux") {
        assert_eq!(volume.room().unwrap().taken, after.taken);
    }
}

#[cfg(unix)]
#[test]
fn other_users_can_read_neither_volumes_nor_keys() {
    use std::os::unix::fs::PermissionsExt;

    let folder = Folder::new("rights");
    let kernel = folder.start();
    kernel.volume("store").unwrap();
    kernel.sealing_key().unwrap();
    for (name, rights) in [
        ("volumes", 0o700),
        ("volumes/store.akv", 0o600),
        ("keys", 0o700),
        ("keys/seal.key", 0o600),
    ] {
        let found = fs::metadata(folder.0.join(name)).unwrap().permissions();
        assert_eq!(found.mode() & 0o777, rights, "{name}");
    }
}

#[test]
fn volumes_in_memory() {
    keeps_the_volume_promises(&MemoryKernel::new(0).unwrap());
}

#[test]
fn a_power_cut_keeps_what_was_synced_and_may_lose_the_rest() {
    let kernel = MemoryKernel::new(0).unwrap();
    let volume = kernel.volume("store").unwrap();
    volume.write_at(0, b"kept").unwrap();
    volume.sync().unwrap();
    volume.write_at(4, b"gone").unwrap();

    let lengths: Vec<u64> = (0..16)
        .map(|luck| {
            let after = kernel.after_power_cut(luck);
            let volume = after.volume("store").unwrap();
            let mut kept = [0; 4];
            volume.read_at(0, &mut kept).unwrap();
            assert_eq!(&kept, b"kept");
            volume.len().unwrap()
        })
        .collect();
    assert!(lengths.contains(&4) && lengths.contains(&8));
}

#[test]
fn everyone_starting_at_once_gets_the_same_sealing_key() {
    let folder = Folder::new("shared-key");
    let keys: Vec<_> = thread::scope(|scope| {
        let starters: Vec<_> = (0..8)
            .map(|_| scope.spawn(|| folder.start().sealing_key().unwrap()))
            .collect();
        starters.into_iter().map(|s| s.join().unwrap()).collect()
    });
    let after_restart = folder.start().sealing_key().unwrap();
    assert!(keys.iter().all(|key| *key == after_restart));
    assert_ne!(after_restart, [0; 32]);

    let files = fs::read_dir(folder.0.join("keys")).unwrap().count();
    assert_eq!(files, 1, "no drafts are left behind");
}

#[test]
fn a_damaged_sealing_key_is_refused_and_left_alone() {
    let folder = Folder::new("damaged-key");
    let kernel = folder.start();
    let path = folder.0.join("keys").join("seal.key");
    fs::write(&path, b"too short").unwrap();
    assert!(kernel.sealing_key().is_err());
    assert_eq!(fs::read(&path).unwrap(), b"too short");
}

#[test]
fn a_surface_folder_never_gives_out_what_is_next_to_it() {
    let folder = Folder::new("surface");
    let (dist, secret) = (folder.0.join("dist"), folder.0.join("secret.txt"));
    fs::create_dir_all(dist.join("snippets")).unwrap();
    fs::write(dist.join("snippets/a.js"), "a").unwrap();
    fs::write(&secret, "private").unwrap();
    let kernel = folder.start().with_surface(dist);
    let script = kernel.surface_file("snippets/a.js");
    assert_eq!(script.as_deref(), Some(&b"a"[..]));
    for name in [
        "../secret.txt",
        "snippets/../../secret.txt",
        "/../secret.txt",
        secret.to_str().unwrap(),
    ] {
        assert_eq!(kernel.surface_file(name), None, "{name}");
    }
}

#[test]
fn a_taken_address_is_named_in_the_error() {
    let folder = Folder::new("address");
    let first = folder.start().surface_listener().unwrap();
    let address = first.local_addr().unwrap().to_string();
    let second = LinuxKernel::new(
        folder.0.join("volumes"),
        folder.0.join("keys"),
        address.clone(),
    )
    .unwrap();
    let error = second.surface_listener().unwrap_err().to_string();
    assert!(error.contains(&address), "{error}");
}
