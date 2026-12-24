//! Where a program lies that the person has installed.

use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::Project;

/// Every place that counts, in order. A program can be installed while AkashOS runs, so nobody
/// has looked there yet.
///
/// `only` is a place somebody has named. It is the only one then, and empty means none.
pub(crate) fn places(
    name: &str,
    only: Option<OsString>,
    read: impl Fn(&str) -> Option<OsString>,
) -> Vec<PathBuf> {
    if let Some(only) = only {
        return vec![only.into()];
    }
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let path = read("PATH").unwrap_or_default();
    let mut folders: Vec<_> = std::env::split_paths(&path).collect();
    // An installation changes `PATH` only for programs that start later. And what a desktop
    // starts often gets a shorter one.
    if cfg!(windows) {
        folders.extend(read("ProgramFiles").map(|all| Path::new(&all).join("GitHub CLI")));
    } else {
        folders.extend(["/usr/local/bin", "/opt/homebrew/bin"].map(PathBuf::from));
    }
    folders.into_iter().map(|at| at.join(&file)).collect()
}

/// The first of them that is there. None in a project: an agent could have put it there.
pub(crate) fn first(places: &[PathBuf], projects: &[Arc<dyn Project>]) -> Option<PathBuf> {
    let trusted = |place: &&PathBuf| {
        place.is_absolute()
            && fs::metadata(place).is_ok_and(|file| file.is_file() && runs(&file))
            && projects.iter().all(|p| p.require_separate(place).is_ok())
    };
    // As it was found, not where a link leads: some programs do what their name says.
    places.iter().find(trusted).cloned()
}

#[cfg(unix)]
fn runs(file: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    file.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn runs(_: &fs::Metadata) -> bool {
    true
}
