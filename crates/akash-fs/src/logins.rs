//! Logins, which have to be gone once they are changed or removed.
//!
//! `redb` writes a change to a new place and leaves the old bytes where they were. Here
//! the old place is overwritten as part of the change.

use std::{
    collections::BTreeMap,
    sync::{Mutex, PoisonError, RwLock},
};

use akash_kernel::Volume;
use sha2::{Digest, Sha256};

use crate::Result;

/// By key, and sealed by whoever saved them.
type Kept = BTreeMap<String, Vec<u8>>;

const BLOCK: usize = 4096;

/// The volume has two sides. A change writes all logins to the side that is blank, and
/// counts once that is on the disk. Then the other side is blanked. Whatever moment the
/// power fails at, one side is whole, and the next start finishes the blanking.
pub(crate) struct Logins {
    volume: Box<dyn Volume>,
    kept: RwLock<Kept>,
    /// Counts the changes. An odd one is on side 1. Held for a whole change.
    turn: Mutex<u64>,
}

impl Logins {
    pub fn open(volume: Box<dyn Volume>) -> Result<Self> {
        let sides = [read_side(&*volume, 0)?, read_side(&*volume, 1)?];
        let blank = |side: &[u8]| side.iter().all(|byte| *byte == 0);
        let newest = sides
            .iter()
            .filter_map(|side| decode(side))
            .max_by_key(|(turn, _)| *turn);
        if let Some((turn, _)) = &newest {
            let other = (turn + 1) % 2;
            if !blank(&sides[other as usize]) {
                write_side(&*volume, other, vec![])?;
            }
        } else if !sides.iter().all(|side| blank(side)) {
            // The next change overwrites all of it.
            tracing::error!("cannot read the saved logins, so providers must be connected again");
        }
        let (turn, kept) = newest.unwrap_or_default();
        Ok(Self {
            volume,
            kept: RwLock::new(kept),
            turn: Mutex::new(turn),
        })
    }

    /// Never waits for a change to reach the disk.
    pub fn read<T>(&self, look: impl FnOnce(&Kept) -> T) -> T {
        look(&self.kept.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// Afterwards the new logins are on the disk and what was there before is not. An
    /// error can mean that the change counts but the rest is still to be blanked, so it
    /// is written out even when nothing seems to differ.
    pub fn change<T>(&self, work: impl FnOnce(&mut Kept) -> T) -> Result<T> {
        let mut turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        let mut kept = self.read(Kept::clone);
        let done = work(&mut kept);
        let next = *turn + 1;
        write_side(&*self.volume, next % 2, encode(next, &kept))?;
        *turn = next;
        write_side(&*self.volume, (next + 1) % 2, vec![])?;
        *self.kept.write().unwrap_or_else(PoisonError::into_inner) = kept;
        Ok(done)
    }
}

/// A checksum, then what it is for: the turn, and each login as its key and its value.
fn encode(turn: u64, kept: &Kept) -> Vec<u8> {
    let mut content = turn.to_le_bytes().to_vec();
    for (key, value) in kept {
        put_part(&mut content, key.as_bytes());
        put_part(&mut content, value);
    }
    let mut side = Sha256::digest(&content).to_vec();
    put_part(&mut side, &content);
    side
}

fn decode(side: &[u8]) -> Option<(u64, Kept)> {
    let (checksum, mut rest) = side.split_first_chunk::<32>()?;
    let content = take_part(&mut rest)?;
    if Sha256::digest(content).as_slice() != checksum {
        return None;
    }
    let (turn, mut rest) = content.split_first_chunk()?;
    let mut kept = Kept::new();
    while !rest.is_empty() {
        let key = str::from_utf8(take_part(&mut rest)?).ok()?;
        kept.insert(key.into(), take_part(&mut rest)?.into());
    }
    Some((u64::from_le_bytes(*turn), kept))
}

fn put_part(bytes: &mut Vec<u8>, part: &[u8]) {
    bytes.extend((part.len() as u64).to_le_bytes());
    bytes.extend(part);
}

fn take_part<'a>(bytes: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (len, rest) = bytes.split_first_chunk()?;
    let len = usize::try_from(u64::from_le_bytes(*len)).ok()?;
    let (part, rest) = rest.split_at_checked(len)?;
    *bytes = rest;
    Some(part)
}

/// The blocks of the two sides alternate, so that both can grow.
fn place(side: u64, block: usize) -> u64 {
    (2 * block as u64 + side) * BLOCK as u64
}

fn blocks(volume: &dyn Volume) -> Result<usize> {
    Ok(volume.len()?.div_ceil(2 * BLOCK as u64) as usize)
}

fn read_side(volume: &dyn Volume, side: u64) -> Result<Vec<u8>> {
    let len = volume.len()?;
    let mut content = vec![0; blocks(volume)? * BLOCK];
    for (n, block) in content.chunks_mut(BLOCK).enumerate() {
        let at = place(side, n);
        let there = len.saturating_sub(at).min(BLOCK as u64) as usize;
        if there > 0 {
            volume.read_at(at, &mut block[..there])?;
        }
    }
    Ok(content)
}

/// Overwrites the whole side, wherever `content` ends, and returns once it is on the disk.
fn write_side(volume: &dyn Volume, side: u64, mut content: Vec<u8>) -> Result<()> {
    let blocks = blocks(volume)?.max(content.len().div_ceil(BLOCK));
    content.resize(blocks * BLOCK, 0);
    for (n, block) in content.chunks(BLOCK).enumerate() {
        volume.write_at(place(side, n), block)?;
    }
    Ok(volume.sync()?)
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeSet,
        io,
        sync::{
            Arc,
            atomic::{AtomicI64, AtomicU64, Ordering},
        },
    };

    use akash_kernel::{Kernel, MemoryKernel};

    use super::*;
    use crate::testing::{Watched, login, logins_in, on_the_disk};

    fn numbers(kept: &Kept) -> BTreeSet<u32> {
        kept.values().flat_map(|login| logins_in(login)).collect()
    }

    /// Cuts the power before every step of every change and looks at what comes back.
    #[test]
    fn changed_logins_leave_no_trace_whenever_the_power_fails() {
        let kernel = Arc::new(MemoryKernel::new(0).unwrap());
        let cuts = Arc::new(AtomicU64::new(0));
        let before_and_after = Arc::new(Mutex::new([Kept::new(), Kept::new()]));
        let volume = Watched {
            volume: kernel.volume("logins").unwrap(),
            before: Arc::new({
                let (kernel, cuts) = (kernel.clone(), cuts.clone());
                let before_and_after = before_and_after.clone();
                move |_| {
                    let after = kernel.after_power_cut(cuts.fetch_add(1, Ordering::Relaxed));
                    let logins = Logins::open(after.volume("logins").unwrap()).unwrap();
                    let kept = logins.read(Kept::clone);
                    assert!(before_and_after.lock().unwrap().contains(&kept));
                    assert_eq!(on_the_disk(&after, "logins"), numbers(&kept));
                    Ok(())
                }
            }),
        };

        let logins = Logins::open(Box::new(volume)).unwrap();
        for n in 1..200 {
            let provider = ["chatgpt-registration", "claude", "gpt"][n as usize % 3];
            let before = logins.read(Kept::clone);
            let mut after = before.clone();
            if n % 7 < 2 {
                after.remove(provider);
            } else {
                after.insert(provider.into(), login(n));
            }
            *before_and_after.lock().unwrap() = [before, after.clone()];
            logins.change(|kept| *kept = after.clone()).unwrap();
            assert_eq!(on_the_disk(&kernel, "logins"), numbers(&after));
        }
        assert!(cuts.load(Ordering::Relaxed) > 1_000);
    }

    #[test]
    fn a_removal_that_failed_can_be_repeated() {
        for good_steps in 0.. {
            let kernel = MemoryKernel::new(0).unwrap();
            let left = Arc::new(AtomicI64::new(i64::MAX));
            let volume = Watched {
                volume: kernel.volume("logins").unwrap(),
                before: Arc::new({
                    let left = left.clone();
                    move |_| match left.fetch_sub(1, Ordering::Relaxed) {
                        0 => Err(io::Error::from(io::ErrorKind::StorageFull).into()),
                        _ => Ok(()),
                    }
                }),
            };
            let logins = Logins::open(Box::new(volume)).unwrap();
            logins
                .change(|kept| kept.insert("gpt".into(), login(9)))
                .unwrap();

            left.store(good_steps, Ordering::Relaxed);
            if logins.change(|kept| kept.remove("gpt")).is_ok() {
                assert!(good_steps > 3);
                return;
            }
            assert!(logins.read(|kept| kept.contains_key("gpt")));
            assert!(logins.change(|kept| kept.remove("gpt")).unwrap().is_some());
            assert_eq!(on_the_disk(&kernel, "logins"), BTreeSet::new());
        }
    }

    #[test]
    fn damaged_logins_are_given_up_and_overwritten() {
        let kernel = MemoryKernel::new(0).unwrap();
        let open = || Logins::open(kernel.volume("logins").unwrap()).unwrap();
        open()
            .change(|kept| kept.insert("gpt".into(), login(9)))
            .unwrap();
        let volume = kernel.volume("logins").unwrap();
        volume.write_at(place(1, 0) + 200, b"?").unwrap();
        volume.sync().unwrap();
        drop(volume);

        let logins = open();
        assert!(logins.read(Kept::is_empty));
        logins
            .change(|kept| kept.insert("claude".into(), login(8)))
            .unwrap();
        assert_eq!(on_the_disk(&kernel, "logins"), BTreeSet::from([8]));
    }
}
