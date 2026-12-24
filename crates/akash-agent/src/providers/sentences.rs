//! The wire format is deliberately smaller than what reaches the window.
//! Only AkashOS supplies the model name and the titles of the cited items.

use akash_cards::{MAX_ABOUT, MAX_SENTENCES, check_sentence};
use akash_proto::{ItemId, MemoryCue, Named, Notice, Sentence, Timing};
use serde::Deserialize;
use serde_json::Value;
use tokio::time::timeout;
use unicode_segmentation::UnicodeSegmentation;

use super::{
    Access, Call, Model, Problem, TURN_TIMEOUT, Text, api::MAX_TEXT, copilot, numbers, prompt,
};
use crate::{Agent, Speaker, Telling};

impl Agent {
    pub(crate) async fn tell<C: Fn() -> f64>(
        &self,
        telling: Telling,
        memories: &[MemoryCue],
        speaker: &mut Speaker<'_, C>,
        timing: &mut Timing,
    ) -> Result<(), Notice> {
        let provider = telling.coming.provider;
        let signed_out = self.providers.signed_out.of(provider).notified();
        // Keep the receipt outside the deadline. Even an interrupted turn can
        // have put a question on disk and words in the window.
        let mut conversation = None;
        let turn = self.sentences(telling, memories, speaker, timing, &mut conversation);
        let answer = tokio::select! {
            biased;
            () = self.providers.questions.closing() => Err(Problem::Interrupted),
            _ = signed_out => Err(Problem::Disconnected),
            result = timeout(TURN_TIMEOUT, turn) => result.unwrap_or(Err(Problem::Timeout)),
        };
        let deleted = match conversation {
            Some(turn) => turn.finish(answer.is_ok()).await,
            None => Ok(()),
        };
        if let Err(problem) = answer.and(speaker.first_ms.ok_or(Problem::InvalidOutput)) {
            let mut notice = problem.stopped(provider, speaker.first_ms.is_some());
            if let Err(deletion) = deleted {
                notice.detail = format!("{} {deletion}", notice.detail);
            }
            return Err(notice);
        }
        deleted.map_err(|problem| problem.stopped(provider, true))
    }

    async fn sentences<C: Fn() -> f64>(
        &self,
        mut telling: Telling,
        memories: &[MemoryCue],
        speaker: &mut Speaker<'_, C>,
        timing: &mut Timing,
        conversation: &mut Option<copilot::Conversation>,
    ) -> Call<()> {
        let coming = telling.coming;
        let model = self.connected_model(coming.provider).await?;
        let input = prompt::input(&mut telling.selection, memories, coming.room, &telling.view)?;
        let wire = input.to_string();
        let mut lines = Lines {
            model: &model,
            telling: &telling,
            input: &input,
            bytes: MAX_TEXT,
            count: 0,
            pending: String::new(),
            speaker,
            timing,
        };
        match &model.access {
            Access::ApiKey(key) => {
                model
                    .api
                    .stream_key(coming.provider, key, prompt::SYSTEM, &wire, &mut lines)
                    .await?;
            }
            Access::ChatGpt(session) => {
                model
                    .api
                    .stream_plan(session, prompt::SYSTEM, &wire, &mut lines)
                    .await?;
            }
            Access::Copilot(_) => {
                let turn = conversation.insert(self.providers.questions.take(self).await?);
                turn.speak(wire, &mut lines).await?;
            }
        }
        // Only a clean end can stand in for the last newline.
        if !lines.pending.is_empty() {
            lines.send().await;
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    says: String,
    about: Vec<ItemId>,
}

fn checked(line: &str, access: &Access, telling: &Telling, input: &Value) -> Option<Sentence> {
    let selection = &telling.selection;
    // Serde can also deserialize a struct from a positional array.
    if !line.trim_start().starts_with('{') || access.echoed_by(line) {
        return None;
    }
    let Line { says, about } = serde_json::from_str(line).ok()?;
    // Check decoded strings too: JSON escapes can disguise an echo.
    if about.is_empty()
        || about.len() > MAX_ABOUT
        || access.echoed_by(&says)
        || says.unicode_sentences().nth(1).is_some()
    {
        return None;
    }
    let mut items = Vec::with_capacity(about.len());
    for (i, id) in about.iter().enumerate() {
        if about[..i].contains(id) || access.echoed_by(id.as_str()) {
            return None;
        }
        // The selection has already been cut down to exactly what was sent.
        let item = &selection.hits.iter().find(|hit| hit.item.id == *id)?.item;
        if access.echoed_by(&item.title) {
            return None;
        }
        items.push(item);
    }
    let about = items
        .iter()
        .map(|item| Named {
            id: item.id.clone(),
            title: item.title.clone(),
            updated_ms: item.updated_ms,
        })
        .collect();
    let sentence = Sentence { text: says, about };
    check_sentence(&sentence, &items).ok()?;
    numbers::supported(
        &sentence.text,
        &items,
        selection,
        input,
        &telling.view.cards,
    )
    .then_some(sentence)
}

struct Lines<'a, 'out, C> {
    model: &'a Model<'a>,
    telling: &'a Telling,
    input: &'a Value,
    speaker: &'a mut Speaker<'out, C>,
    timing: &'a mut Timing,
    count: usize,
    bytes: usize,
    pending: String,
}

impl<C: Fn() -> f64> Text for Lines<'_, '_, C> {
    async fn delta(&mut self, delta: &str) -> Call<()> {
        self.bytes = self
            .bytes
            .checked_sub(delta.len())
            .ok_or(Problem::Interrupted)?;
        for part in delta.split_inclusive('\n') {
            self.pending.push_str(part);
            if part.ends_with('\n') {
                self.send().await;
                self.pending.clear();
            }
        }
        Ok(())
    }
}

impl<C: Fn() -> f64> Lines<'_, '_, C> {
    async fn send(&mut self) {
        if self.count == MAX_SENTENCES || self.speaker.left == 0 || self.pending.trim().is_empty() {
            return;
        }
        let start = self.model.kernel.uptime_us();
        let sentence = checked(&self.pending, &self.model.access, self.telling, self.input);
        self.timing.check_ms += self.model.kernel.uptime_us().saturating_sub(start) as f64 / 1000.0;
        let name = self.model.access.model(self.model.provider);
        if let Some(sentence) = sentence
            && self.speaker.say(name, sentence).await
        {
            self.count += 1;
        }
    }
}
