//! Only the sorted worktree entries from gitformat-index. Bound the expanded
//! path before copying a prefix, and skip optional caches without decoding them.

use gix_hash::{Kind::Sha1, ObjectId};
use gix_object::tree::EntryMode;

use super::FILES;
use crate::{Error, Result};

pub(super) struct Entry {
    pub path: String,
    pub id: ObjectId,
    pub mode: EntryMode,
    pub stage: u16,
    pub intent: bool,
    pub skip: bool,
}

fn take<const N: usize>(data: &mut &[u8]) -> Result<[u8; N]> {
    let (value, rest) = data.split_first_chunk().ok_or(Error::Repository)?;
    *data = rest;
    Ok(*value)
}

pub(super) fn read(bytes: &[u8]) -> Result<Vec<Entry>> {
    let (mut data, checksum) = bytes.split_last_chunk::<20>().ok_or(Error::Repository)?;
    // Git writes zeros for index.skipHash.
    if *checksum != [0; 20] {
        let mut hash = gix_hash::hasher(Sha1);
        hash.update(data);
        if hash
            .try_finalize()
            .map_err(|_| Error::Repository)?
            .as_slice()
            != checksum
        {
            return Err(Error::Repository);
        }
    }
    let signature = take::<4>(&mut data)?;
    let version = u32::from_be_bytes(take(&mut data)?);
    let count = u32::from_be_bytes(take(&mut data)?) as usize;
    if signature != *b"DIRC" || !(2..=4).contains(&version) {
        return Err(Error::Repository);
    }
    if count > FILES {
        return Err(Error::Limit);
    }
    let mut entries = Vec::<Entry>::with_capacity(count);
    let mut name = Vec::new();
    for _ in 0..count {
        let start = data.len();
        take::<24>(&mut data)?; // Stat cache through inode.
        let raw = u32::from_be_bytes(take(&mut data)?);
        let mode = EntryMode::try_from(raw).map_err(|_| Error::Repository)?;
        if mode.is_tree() || mode.kind() as u32 != raw {
            return Err(Error::Repository);
        }
        take::<12>(&mut data)?; // Owner, group and cached length.
        let id = ObjectId::Sha1(take(&mut data)?);
        let flags = u16::from_be_bytes(take(&mut data)?);
        let extended = if flags & 0x4000 != 0 {
            let extra = u16::from_be_bytes(take(&mut data)?);
            if version == 2 || extra & !0x6000 != 0 {
                return Err(Error::Repository);
            }
            extra
        } else {
            0
        };
        let len = usize::from(flags & 0xfff);
        if len > 1024 {
            return Err(Error::Limit);
        }
        if version == 4 {
            let (strip, _) =
                gix_utils::decode::leb64_from_read(&mut data).map_err(|_| Error::Repository)?;
            let strip = usize::try_from(strip).map_err(|_| Error::Repository)?;
            name.truncate(name.len().checked_sub(strip).ok_or(Error::Repository)?);
        } else {
            name.clear();
        }
        let suffix = len.checked_sub(name.len()).ok_or(Error::Repository)?;
        name.extend_from_slice(data.split_off(..suffix).ok_or(Error::Repository)?);
        let zeros = if version == 4 {
            1
        } else {
            8 - (start - data.len()) % 8
        };
        if !data
            .split_off(..zeros)
            .is_some_and(|p| p.iter().all(|b| *b == 0))
        {
            return Err(Error::Repository);
        }
        let path = std::str::from_utf8(&name).map_err(|_| Error::Repository)?;
        let stage = (flags >> 12) & 3;
        if path.contains(['\0', '\\'])
            || path.split('/').any(|part| matches!(part, "" | "." | ".."))
            || entries
                .last()
                .is_some_and(|prev| (prev.path.as_str(), prev.stage) >= (path, stage))
        {
            return Err(Error::Repository);
        }
        entries.push(Entry {
            path: path.to_owned(),
            id,
            mode,
            stage,
            intent: extended & 0x2000 != 0,
            skip: extended & 0x4000 != 0 || flags & 0x8000 != 0,
        });
    }
    while !data.is_empty() {
        let signature = take::<4>(&mut data)?;
        let len = u32::from_be_bytes(take(&mut data)?) as usize;
        // Lowercase extensions (e.g. a split index) are mandatory.
        if !signature[0].is_ascii_uppercase() || data.split_off(..len).is_none() {
            return Err(Error::Repository);
        }
    }
    Ok(entries)
}
