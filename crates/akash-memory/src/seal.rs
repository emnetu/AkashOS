//! Only the book of per-memory keys goes in the two-sided, overwritten volume.
//! Old database pages can hold ciphertext but never the key that opens it.

use std::collections::BTreeMap;

use akash_fs::{AkashFs, LOGINS};
use akash_kernel::Kernel;
use akash_proto::{MemoryConsent, MemoryId};
use base64::{Engine, prelude::BASE64_STANDARD_NO_PAD as TEXT};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305,
    aead::{Aead, Payload},
};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{Error, Memories, Result};

pub(super) const SLOT: &str = "akash-memory-keys-v1";
const NONCE: usize = 24;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Book {
    pub consent: MemoryConsent,
    pub keys: BTreeMap<MemoryId, Zeroizing<[u8; 32]>>,
    /// Scoped fingerprints only, so undo still counts after the bin empties.
    #[serde(default)]
    pub declined: BTreeMap<String, MemoryId>,
    #[serde(default)]
    pub erasing: Vec<MemoryId>,
    #[serde(skip)]
    pub interrupted: bool,
}

impl Book {
    pub fn empty(&self) -> bool {
        self.keys.is_empty() && self.declined.is_empty() && self.erasing.is_empty()
    }

    pub fn open(fs: &AkashFs, kernel: &dyn Kernel) -> Result<(Self, bool)> {
        let Some(record) = fs.record(LOGINS, SLOT)? else {
            return Ok((Self::default(), false));
        };
        let key = Zeroizing::new(kernel.sealing_key()?);
        let wraps: Vec<String> = serde_json::from_slice(&record).map_err(|_| Error::Locked)?;
        for wrap in &wraps {
            let bytes = TEXT.decode(wrap).map_err(|_| Error::Locked)?;
            if let Ok(plain) = open(&key, SLOT, &bytes) {
                let book = serde_json::from_slice(&plain).map_err(|_| Error::Locked)?;
                return Ok((book, wraps.len() > 1));
            }
        }
        Err(Error::Locked)
    }
}

impl Memories {
    pub(super) fn write(&self, book: &Book, next: Option<&[u8; 32]>) -> Result<()> {
        if !book.consent.enabled && book.empty() {
            self.fs.remove_record(LOGINS, SLOT)?;
            return Ok(());
        }
        let key = Zeroizing::new(self.kernel.sealing_key()?);
        let bytes = Zeroizing::new(serde_json::to_vec(book).map_err(|_| Error::Locked)?);
        let wrap = |key| seal(&*self.kernel, key, SLOT, &bytes).map(|sealed| TEXT.encode(sealed));
        let mut wraps = vec![wrap(&key)?];
        if let Some(next) = next {
            wraps.push(wrap(next)?);
        }
        let record = serde_json::to_vec(&wraps).map_err(|_| Error::Locked)?;
        Ok(self.fs.set_record(LOGINS, SLOT, &record)?)
    }
}

pub(super) fn seal(kernel: &dyn Kernel, key: &[u8; 32], name: &str, msg: &[u8]) -> Result<Vec<u8>> {
    let mut nonce = [0; NONCE];
    kernel.fill_random(&mut nonce)?;
    let cipher = XChaCha20Poly1305::new(key.into());
    let payload = Payload {
        msg,
        aad: name.as_bytes(),
    };
    let mut sealed = nonce.to_vec();
    sealed.extend(
        cipher
            .encrypt(&nonce.into(), payload)
            .map_err(|_| Error::Locked)?,
    );
    Ok(sealed)
}

pub(super) fn open(key: &[u8; 32], name: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let (nonce, msg) = sealed.split_first_chunk::<NONCE>().ok_or(Error::Locked)?;
    let cipher = XChaCha20Poly1305::new(key.into());
    let payload = Payload {
        msg,
        aad: name.as_bytes(),
    };
    cipher
        .decrypt(&(*nonce).into(), payload)
        .map(Zeroizing::new)
        .map_err(|_| Error::Locked)
}
