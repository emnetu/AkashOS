use std::collections::BTreeSet;

use akash_proto::{
    CardKind, DrillTarget, Item, ItemBody, ItemId, Provenance, Unit, VIEW_VERSION, ViewPlan,
    ViewSpec,
};

use crate::{Fault, library, variant};

pub const MAX_CARDS: usize = 8;
pub const MAX_TITLE: usize = 80;
pub const MAX_REQUEST: usize = 512;
pub const MAX_WINDOW_DAYS: u16 = 366;

// Joiners and direction marks are allowed: family emoji, Persian and Arabic need them.
fn control(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

/// Generated copy is one line of plain text, never a navigation mechanism.
pub fn plain_text(text: &str, max: usize) -> bool {
    if text.len() > max.saturating_mul(4)
        || text.trim().is_empty()
        || text.chars().count() > max
        || text.chars().any(control)
        || text.contains(['<', '>', '`'])
    {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    let markers = [
        "//", "www.", "&#", "&lt;", "&gt;", "](", "][", "**", "__", "~~",
    ];
    !markers.iter().any(|marker| lower.contains(marker))
        && !lower.trim_start().starts_with("# ")
        && !lower
            .split(|c: char| c.is_whitespace() || matches!(c, '(' | '[' | '"' | '\''))
            .any(link)
}

fn link(token: &str) -> bool {
    if let Some((scheme, _)) = token.split_once(':')
        && matches!(
            scheme,
            "http"
                | "https"
                | "mailto"
                | "tel"
                | "file"
                | "ftp"
                | "javascript"
                | "vbscript"
                | "data"
                | "blob"
        )
    {
        return true;
    }
    let host = token
        .split(['/', '?', '#', ':'])
        .next()
        .unwrap_or_default()
        .trim_end_matches(['.', ',', ')', ']', '!', ';']);
    !host.contains('@')
        && host.rsplit_once('.').is_some_and(|(name, suffix)| {
            !name.is_empty()
                && matches!(
                    suffix,
                    "com"
                        | "net"
                        | "org"
                        | "io"
                        | "dev"
                        | "co"
                        | "app"
                        | "example"
                        | "test"
                        | "invalid"
                )
        })
}

fn id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 128
        && text != "."
        && text != ".."
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn media_path(path: &str) -> bool {
    path.len() <= 256 && path.split('/').all(id)
}

/// Source text is data, not generated copy. A real letter or note may contain
/// paragraphs, addresses and literal URLs. Only typed media paths are resources.
pub fn valid_item(item: &Item) -> bool {
    if !id(item.id.as_str())
        || item.title.trim().is_empty()
        || item.title.len() > 1024
        || item.title.chars().any(|c| c != '\t' && control(c))
        || item.links.iter().any(|link| !id(link.to.as_str()))
    {
        return false;
    }
    match &item.body {
        ItemBody::Metric(metric) => {
            metric.step_ms > 0
                && !metric.points.is_empty()
                && metric.points.iter().all(|p| p.value.is_finite())
                && metric.goal.is_none_or(f64::is_finite)
                && !matches!(metric.unit, Unit::Rating { out_of: 0 })
        }
        ItemBody::Media(media) => {
            media_path(&media.blob)
                && media.width > 0
                && media.height > 0
                && media.palette.iter().all(|color| {
                    color.len() == 7
                        && color.starts_with('#')
                        && color.bytes().skip(1).all(|b| b.is_ascii_hexdigit())
                })
        }
        ItemBody::File(file) => file.cover.as_deref().is_none_or(media_path),
        ItemBody::Event(event) => event.end_ms >= event.start_ms,
        _ => true,
    }
}

#[derive(Default)]
struct Check<'a> {
    faults: Vec<Fault>,
    seen: BTreeSet<&'a ItemId>,
}

struct Fields<'a> {
    kind: CardKind,
    variant: Option<&'a str>,
    title: Option<&'a str>,
    note: Option<&'a str>,
    window_days: Option<u16>,
    window_ended_days_ago: Option<u16>,
    drill: Option<&'a DrillTarget>,
}

impl<'a> Check<'a> {
    fn fault(&mut self, at: impl Into<String>, problem: &str) {
        self.faults.push(Fault {
            at: at.into(),
            problem: problem.into(),
        });
    }

    fn text(&mut self, at: &str, text: Option<&str>, max: usize) {
        if text.is_some_and(|t| !plain_text(t, max)) {
            self.fault(
                at,
                &format!("Expected 1-{max} characters of plain text without links."),
            );
        }
    }

    fn frame(&mut self, title: &str, summary: Option<&str>, count: usize, followups: &[String]) {
        self.text("title", Some(title), MAX_TITLE);
        self.text("summary", summary, 280);
        if !(1..=MAX_CARDS).contains(&count) {
            self.fault("cards", "Expected 1-8 cards.");
        }
        if followups.len() > 3 {
            self.fault("followups", "At most three follow-ups.");
        }
        for (i, text) in followups.iter().take(3).enumerate() {
            self.text(&format!("followups[{i}]"), Some(text), 120);
        }
    }

    fn card(
        &mut self,
        index: usize,
        fields: Fields<'_>,
        items: impl ExactSizeIterator<Item = (&'a ItemId, Option<&'a Item>)>,
    ) {
        let at = format!("cards[{index}]");
        self.text(&format!("{at}.title"), fields.title, MAX_TITLE);
        self.text(&format!("{at}.note"), fields.note, 280);
        if fields.kind == CardKind::Answer && fields.note.is_none() {
            self.fault(format!("{at}.note"), "An answer needs text.");
        }
        if let Some(days) = fields.window_days
            && (!matches!(fields.kind, CardKind::Metric | CardKind::Chart)
                || !(1..=MAX_WINDOW_DAYS).contains(&days))
        {
            self.fault(
                format!("{at}.window_days"),
                "Only metrics and charts accept a window of 1-366 days.",
            );
        }
        if let Some(ago) = fields.window_ended_days_ago
            && (fields.window_days.is_none() || ago > MAX_WINDOW_DAYS)
        {
            self.fault(
                format!("{at}.window_ended_days_ago"),
                "Needs a window, and at most 366 days.",
            );
        }
        let target = match fields.drill {
            Some(DrillTarget::Ask { request }) => {
                self.text(&format!("{at}.drill.request"), Some(request), MAX_REQUEST);
                None
            }
            Some(DrillTarget::Item { id } | DrillTarget::Related { id }) => Some(id),
            None => None,
        };
        let Some(style) = variant(fields.kind, fields.variant, items.len()) else {
            if fields.variant.is_some_and(|name| {
                !library()
                    .iter()
                    .any(|c| c.kind == fields.kind && c.variants.iter().any(|v| v.id == name))
            }) {
                self.fault(format!("{at}.variant"), "Unknown variant for this card.");
            } else {
                self.fault(
                    format!("{at}.items"),
                    "Wrong number of items for this card.",
                );
            }
            return;
        };
        let mut found = target.is_none();
        for (i, (key, item)) in items.enumerate() {
            found |= target == Some(key);
            let problem = if !id(key.as_str()) {
                "Invalid item id."
            } else if !self.seen.insert(key) {
                "Repeated item id."
            } else if item.is_some_and(|it| !style.accepts.kinds.contains(&it.kind())) {
                "Wrong item kind."
            } else if item.is_some_and(|it| !valid_item(it)) {
                "Invalid item data."
            } else {
                continue;
            };
            self.fault(format!("{at}.items[{i}]"), problem);
        }
        if !found {
            self.fault(
                format!("{at}.drill.id"),
                "Drill target must belong to this card.",
            );
        }
    }

    fn finish(self) -> Result<(), Vec<Fault>> {
        if self.faults.is_empty() {
            Ok(())
        } else {
            Err(self.faults)
        }
    }
}

/// Checks what an agent wrote, before any item is read.
pub fn check_plan(plan: &ViewPlan) -> Result<(), Vec<Fault>> {
    let mut check = Check::default();
    check.frame(
        &plan.title,
        plan.summary.as_deref(),
        plan.cards.len(),
        &plan.followups,
    );
    for (i, card) in plan.cards.iter().take(MAX_CARDS).enumerate() {
        check.card(
            i,
            Fields {
                kind: card.kind,
                variant: card.variant.as_deref(),
                title: card.title.as_deref(),
                note: card.note.as_deref(),
                window_days: card.window_days,
                window_ended_days_ago: card.window_ended_days_ago,
                drill: card.drill.as_ref(),
            },
            card.items.iter().map(|key| (key, None)),
        );
    }
    check.finish()
}

/// Checks a finished view, including that each item suits its card.
pub fn check_view(view: &ViewSpec) -> Result<(), Vec<Fault>> {
    let mut check = Check::default();
    if view.version != VIEW_VERSION {
        check.fault("version", "Unsupported view version.");
    }
    if !id(&view.id) {
        check.fault("id", "Invalid view id.");
    }
    check.text("request", Some(&view.request), MAX_REQUEST);
    if let Provenance::Model { model, .. } = &view.provenance {
        check.text("provenance.model", Some(model), 128);
    }
    check.frame(
        &view.title,
        view.summary.as_deref(),
        view.cards.len(),
        &view.followups,
    );
    let mut ids = BTreeSet::new();
    for (i, card) in view.cards.iter().take(MAX_CARDS).enumerate() {
        if !id(&card.id) || !ids.insert(&card.id) {
            check.fault(format!("cards[{i}].id"), "Invalid or repeated card id.");
        }
        check.card(
            i,
            Fields {
                kind: card.kind,
                variant: Some(&card.variant),
                title: card.title.as_deref(),
                note: card.note.as_deref(),
                window_days: card.window_days,
                window_ended_days_ago: card.window_ended_days_ago,
                drill: card.drill.as_ref(),
            },
            card.items.iter().map(|item| (&item.id, Some(item))),
        );
    }
    check.finish()
}
