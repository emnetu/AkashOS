//! Check quantities against the hydrated cards, not every search candidate.
//! This checks support for a value, not the meaning of the surrounding prose.

use std::collections::{HashMap, HashSet};

use akash_cards::{Fault, check_view, library};
use akash_proto::{CardKind, DrillTarget, Importance, ItemBody, ItemKind, Metric, Unit, ViewSpec};
use chrono::{DateTime, Datelike, Timelike};
use serde_json::Value;
use unicode_segmentation::UnicodeSegmentation;

use crate::{compose::reading, gather::Selection, intent::Day};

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

    fn metric(&mut self, m: &Metric, days: u16, ago: u16) {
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
        for value in m.points.iter().map(|p| p.value).chain(m.goal) {
            self.number(value, unit);
        }
        if let Some(value) = window(m, days, ago) {
            self.0.insert(Claim::number(f64::from(days), "days"));
            self.number(value, unit);
            let precision = match m.unit {
                Unit::Currency { .. } => 100.0,
                Unit::Count => 1.0,
                _ => 10.0,
            };
            self.number((value * precision).round() / precision, unit);
            if let Some(before) = window(m, days, ago.saturating_add(days)) {
                self.number((value - before).abs(), unit);
                if before != 0.0 {
                    let change = (100.0 * (value - before) / before).abs();
                    self.number(change.round(), "%");
                    self.number((change * 10.0).round() / 10.0, "%");
                }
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
                        for point in &m.points {
                            facts.timestamp(day, point.at_ms);
                        }
                        facts.metric(
                            m,
                            card.window_days.unwrap_or(selection.intent.days),
                            card.window_ended_days_ago.unwrap_or(0),
                        );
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

fn window(m: &Metric, days: u16, ago: u16) -> Option<f64> {
    if ago.is_multiple_of(days) {
        return reading(m, days, usize::from(ago / days));
    }
    let skip = i64::from(ago) * 86_400_000 / m.step_ms;
    let end = m.points.len().checked_sub(usize::try_from(skip).ok()?)?;
    let mut truncated = m.clone();
    truncated.points.truncate(end);
    reading(&truncated, days, 0)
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
