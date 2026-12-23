use std::io::Read;

use akash_kernel::Project;
use flate2::read::ZlibDecoder;
use gix_hash::{Kind::Sha1, ObjectId};
use gix_object::Kind;
use gix_pack::{data, index};

use super::optional;
use crate::{Error, Result};

const OBJECT: usize = 2 * 1024 * 1024;
const PACKS: usize = 32 * 1024 * 1024;

pub(super) struct Objects<'a> {
    project: &'a dyn Project,
    remaining: usize,
    compressed: usize,
    packs: Option<Vec<Pack>>,
}

impl<'a> Objects<'a> {
    pub(super) fn new(project: &'a dyn Project) -> Self {
        Self {
            project,
            remaining: PACKS,
            compressed: PACKS,
            packs: None,
        }
    }

    pub(super) fn read(&mut self, id: ObjectId, kind: Kind) -> Result<Vec<u8>> {
        let hex = id.to_string();
        let name = format!("objects/{}/{}", &hex[..2], &hex[2..]);
        let bytes = if let Some(raw) =
            optional(self.project.git_file(&name, self.compressed.min(OBJECT)))?
        {
            self.compressed -= raw.len();
            let mut data = Vec::new();
            let limit = self.remaining.min(OBJECT);
            ZlibDecoder::new(raw.as_slice())
                .take(limit as u64 + 1)
                .read_to_end(&mut data)
                .map_err(|_| Error::Repository)?;
            if data.len() > limit {
                return Err(Error::Limit);
            }
            let end = data.iter().position(|&b| b == 0).ok_or(Error::Repository)?;
            let body = data.split_off(end + 1);
            if data != gix_object::encode::loose_header(kind, body.len() as u64).as_slice() {
                return Err(Error::Repository);
            }
            body
        } else {
            self.packed(id, kind)?
        };
        self.remaining = self
            .remaining
            .checked_sub(bytes.len())
            .ok_or(Error::Limit)?;
        if gix_object::compute_hash(Sha1, kind, &bytes).map_err(|_| Error::Repository)? != id {
            return Err(Error::Repository);
        }
        Ok(bytes)
    }

    fn packed(&mut self, id: ObjectId, kind: Kind) -> Result<Vec<u8>> {
        if self.packs.is_none() {
            let mut packs = Vec::new();
            for name in self.project.git_packs()? {
                if packs.len() == 64 {
                    return Err(Error::Limit);
                }
                let idx = format!("objects/pack/{name}");
                let pack = format!(
                    "{}.pack",
                    idx.strip_suffix(".idx").ok_or(Error::Repository)?
                );
                let index = self.project.git_file(&idx, self.compressed)?;
                self.compressed -= index.len();
                let data = self.project.git_file(&pack, self.compressed)?;
                self.compressed -= data.len();
                packs.push(Pack {
                    index: index::File::from_data(index, idx.into(), Sha1)
                        .map_err(|_| Error::Repository)?,
                    data: data::File::from_data(data, pack.into(), Sha1)
                        .map_err(|_| Error::Repository)?
                        .with_alloc_limit_bytes(Some(OBJECT)),
                });
            }
            self.packs = Some(packs);
        }
        for pack in self.packs.iter().flatten() {
            if let Some(index) = pack.index.lookup(id) {
                return pack.decode(index, kind);
            }
        }
        Err(Error::Repository)
    }
}

// Keep the pack in bounded memory. Opening a normal disk-backed Bundle
// would let Git resolve names outside our directory capability.
struct Pack {
    index: index::File<Vec<u8>>,
    data: data::File<Vec<u8>>,
}

impl Pack {
    fn decode(&self, index: u32, kind: Kind) -> Result<Vec<u8>> {
        let entry = |i| self.data.entry(self.index.pack_offset_at_index(i));
        let mut bytes = Vec::new();
        let decoded = self
            .data
            .decode_entry(
                entry(index).map_err(|_| Error::Repository)?,
                &mut bytes,
                &mut gix_zlib::Inflate::default(),
                &|base, _| {
                    self.index
                        .lookup(base)
                        .map(|i| entry(i).map(data::decode::entry::ResolvedBase::InPack))
                        .transpose()
                },
                &mut gix_pack::cache::Never,
            )
            .map_err(|_| Error::Repository)?;
        if decoded.kind != kind {
            return Err(Error::Repository);
        }
        Ok(bytes)
    }
}
