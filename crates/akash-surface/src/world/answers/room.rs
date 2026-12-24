//! How much room an answer takes. The world has to know before anything is drawn.

use akash_proto::{Card, Item, ItemBody, Layout, Room, ViewSpec};

use super::{NARROW, proof};
use crate::world::layout::{ASIDE, COLUMN_GAP, READING};

/// As wide as anything gets beside a project.
pub const WIDE: f64 = 1136.0;
/// A heading that is a sentence, and the text below it.
pub const SENTENCE: f64 = 832.0;

/// Answers stand side by side as soon as each of them can be read there.
pub fn column(ground: f64) -> f64 {
    let ground = ground + COLUMN_GAP;
    let across = (ground / (READING + COLUMN_GAP)).floor().max(1.0);
    (ground / across - COLUMN_GAP).floor()
}

/// How wide an answer is in its column. It fills one that can have another beside it, so
/// that the next answer stands in line with this one.
pub fn within(column: f64, width: f64) -> f64 {
    if width > ASIDE && column < WIDE + COLUMN_GAP {
        column.min(WIDE)
    } else {
        width.min(column)
    }
}

pub fn width(view: &ViewSpec) -> f64 {
    if spoken(view) == Some(Room::Long) {
        return WIDE;
    }
    if let Some(evidence) = &view.evidence {
        return proof::width(evidence);
    }
    let widest = view.cards.iter().map(room).fold(0.0, f64::max);
    match (view.cards.len(), view.layout) {
        (0 | 1, _) | (_, Layout::Column) => widest.max(NARROW),
        (_, Layout::Focus) => widest.max(SENTENCE),
        _ => WIDE,
    }
}

/// The width at which a card is easy to read when it stands alone.
fn room(card: &Card) -> f64 {
    let items = card.items.len();
    match card.variant.as_str() {
        "digest" if items == 1 => 576.0,
        "digest" if items == 2 => 900.0,
        "digest" => WIDE,
        "inbox" | "list" if items >= 15 => WIDE,
        "lightbox" => WIDE,
        "letter" => 868.0,
        "timeline" => SENTENCE,
        "week" if items > 3 => 1056.0,
        "event" => 704.0,
        // One width for every number, so that asking on about it moves nothing.
        "stat" | "goal" | "line" | "bars" | "strip" | "compare" => 920.0,
        "stack" if items == 1 => 440.0,
        "stack" if items > 4 || items == 3 => 992.0,
        "stack" | "task" | "preview" | "headline" | "brief" => 704.0,
        "grid" | "filmstrip" => WIDE,
        "covers" => 992.0,
        _ => 832.0,
    }
}

/// How high a card will be, roughly. It decides where there is room for it.
pub fn height(card: &Card) -> f64 {
    let items = card.items.len() as f64;
    let rows = |of: f64| (items / of).ceil();
    let text = |item: Option<&Item>| match item.map(|item| &item.body) {
        Some(ItemBody::Email(mail)) => mail.text.len() as f64,
        Some(ItemBody::Note(note)) => note.text.len() as f64,
        _ => 0.0,
    };
    match card.variant.as_str() {
        "digest" => 60.0 + 180.0 * items,
        "letter" | "page" => (120.0 + text(card.items.first()) / 75.0 * 30.0).min(720.0),
        "grid" if items > 6.0 => 510.0,
        "covers" => 240.0 * rows(4.0),
        "stack" => 200.0 * rows(3.0),
        "lightbox" => 530.0,
        "line" | "bars" | "stat" | "goal" => 330.0,
        "compare" => 104.0 + 113.0 * items,
        "grid" | "filmstrip" => 340.0,
        "preview" => 260.0,
        "event" => 300.0,
        "timeline" if items <= 4.0 => 40.0 + 90.0 * items,
        "timeline" | "week" => 40.0 + 70.0 * items.min(9.0),
        "headline" | "brief" => 80.0 + card.note.as_ref().map_or(0.0, |it| it.len() as f64 / 3.0),
        "grouped" => 180.0 + 44.0 * items,
        _ => 100.0 + 48.0 * items.min(12.0),
    }
}

/// How much somebody may say about it.
fn spoken(view: &ViewSpec) -> Option<Room> {
    view.words.as_ref().map(|words| words.room)
}

pub fn tall(view: &ViewSpec) -> f64 {
    let shown = shown(view);
    220.0
        + match spoken(view) {
            None => shown,
            Some(Room::Short) => 120.0 + shown,
            Some(Room::Long) => shown.max(540.0),
        }
}

fn shown(view: &ViewSpec) -> f64 {
    if let Some(evidence) = &view.evidence {
        return proof::height(evidence);
    }
    let all = view.cards.iter().map(height);
    if columns(view) == 1 {
        all.sum()
    } else {
        all.clone().fold(0.0, f64::max).max(all.sum::<f64>() * 0.6)
    }
}

pub fn columns(view: &ViewSpec) -> usize {
    match view.layout {
        Layout::Split | Layout::Board | Layout::Gallery if view.cards.len() > 1 => 2,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_window_has_room_for_two_answers_beside_each_other() {
        let across = |ground: f64| ((ground + COLUMN_GAP) / (column(ground) + COLUMN_GAP)) as usize;
        assert_eq!([1188.0, 1336.0, 1781.0, 3192.0].map(across), [1, 1, 2, 3]);
        let second = 1781.0 - column(1781.0) - COLUMN_GAP;
        let differs = (column(second) - column(1781.0)).abs();
        assert!(differs <= 1.0, "the next one is as wide");
        assert_eq!(
            [704.0, WIDE].map(|width| within(column(1781.0), width)),
            [870.0; 2]
        );
        assert_eq!(within(column(1336.0), 704.0), 704.0, "alone in its row");
        assert_eq!(
            within(column(1781.0), 440.0),
            440.0,
            "small enough to stand aside"
        );
    }
}
