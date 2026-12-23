//! Check quantities against the hydrated cards, not every search candidate.
//! This checks support for a value, not the meaning of the surrounding prose.

use std::collections::{HashMap, HashSet};

use akash_cards::{Fault, check_view, library};
use akash_figures::{Reading, Window};
use akash_proto::{CardKind, DrillTarget, Importance, ItemBody, ItemKind, Metric, Unit, ViewSpec};
use chrono::{DateTime, Datelike, Timelike};
use serde_json::Value;
use unicode_segmentation::UnicodeSegmentation;

use super::prompt;
use crate::{gather::Selection, intent::Day};

mod claims;
use claims::{Claim, claims};

#[derive(Default)]
struct Facts(HashSet<Claim>);

impl Facts {
    fn number(&mut self, value: f64, unit: &str) {
        self.0.insert(Claim::number(value, ""));
        if !unit.is_empty() {
            self.0.insert(Claim::number(value, unit));
        }
    }

    fn timestamp(&mut self, day: Day, ms: i64) {
        let local = ms.saturating_add(i64::from(day.offset) * 60_000);
        if let Some(date) = DateTime::from_timestamp_millis(local) {
            for year in [Some(date.year()), None] {
                self.0.insert(Claim::Date(year, date.month(), date.day()));
            }
            self.0
                .insert(Claim::Day(date.weekday().to_string().to_lowercase()));
            self.0.insert(Claim::Clock(date.hour(), date.minute()));
        }
        let distance = day.distance(ms);
        self.0
            .insert(Claim::number(distance.unsigned_abs() as f64, "days"));
        match distance {
            -1 => self.0.insert(Claim::Day("yesterday".into())),
            0 => self.0.insert(Claim::Day("today".into())),
            1 => self.0.insert(Claim::Day("tomorrow".into())),
            _ => false,
        };
    }

    fn metric(&mut self, m: &Metric, day: Day, window: Window) {
        let Some(reading) = Reading::of(m, window) else {
            return;
        };
        let unit = match &m.unit {
            Unit::Currency { code } => code.as_str(),
            Unit::Percent => "%",
            Unit::Hours => "h",
            Unit::Minutes => "min",
            Unit::Rating { out_of } => {
                self.number(f64::from(*out_of), "");
                ""
            }
            Unit::Count => "",
        };
        // Neither a whole-history story nor a peak in a different window
        // supports a claim about the days on this card.
        self.0.insert(Claim::number(f64::from(window.days), "days"));
        self.timestamp(day, reading.from_ms);
        self.timestamp(day, reading.to_ms);
        for mark in [reading.best, reading.worst].into_iter().flatten() {
            self.timestamp(day, mark.at_ms);
            self.number(mark.value, unit);
            self.prose(&mark.text.to_string());
        }
        if let Some(goal) = m.goal {
            self.number(goal, unit);
        }
        if let Ok(change) = reading.change {
            self.prose(&change.to_string());
            self.number(change.now, unit);
            self.number(change.before, unit);
            self.0.insert(Claim::number(change.days as f64, "days"));
        }
        let value = reading.value;
        self.number(value, unit);
        self.prose(&reading.text.to_string());
        let precision = match m.unit {
            Unit::Currency { .. } => 100.0,
            Unit::Count => 1.0,
            _ => 10.0,
        };
        self.number((value * precision).round() / precision, unit);
        let previous = window.ending(window.ended_days_ago.saturating_add(window.days));
        if let Some(before) = Reading::of(m, previous) {
            self.number(before.value, unit);
            self.prose(&before.text.to_string());
            self.number((value - before.value).abs(), unit);
            if before.value != 0.0 {
                let change = (100.0 * (value - before.value) / before.value).abs();
                self.number(change.round(), "%");
                self.number((change * 10.0).round() / 10.0, "%");
            }
        }
    }

    fn prose(&mut self, text: &str) {
        self.0.extend(claims(text).filter_map(|(_, value)| value));
    }

    fn shown(view: &ViewSpec, selection: &Selection, input: &Value) -> Self {
        let mut facts = Self::default();
        if let Some(request) = input["request"].as_str() {
            facts.prose(request);
        }
        let day = selection.day;
        let mut counts = HashMap::new();
        let (mut unread, mut replies, mut important) = (0, 0, 0);
        let (mut done, mut overdue, mut due) = (0, 0, 0);
        let mut total = 0;
        for card in &view.cards {
            if !card.items.is_empty() {
                facts.number(card.items.len() as f64, "");
            }
            for item in &card.items {
                if let Some(row) = input["items"]
                    .as_array()
                    .and_then(|items| items.iter().find(|row| row["id"] == item.id.as_str()))
                {
                    let descriptions = row["facts"]
                        .as_object()
                        .into_iter()
                        .flat_map(|f| f.values());
                    for value in [&row["title"], &row["extract"]]
                        .into_iter()
                        .chain(descriptions)
                    {
                        if let Some(text) = value.as_str() {
                            facts.prose(text);
                        }
                    }
                }
                total += 1;
                *counts.entry(item.kind()).or_insert(0) += 1;
                facts.timestamp(day, item.created_ms);
                facts.timestamp(day, item.updated_ms);
                match &item.body {
                    ItemBody::Email(m) => {
                        unread += i32::from(m.unread);
                        replies += i32::from(m.needs_reply);
                        important += i32::from(m.importance == Importance::High);
                        facts.timestamp(day, m.sent_ms);
                    }
                    ItemBody::Event(e) => {
                        facts.timestamp(day, e.start_ms);
                        facts.timestamp(day, e.end_ms);
                    }
                    ItemBody::Todo(t) => {
                        done += i32::from(t.done);
                        if let Some(ms) = t.due_ms {
                            facts.timestamp(day, ms);
                            overdue += i32::from(!t.done && day.distance(ms) < 0);
                            due += i32::from(!t.done && day.distance(ms) == 0);
                        }
                    }
                    ItemBody::Metric(m) => {
                        facts.metric(m, day, Window::of(card, prompt::now(day)));
                    }
                    ItemBody::Media(m) => {
                        facts.number(m.width.into(), "");
                        facts.number(m.height.into(), "");
                    }
                    ItemBody::File(f) => {
                        facts.number(f.size_bytes as f64, "");
                        if let Some(pages) = f.pages {
                            facts.number(pages.into(), "");
                        }
                    }
                    ItemBody::Note(_) => {}
                }
            }
        }
        facts.number(f64::from(total), "");
        if counts.contains_key(&ItemKind::Email) {
            for count in [unread, replies, important] {
                facts.number(f64::from(count), "");
            }
        }
        if let Some(todos) = counts.get(&ItemKind::Todo) {
            for count in [done, todos - done, overdue, due] {
                facts.number(f64::from(count), "");
            }
        }
        for count in counts.into_values() {
            facts.number(f64::from(count), "");
        }
        facts
    }
}

pub(super) fn check(
    mut view: ViewSpec,
    selection: &Selection,
    input: &Value,
    last_attempt: bool,
) -> Result<ViewSpec, Vec<Fault>> {
    let facts = Facts::shown(&view, selection, input);
    let mut faults = Vec::new();
    let mut clean = |at: &str, text: &str| {
        let mut kept = String::new();
        for sentence in text.split_sentence_bounds() {
            if let Some((raw, _)) = claims(sentence)
                .find(|(_, value)| value.as_ref().is_none_or(|v| !facts.0.contains(v)))
            {
                faults.push(Fault {
                    at: at.into(),
                    problem: format!("Unsupported number or date: {raw}. Use only facts for shown items or omit this sentence."),
                });
            } else {
                kept.push_str(sentence);
            }
        }
        let kept = kept.trim();
        (!kept.is_empty()).then(|| kept.to_owned())
    };
    view.title = clean("title", &view.title).unwrap_or_else(|| {
        let kind = view
            .cards
            .iter()
            .find(|card| !card.items.is_empty())
            .map(|c| c.kind);
        library()
            .iter()
            .find(|c| Some(c.kind) == kind)
            .map_or("Items", |c| c.name)
            .into()
    });
    view.summary = view.summary.and_then(|s| clean("summary", &s));
    for (i, card) in view.cards.iter_mut().enumerate() {
        card.title = card
            .title
            .take()
            .and_then(|s| clean(&format!("cards[{i}].title"), &s));
        card.note = card
            .note
            .take()
            .and_then(|s| clean(&format!("cards[{i}].note"), &s));
        if let Some(DrillTarget::Ask { request }) = &card.drill {
            card.drill = clean(&format!("cards[{i}].drill.request"), request)
                .map(|request| DrillTarget::Ask { request });
        }
    }
    view.followups = view
        .followups
        .into_iter()
        .enumerate()
        .filter_map(|(i, text)| clean(&format!("followups[{i}]"), &text))
        .collect();
    if !faults.is_empty() {
        if !last_attempt {
            return Err(faults);
        }
        view.cards
            .retain(|c| c.kind != CardKind::Answer || c.note.is_some());
        check_view(&view)?;
    }
    Ok(view)
}
