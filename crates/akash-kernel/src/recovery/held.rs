//! What another program has open for a moment.

use std::{
    io::{self, ErrorKind},
    sync::atomic::Ordering::Relaxed,
    thread::sleep,
    time::Duration,
};

use cap_std::fs::Dir;

use super::RecoveryFolder;

/// For one change, in ms.
const LONGEST: i64 = 1_000;
/// For everything that fails in the end, from one [`super::ProjectRecovery::root`] to the next.
const ALTOGETHER: i64 = 2_000;

/// Where nobody is kept from changing what somebody else has open, there's nothing to wait for.
pub(super) fn patience(dir: &Dir) -> i64 {
    #[cfg(target_os = "linux")]
    if dir
        .open(".")
        .is_ok_and(|all| super::unchanged::is_known(&all))
    {
        return 0;
    }
    let _ = dir;
    ALTOGETHER
}

impl RecoveryFolder<'_> {
    /// On Windows, a scanner, Git or AkashOS itself can keep others from replacing or removing
    /// something as long as they read it. So can they in a Windows folder that a container shares.
    pub(super) fn patiently<T>(&self, mut change: impl FnMut() -> io::Result<T>) -> io::Result<T> {
        let patience = &self.recovery.patience;
        let (mut waited, mut pause) = (0, 1);
        loop {
            let done = change();
            let longest = LONGEST.min(patience.load(Relaxed));
            if waited >= longest || !done.as_ref().is_err_and(is_held) {
                if done.is_err() {
                    patience.fetch_sub(waited, Relaxed);
                }
                return done;
            }
            sleep(Duration::from_millis(pause));
            waited += pause as i64;
            pause = (pause * 2).min(100);
        }
    }
}

fn is_held(error: &io::Error) -> bool {
    // Where a file that was removed stays in its folder until everybody has closed it, the
    // folder isn't empty.
    use ErrorKind::{DirectoryNotEmpty, PermissionDenied, ResourceBusy};
    let sharing = cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33));
    sharing
        || matches!(
            error.kind(),
            DirectoryNotEmpty | PermissionDenied | ResourceBusy
        )
}
