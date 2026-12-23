use akash_fs::AkashFs;
use akash_kernel::Kernel;
use akash_proto::ProviderId;
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::{Call, Problem};

const SPACE: &str = "provider-credentials";
const NONCE_LEN: usize = 24;
const VERSION: u8 = 1;

fn slot(id: ProviderId) -> &'static str {
    match id {
        ProviderId::Claude => "claude",
        ProviderId::Gpt => "gpt",
        ProviderId::Copilot => "copilot",
    }
}

// Only for a fresh CLI home created by AkashOS in private memory. Desktop
// accounts have no profile here; their credentials stay in the OS keychain.
#[derive(Serialize, Deserialize)]
pub(super) struct Profile {
    pub config: Zeroizing<String>,
    pub settings: Option<Zeroizing<String>>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Identity {
    pub id: String,
    pub login: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<Profile>,
}

pub(super) struct Record {
    id: ProviderId,
    sealed: Vec<u8>,
}

impl Record {
    pub fn save(self, fs: &AkashFs) -> Call<()> {
        fs.set_record(SPACE, slot(self.id), &self.sealed)
            .map_err(|_| Problem::Storage)
    }
}

// Intentionally neither Debug nor Serialize.
pub(super) enum Access {
    ApiKey(Zeroizing<String>),
    Copilot(Identity),
}

impl Access {
    pub fn key(value: String) -> Call<Self> {
        let value = Zeroizing::new(value);
        if !(8..=2048).contains(&value.len()) || !value.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Problem::InvalidKey);
        }
        Ok(Self::ApiKey(value))
    }

    pub fn account(&self) -> Option<String> {
        match self {
            Self::ApiKey(_) => None,
            Self::Copilot(account) => Some(account.login.clone()),
        }
    }

    pub fn protect(&self, kernel: &dyn Kernel, id: ProviderId) -> Call<Record> {
        let identity;
        let bytes = match (self, id) {
            (Self::Copilot(account), ProviderId::Copilot) => {
                identity =
                    Zeroizing::new(serde_json::to_vec(account).map_err(|_| Problem::Storage)?);
                identity.as_slice()
            }
            (Self::ApiKey(key), ProviderId::Claude | ProviderId::Gpt) => key.as_bytes(),
            _ => return Err(Problem::Method),
        };
        let mut nonce = [0u8; NONCE_LEN];
        kernel
            .fill_random(&mut nonce)
            .map_err(|_| Problem::Storage)?;
        let sealed = seal(&cipher(kernel)?, id, nonce, bytes)?;
        Ok(Record { id, sealed })
    }

    pub fn load(fs: &AkashFs, kernel: &dyn Kernel, id: ProviderId) -> Call<Option<Self>> {
        let Some(bytes) = fs.record(SPACE, slot(id)).map_err(|_| Problem::Storage)? else {
            return Ok(None);
        };
        let text = open(&cipher(kernel)?, id, &bytes)?;
        Ok(Some(match id {
            ProviderId::Copilot => {
                Self::Copilot(serde_json::from_str(&text).map_err(|_| Problem::Storage)?)
            }
            ProviderId::Claude | ProviderId::Gpt => Self::ApiKey(text),
        }))
    }

    pub fn remove(fs: &AkashFs, id: ProviderId) -> Call<()> {
        fs.remove_record(SPACE, slot(id))
            .map_err(|_| Problem::Storage)?;
        Ok(())
    }
}

fn cipher(kernel: &dyn Kernel) -> Call<XChaCha20Poly1305> {
    let key = Zeroizing::new(kernel.sealing_key().map_err(|_| Problem::Storage)?);
    XChaCha20Poly1305::new_from_slice(&key[..]).map_err(|_| Problem::Storage)
}

fn seal(
    cipher: &XChaCha20Poly1305,
    id: ProviderId,
    nonce: [u8; NONCE_LEN],
    bytes: &[u8],
) -> Call<Vec<u8>> {
    let mut record = vec![VERSION];
    record.extend_from_slice(&nonce);
    let payload = Payload {
        msg: bytes,
        aad: slot(id).as_bytes(),
    };
    let encrypted = cipher
        .encrypt(&nonce.into(), payload)
        .map_err(|_| Problem::Storage)?;
    record.extend(encrypted);
    Ok(record)
}

fn open(cipher: &XChaCha20Poly1305, id: ProviderId, record: &[u8]) -> Call<Zeroizing<String>> {
    let Some((&VERSION, data)) = record.split_first() else {
        return Err(Problem::Storage);
    };
    let (nonce, msg) = data
        .split_first_chunk::<NONCE_LEN>()
        .ok_or(Problem::Storage)?;
    let payload = Payload {
        msg,
        aad: slot(id).as_bytes(),
    };
    let bytes = cipher
        .decrypt(&XNonce::from(*nonce), payload)
        .map_err(|_| Problem::Storage)?;
    String::from_utf8(bytes)
        .map(Zeroizing::new)
        .map_err(|_| Problem::Storage)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authenticated_records_are_opaque_and_bound_to_the_provider() {
        let cipher = XChaCha20Poly1305::new(&Default::default());
        let input = super::super::tests::generated_input();
        let bytes = input.as_bytes();
        let mut record = seal(&cipher, ProviderId::Claude, [1; NONCE_LEN], bytes).unwrap();
        assert!(!record.windows(bytes.len()).any(|part| part == bytes));
        assert!(
            open(&cipher, ProviderId::Claude, &record)
                .unwrap()
                .as_bytes()
                == bytes
        );
        assert!(open(&cipher, ProviderId::Gpt, &record).is_err());
        record[NONCE_LEN + 1] ^= 1;
        let Err(problem) = open(&cipher, ProviderId::Claude, &record) else {
            panic!("Modified record must not open");
        };
        assert!(!format!("{problem:?} {problem}").contains(input.as_str()));
        assert!(open(&cipher, ProviderId::Claude, &record[..5]).is_err());
    }
}
