//! What is kept can be a password file, so nothing of it is in the data file as it was.

use akash_kernel::Kernel;
use base64::{DecodeError, Engine, prelude::BASE64_STANDARD_NO_PAD as TEXT};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305,
    aead::{Aead, Payload},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::{Error, Result};

/// What a piece is stored under. Worked out from its bytes and the project's key, so the
/// same bytes always get the same one, and nobody without the key can check a guess.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub(crate) struct Name(pub [u8; 32]);

impl From<Name> for String {
    fn from(name: Name) -> Self {
        TEXT.encode(name.0)
    }
}

impl TryFrom<String> for Name {
    type Error = DecodeError;

    fn try_from(text: String) -> std::result::Result<Self, DecodeError> {
        let mut name = Self([0; 32]);
        match TEXT.decode_slice(&text, &mut name.0) {
            Ok(32) => Ok(name),
            _ => Err(DecodeError::InvalidLength(text.len())),
        }
    }
}

const NONCE: usize = 24;
/// By so many bytes a piece is longer when it is sealed.
pub(crate) const LONGER: u32 = 16;

/// Belongs to one project. It is random, and stored sealed with the key of this machine.
pub(crate) struct Keys {
    names: Zeroizing<[u8; 32]>,
    pieces: XChaCha20Poly1305,
}

impl Keys {
    /// Also returns the sealed form, to be stored.
    pub fn create(kernel: &dyn Kernel, project: &str) -> Result<(Self, Vec<u8>)> {
        let mut key = Zeroizing::new([0; 32]);
        kernel.fill_random(&mut key[..])?;
        let mut nonce = [0; NONCE];
        kernel.fill_random(&mut nonce)?;
        let mut sealed = nonce.to_vec();
        sealed.extend(encrypt(
            &machine(kernel)?,
            nonce,
            project.as_bytes(),
            &key[..],
        ));
        Ok((Self::from(&key), sealed))
    }

    pub fn open(kernel: &dyn Kernel, project: &str, sealed: &[u8]) -> Result<Self> {
        let (nonce, sealed) = sealed.split_first_chunk().ok_or(Error::Locked)?;
        let key = decrypt(&machine(kernel)?, *nonce, project.as_bytes(), sealed);
        let key = Zeroizing::new(key.ok_or(Error::Locked)?);
        let key: &[u8; 32] = key.as_slice().try_into().map_err(|_| Error::Locked)?;
        Ok(Self::from(key))
    }

    fn from(key: &[u8; 32]) -> Self {
        let one = |purpose: &[u8]| {
            let digest = Sha256::new().chain_update(key).chain_update(purpose);
            Zeroizing::<[u8; 32]>::new(digest.finalize().into())
        };
        Self {
            names: one(b"names"),
            pieces: XChaCha20Poly1305::new((&*one(b"pieces")).into()),
        }
    }

    pub fn name(&self, parts: &[&[u8]]) -> Name {
        let bytes = parts.iter().fold(Sha256::new(), Sha256::chain_update);
        // The outer one has a fixed length, so it can't be continued from the outside.
        let digest = Sha256::new().chain_update(&self.names[..]);
        Name(digest.chain_update(bytes.finalize()).finalize().into())
    }

    /// Only ever for the bytes that `name` was worked out from. So one name never seals two
    /// different things, and may decide the nonce.
    pub fn seal(&self, name: &Name, bytes: &[u8]) -> Vec<u8> {
        encrypt(&self.pieces, first(name), &name.0, bytes)
    }

    pub fn unseal(&self, name: &Name, sealed: &[u8]) -> Result<Vec<u8>> {
        decrypt(&self.pieces, first(name), &name.0, sealed).ok_or(Error::Damaged)
    }

    /// For the description of the checkpoint with this number.
    pub fn seal_row(&self, kernel: &dyn Kernel, number: u64, bytes: &[u8]) -> Result<Vec<u8>> {
        let mut nonce = [0; NONCE];
        kernel.fill_random(&mut nonce)?;
        let mut sealed = nonce.to_vec();
        sealed.extend(encrypt(&self.pieces, nonce, &number.to_le_bytes(), bytes));
        Ok(sealed)
    }

    pub fn unseal_row(&self, number: u64, sealed: &[u8]) -> Result<Vec<u8>> {
        let (nonce, sealed) = sealed.split_first_chunk().ok_or(Error::Damaged)?;
        decrypt(&self.pieces, *nonce, &number.to_le_bytes(), sealed).ok_or(Error::Damaged)
    }
}

fn machine(kernel: &dyn Kernel) -> Result<XChaCha20Poly1305> {
    let key = Zeroizing::new(kernel.sealing_key()?);
    Ok(XChaCha20Poly1305::new((&*key).into()))
}

fn first(name: &Name) -> [u8; NONCE] {
    std::array::from_fn(|at| name.0[at])
}

fn encrypt(key: &XChaCha20Poly1305, nonce: [u8; NONCE], about: &[u8], bytes: &[u8]) -> Vec<u8> {
    let payload = Payload {
        msg: bytes,
        aad: about,
    };
    key.encrypt(&nonce.into(), payload)
        .expect("far below the 256 GB that can be sealed at once")
}

fn decrypt(
    key: &XChaCha20Poly1305,
    nonce: [u8; NONCE],
    about: &[u8],
    sealed: &[u8],
) -> Option<Vec<u8>> {
    let payload = Payload {
        msg: sealed,
        aad: about,
    };
    key.decrypt(&nonce.into(), payload).ok()
}
