//! Only short candidate lines, in RAM until the next pause. No transcript.

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::Duration,
};

use akash_agent::Agent;
use akash_memory::Candidate;
use akash_proto::{ProviderId, Remembered};
use tokio::{
    sync::{Mutex as AsyncMutex, watch},
    time::sleep,
};

use crate::{Services, api::wait, reply::Reply};

const PAUSE: Duration = Duration::from_secs(90);
type Line = (Candidate, Option<ProviderId>);

pub struct Conversation {
    pending: Mutex<Vec<Line>>,
    asked: watch::Sender<()>,
    cancelled: watch::Sender<()>,
    stopping: watch::Sender<bool>,
    finishing: AsyncMutex<()>,
}

impl Conversation {
    pub fn new() -> Self {
        Self {
            pending: Mutex::default(),
            asked: watch::Sender::new(()),
            cancelled: watch::Sender::new(()),
            stopping: watch::Sender::new(false),
            finishing: AsyncMutex::new(()),
        }
    }

    fn pending(&self) -> MutexGuard<'_, Vec<Line>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn cancel(&self) {
        self.pending().clear();
        self.asked.send_replace(());
        self.cancelled.send_replace(());
    }

    pub fn saved(&self, receipts: &[Remembered]) {
        if receipts.is_empty() {
            return;
        }
        self.pending()
            .retain(|(line, _)| !receipts.iter().any(|r| line.superseded_by(&r.memory.fact)));
        // A provider may already be choosing from a batch taken before this save.
        self.cancelled.send_replace(());
    }

    pub fn cancellation(&self) -> watch::Receiver<()> {
        self.cancelled.subscribe()
    }

    pub fn stopping(&self) -> bool {
        *self.stopping.borrow()
    }

    pub fn submit(&self, s: Weak<Services>, line: Option<Candidate>, provider: Option<ProviderId>) {
        let mut pending = self.pending();
        if let Some(line) = line {
            if pending.len() == Agent::MAX_CANDIDATES {
                pending.remove(0);
            }
            pending.push((line, provider));
        }
        if pending.is_empty() {
            return;
        }
        self.asked.send_replace(());
        let mut next = self.asked.subscribe();
        let pause = sleep(PAUSE);
        tokio::spawn(async move {
            tokio::select! {
                _ = next.changed() => return,
                () = pause => {}
            }
            if let Some(s) = s.upgrade()
                && finish(s, Some(next)).await.is_err()
            {
                tracing::error!("could not finish noticing memories");
            }
        });
    }
}

fn changed(signal: &watch::Receiver<()>) -> bool {
    !matches!(signal.has_changed(), Ok(false))
}

/// Let a batch already taken finish locally before saving any newer lines.
/// Only the person changing their memories can invalidate a batch.
pub async fn shutdown(s: Arc<Services>) -> Reply<()> {
    s.conversation.stopping.send_replace(true);
    s.conversation.asked.send_replace(());
    let _turn = s.conversation.finishing.lock().await;
    wait(s.clone(), |s| {
        let _alone = s.alone();
        let lines = std::mem::take(&mut *s.conversation.pending());
        save(s, lines, None).map(drop)
    })
    .await
}

pub async fn finish(
    s: Arc<Services>,
    timer: Option<watch::Receiver<()>>,
) -> Reply<Vec<Remembered>> {
    finish_with(&s, timer, async |id, words| {
        Ok(s.agent.notice(id, words).await?)
    })
    .await
}

async fn finish_with(
    s: &Arc<Services>,
    timer: Option<watch::Receiver<()>>,
    choose: impl AsyncFnOnce(ProviderId, &[&str]) -> Reply<Option<Vec<usize>>>,
) -> Reply<Vec<Remembered>> {
    // Only noticing waits its turn. Consent and edits can still cancel it at any time.
    if s.conversation.stopping() || s.conversation.pending().is_empty() {
        return Ok(vec![]);
    }
    // A leave waiting behind an earlier selection must not collect later asks.
    let asked = timer.unwrap_or_else(|| s.conversation.asked.subscribe());
    let mut stopping = s.conversation.stopping.subscribe();
    let _turn = tokio::select! {
        biased;
        _ = stopping.wait_for(|stop| *stop) => return Ok(vec![]),
        turn = s.conversation.finishing.lock() => turn,
    };
    let batch = wait(s.clone(), move |s| {
        let _alone = s.alone();
        if s.conversation.stopping() || changed(&asked) || !s.memories.consent()?.notices() {
            return Ok(None);
        }
        let pending = &s.conversation;
        pending.asked.send_replace(());
        // Before taking the lines: whoever cancels finds them here or is heard.
        let cancelled = pending.cancelled.subscribe();
        let lines = std::mem::take(&mut *pending.pending());
        let Some((first, _)) = lines.first() else {
            return Ok(None);
        };
        // Never combine projects or forward a local-only line to a provider.
        let provider = s.settings()?.provider.filter(|id| {
            lines
                .iter()
                .all(|(line, asked)| *asked == Some(*id) && line.scope() == first.scope())
        });
        Ok(Some((lines, provider, cancelled)))
    })
    .await?;
    let Some((lines, provider, mut cancelled)) = batch else {
        return Ok(vec![]);
    };
    let choice = if let Some(provider) = provider
        && !*stopping.borrow()
    {
        let words: Vec<_> = lines.iter().map(|(line, _)| line.words()).collect();
        tokio::select! {
            biased;
            _ = cancelled.changed() => return Ok(vec![]),
            // A completed decision, even an empty selection, takes precedence.
            choice = choose(provider, &words) => choice?,
            _ = stopping.changed() => None,
        }
    } else {
        None
    };
    wait(s.clone(), move |s| {
        let _alone = s.alone();
        if changed(&cancelled) {
            return Ok(vec![]);
        }
        save(s, lines, choice.as_deref())
    })
    .await
}

fn save(s: &Services, lines: Vec<Line>, choice: Option<&[usize]>) -> Reply<Vec<Remembered>> {
    let mut receipts = Vec::new();
    if lines.is_empty() || !s.memories.consent()?.notices() {
        return Ok(receipts);
    }
    for (i, (line, _)) in lines.into_iter().enumerate() {
        if choice.map_or(line.clear(), |keep| keep.contains(&i))
            && let Some(receipt) = s.memories.notice(line)?
        {
            // With no listening window there is no notification to retain.
            let _ = s.memory_saves.send(receipt.undo);
            receipts.push(receipt);
        }
    }
    Ok(receipts)
}

#[cfg(test)]
mod tests;
