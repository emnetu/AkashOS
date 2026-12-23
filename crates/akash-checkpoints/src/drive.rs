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
