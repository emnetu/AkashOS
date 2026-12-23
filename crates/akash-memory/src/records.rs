use std::collections::BTreeMap;

use akash_proto::{Memory, MemoryId, MemoryScope, MemorySource, Remember, Remembered};
use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

use crate::{
    Error, Memories, Result,
    seal::{self, Book},
};

impl Memories {
    pub fn remember(&self, fact: Remember) -> Result<Remembered> {
        self.create(fact, MemorySource::RememberThis)
    }

    /// The person accepted a suggestion. That doesn't make it a fact.
    pub fn confirm_guess(&self, fact: Remember) -> Result<Remembered> {
        self.create(fact, MemorySource::ConfirmedGuess)
    }

    fn create(&self, fact: Remember, source: MemorySource) -> Result<Remembered> {
        let mut book = self.enabled()?;
        let mut random = [0; 16];
        self.kernel.fill_random(&mut random)?;
        let id = MemoryId(format!("{:032x}", u128::from_be_bytes(random)));
        let memory = Memory {
            id,
            at_ms: self.kernel.now_ms(),
            source,
            fact,
        };
        let mut saved = self.insert(&mut book, vec![memory])?;
        Ok(saved.remove(0))
    }

    /// Only the current version can be corrected. An undo can still bring back
    /// the old version, which is sealed under this same memory's key.
    pub fn correct(&self, id: MemoryId, fact: Remember) -> Result<Remembered> {
        let book = self.enabled()?;
        let key = book.keys.get(&id).ok_or(Error::Missing)?;
        if !self.read(&book)?.iter().any(|memory| memory.id == id) {
            return Err(Error::Missing);
        }
        let memory = Memory {
            id,
            at_ms: self.kernel.now_ms(),
            source: MemorySource::Correction,
            fact,
        };
        let revision = self.revision(&memory, key)?;
        let undo = self.fs.save_memories(&[revision])?[0];
        Ok(receipt((memory, undo)))
    }

    /// The person chose a plain export. Keep its original dates and sources,
    /// including guesses. As with any editable file, those are claims, not proof.
    pub fn import(&self, memories: Vec<Memory>) -> Result<Vec<Remembered>> {
        let mut book = self.enabled()?;
        if memories.is_empty() {
            return Ok(vec![]);
        }
        self.insert(&mut book, memories)
    }

    fn insert(&self, book: &mut Book, memories: Vec<Memory>) -> Result<Vec<Remembered>> {
        // Even a full export fits back through the service's 16 MiB import limit.
        if book.keys.len() + memories.len() > 4096 {
            return Err(Error::Full);
        }
        let mut keys = BTreeMap::new();
        let mut revisions = Vec::with_capacity(memories.len());
        for memory in &memories {
            let id = &memory.id;
            if book.keys.contains_key(id) || keys.contains_key(id) {
                return Err(Error::Exists);
            }
            let mut key = Zeroizing::new([0; 32]);
            self.kernel.fill_random(&mut key[..])?;
            revisions.push(self.revision(memory, &key)?);
            keys.insert(id.clone(), key);
        }
        // No revision can reach the disk before its key. All the sentences and
        // their undo numbers then land in a single transaction.
        book.keys.extend(keys);
        self.save(book)?;
        let numbers = self.fs.save_memories(&revisions)?;
        Ok(memories.into_iter().zip(numbers).map(receipt).collect())
    }

    fn revision(&self, memory: &Memory, key: &[u8; 32]) -> Result<(MemoryId, Vec<u8>)> {
        validate(memory, self.kernel.now_ms())?;
        let bytes = Zeroizing::new(serde_json::to_vec(memory).map_err(|_| Error::Invalid)?);
        let sealed = seal::seal(&*self.kernel, key, &memory.id.0, &bytes)?;
        Ok((memory.id.clone(), sealed))
    }

    /// Explicitly reading one's own memories is separate from using them in answers.
    pub fn export(&self) -> Result<Vec<Memory>> {
        let book = self.lock()?;
        self.read(&book)
    }

    pub(super) fn read(&self, book: &Book) -> Result<Vec<Memory>> {
        let now = self.kernel.now_ms();
        let mut out = Vec::new();
        for (id, sealed) in self.fs.sealed_memories()? {
            let key = book.keys.get(&id).ok_or(Error::Locked)?;
            let bytes = seal::open(key, &id.0, &sealed)?;
            let memory: Memory = serde_json::from_slice(&bytes).map_err(|_| Error::Locked)?;
            if memory.id != id {
                return Err(Error::Locked);
            }
            if memory.fact.expires_ms.is_none_or(|end| end > now) {
                out.push(memory);
            }
        }
        Ok(out)
    }
}

fn receipt((memory, undo): (Memory, u64)) -> Remembered {
    let message = format!("Remembered: {}", memory.fact.sentence);
    Remembered {
        memory,
        message,
        undo,
    }
}

fn validate(memory: &Memory, now: i64) -> Result<()> {
    let fact = &memory.fact;
    let id = |s: &str| {
        (1..=128).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    if secret(&fact.sentence) {
        return Err(Error::Secret);
    }
    if !akash_cards::typed_text(&fact.sentence, 280)
        || memory.id.0.len() != 32
        || !memory.id.0.bytes().all(|b| b.is_ascii_hexdigit())
        || matches!(&fact.scope, MemoryScope::Project(place) if !id(&place.0))
        || fact.related.len() > 8
        || fact.related.iter().any(|item| !id(item.as_str()))
    {
        return Err(Error::Invalid);
    }
    if fact
        .expires_ms
        .is_some_and(|end| end <= now || end <= memory.at_ms)
    {
        return Err(Error::Expired);
    }
    Ok(())
}

fn secret(sentence: &str) -> bool {
    let text = sentence.nfkc().collect::<String>().to_lowercase();
    let words = text.replace(['_', '-'], " ");
    [
        "password",
        "passphrase",
        "passwd",
        "private key",
        "api key",
        "access key",
        "secret key",
        "api token",
        "access token",
        "client secret",
        "bearer ",
        "key is ",
        "recovery code",
        "token:",
        "token=",
        "key:",
        "key=",
        "pwd=",
        "pwd:",
    ]
    .iter()
    .any(|label| words.contains(label))
        || [
            "sk-",
            "ghp_",
            "gho_",
            "ghs_",
            "github_pat_",
            "xoxb-",
            "-----begin ",
        ]
        .iter()
        .any(|prefix| text.contains(prefix))
        || text
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| word.len() >= 24 && word.contains(|c: char| c.is_ascii_digit()))
}
