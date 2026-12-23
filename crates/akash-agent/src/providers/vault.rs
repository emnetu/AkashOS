use akash_fs::AkashFs;
use akash_kernel::Kernel;
use akash_proto::ProviderId;
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::{
    Call, Problem,
    chatgpt::{Registration, Session},
};

const SPACE: &str = "provider-credentials";
const REGISTRATION: &str = "chatgpt-registration";
// Inside the authenticated payload. An existing, printable API key can
// never start with this marker.
const PLAN: u8 = 0;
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
    name: &'static str,
    sealed: Vec<u8>,
}

impl Record {
    fn protect(kernel: &dyn Kernel, name: &'static str, bytes: &[u8]) -> Call<Self> {
        let mut nonce = [0u8; NONCE_LEN];
        kernel
            .fill_random(&mut nonce)
            .map_err(|_| Problem::Storage)?;
        let sealed = seal(&cipher(kernel)?, name, nonce, bytes)?;
        Ok(Self { name, sealed })
    }

    fn read(fs: &AkashFs, kernel: &dyn Kernel, name: &str) -> Call<Option<Zeroizing<String>>> {
        fs.record(SPACE, name)
            .map_err(|_| Problem::Storage)?
            .map(|bytes| open(&cipher(kernel)?, name, &bytes))
            .transpose()
    }

    pub fn save(self, fs: &AkashFs) -> Call<()> {
        fs.set_record(SPACE, self.name, &self.sealed)
            .map_err(|_| Problem::Storage)
    }
}

// For a new connection, a record that can no longer be opened counts as none
// and gets replaced. Its key may have stayed behind when the data moved.
pub(super) fn readable<T>(saved: Call<Option<T>>) -> Call<Option<T>> {
    match saved {
        Err(Problem::Unreadable) => Ok(None),
        saved => saved,
    }
}

// Host and verified client binding survive sign-out, but no tokens do.
impl Registration {
    pub(super) fn load(fs: &AkashFs, kernel: &dyn Kernel) -> Call<Option<Self>> {
        Record::read(fs, kernel, REGISTRATION)?
            .map(|text| serde_json::from_str(&text).map_err(|_| Problem::Unreadable))
            .transpose()
    }

    pub(super) fn save(&self, fs: &AkashFs, kernel: &dyn Kernel) -> Call<()> {
        let bytes = Zeroizing::new(serde_json::to_vec(self).map_err(|_| Problem::Storage)?);
        Record::protect(kernel, REGISTRATION, &bytes)?.save(fs)
    }
}

impl Session {
    pub(super) fn save(&self, fs: &AkashFs, kernel: &dyn Kernel) -> Call<()> {
        self.protect(kernel)?.save(fs)
    }

    fn protect(&self, kernel: &dyn Kernel) -> Call<Record> {
        let mut bytes = Zeroizing::new(vec![PLAN]);
        serde_json::to_writer(&mut *bytes, self).map_err(|_| Problem::Storage)?;
        Record::protect(kernel, slot(ProviderId::Gpt), &bytes)
    }
}

// Intentionally neither Debug nor Serialize.
pub(super) enum Access {
    ApiKey(Zeroizing<String>),
    ChatGpt(Box<Session>),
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
            Self::ChatGpt(session) => session.account.clone(),
            Self::Copilot(account) => Some(account.login.clone()),
        }
    }

    pub fn model(&self, id: ProviderId) -> &str {
        match self {
            Self::ChatGpt(session) => &session.model,
            _ => super::model(id),
        }
    }

    pub fn echoed_by(&self, text: &str) -> bool {
        match self {
            Self::ApiKey(key) => text.contains(key.as_str()),
            Self::ChatGpt(session) => session.echoed_by(text),
            Self::Copilot(_) => false,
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
            (Self::ChatGpt(session), ProviderId::Gpt) => return session.protect(kernel),
            (Self::ApiKey(key), ProviderId::Claude | ProviderId::Gpt) => key.as_bytes(),
            _ => return Err(Problem::Method),
        };
        Record::protect(kernel, slot(id), bytes)
    }

    pub fn load(fs: &AkashFs, kernel: &dyn Kernel, id: ProviderId) -> Call<Option<Self>> {
        let Some(text) = Record::read(fs, kernel, slot(id))? else {
            return Ok(None);
        };
        Ok(Some(match id {
            ProviderId::Copilot => {
                Self::Copilot(serde_json::from_str(&text).map_err(|_| Problem::Unreadable)?)
            }
            ProviderId::Gpt if text.as_bytes().first() == Some(&PLAN) => {
                Self::ChatGpt(serde_json::from_str(&text[1..]).map_err(|_| Problem::Unreadable)?)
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
    name: &str,
    nonce: [u8; NONCE_LEN],
    bytes: &[u8],
) -> Call<Vec<u8>> {
    let mut record = vec![VERSION];
    record.extend_from_slice(&nonce);
    let payload = Payload {
        msg: bytes,
        aad: name.as_bytes(),
    };
    let encrypted = cipher
        .encrypt(&nonce.into(), payload)
        .map_err(|_| Problem::Storage)?;
    record.extend(encrypted);
    Ok(record)
}

fn open(cipher: &XChaCha20Poly1305, name: &str, record: &[u8]) -> Call<Zeroizing<String>> {
    let Some((&VERSION, data)) = record.split_first() else {
        return Err(Problem::Unreadable);
    };
    let (nonce, msg) = data
        .split_first_chunk::<NONCE_LEN>()
        .ok_or(Problem::Unreadable)?;
    let payload = Payload {
        msg,
        aad: name.as_bytes(),
    };
    let bytes = cipher
        .decrypt(&XNonce::from(*nonce), payload)
        .map_err(|_| Problem::Unreadable)?;
    String::from_utf8(bytes)
        .map(Zeroizing::new)
        .map_err(|_| Problem::Unreadable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authenticated_records_are_opaque_and_bound_to_the_provider() {
        let cipher = XChaCha20Poly1305::new(&Default::default());
        let input = super::super::tests::generated_input();
        let bytes = input.as_bytes();
        let mut record = seal(&cipher, "claude", [1; NONCE_LEN], bytes).unwrap();
        assert!(!record.windows(bytes.len()).any(|part| part == bytes));
        assert!(open(&cipher, "claude", &record).unwrap().as_bytes() == bytes);
        assert!(open(&cipher, "gpt", &record).is_err());
        record[NONCE_LEN + 1] ^= 1;
        let Err(problem) = open(&cipher, "claude", &record) else {
            panic!("Modified record must not open");
        };
        assert!(!format!("{problem:?} {problem}").contains(input.as_str()));
        assert!(open(&cipher, "claude", &record[..5]).is_err());
    }
}
