//! Only short candidate lines, in RAM until the next pause. No transcript.

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::Duration,
};

use akash_agent::Agent;
use akash_memory::Candidate;
use akash_proto::{ProviderId, Remembered};
use tokio::{sync::watch, time::sleep};

use crate::{Services, api::wait, reply::Reply};

const PAUSE: Duration = Duration::from_secs(90);
type Line = (Candidate, Option<ProviderId>);

pub struct Conversation {
    pending: Mutex<Vec<Line>>,
    asked: watch::Sender<()>,
    cancelled: watch::Sender<()>,
}

impl Conversation {
    pub fn new() -> Self {
        Self {
            pending: Mutex::default(),
            asked: watch::Sender::new(()),
            cancelled: watch::Sender::new(()),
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

pub async fn finish(
    s: Arc<Services>,
    timer: Option<watch::Receiver<()>>,
) -> Reply<Vec<Remembered>> {
    let batch = wait(s.clone(), move |s| {
        let _alone = s.alone();
        if timer.as_ref().is_some_and(changed) || !s.memories.consent()?.notices() {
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
    let choice = if let Some(provider) = provider {
        let words: Vec<_> = lines.iter().map(|(line, _)| line.words()).collect();
        tokio::select! {
            biased;
            _ = cancelled.changed() => return Ok(vec![]),
            choice = s.agent.notice(provider, &words) => choice?,
        }
    } else {
        None
    };
    wait(s, move |s| {
        let _alone = s.alone();
        let mut receipts = Vec::new();
        if changed(&cancelled) || !s.memories.consent()?.notices() {
            return Ok(receipts);
        }
        for (i, (line, _)) in lines.into_iter().enumerate() {
            if choice
                .as_ref()
                .map_or(line.clear(), |keep| keep.contains(&i))
                && let Some(receipt) = s.memories.notice(line)?
            {
                // With no listening window there is no notification to retain.
                let _ = s.memory_saves.send(receipt.undo);
                receipts.push(receipt);
            }
        }
        Ok(receipts)
    })
    .await
}
