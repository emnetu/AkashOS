//! What the checkpoints of a project take of a drive, and what they leave to others.
//!
//! What their file took once doesn't come back when something in it goes. So on a drive that
//! is nearly full they have to do with what the file takes already.

use akash_kernel::Room;

/// How much room all of them may take together: `limit`, or less when the drive is short.
/// `room` is `None` where nobody can tell.
pub(crate) fn budget(limit: u64, room: Option<Room>) -> u64 {
    let Some(room) = room else {
        return limit;
    };
    let others = (room.size / 20 * 3).min(4_000_000_000);
    let ours = room.taken / 4 * 3 + room.free.saturating_sub(others);
    let little = (room.size / 100).min(100_000_000);
    limit.min(ours.max(little))
}

/// What everybody else always finds free, unless they took it themselves.
pub(crate) fn last(room: Room) -> u64 {
    (room.size / 20).min(1_000_000_000)
}

/// How much a save may add when the pieces take `used`. Where others took the last room, a
/// small project still gets a tenth of what is free.
pub(crate) fn may_add(room: Option<Room>, used: u64) -> u64 {
    let Some(room) = room else {
        return u64::MAX;
    };
    let new = room.free.saturating_sub(last(room)).max(room.free / 10);
    // Of the gaps in the file, many are too small for what comes. And `used` is an estimate
    // that can be a few percent too low.
    new + room.taken.saturating_sub(used / 20 * 21) / 2
}

/// For a sentence, in the units in which drives are sold.
pub(crate) fn rough(bytes: u64) -> String {
    let bytes = bytes as f64;
    if bytes < 999.5e6 {
        format!("{} MB", (bytes / 1e6).round().max(1.0))
    } else {
        format!("{} GB", (bytes / 1e8).round() / 10.0)
    }
}
