use akash_cards::{MAX_CARDS, MAX_TITLE, plain_text, variant};
use akash_proto::{
    CardKind, CardPlan, DrillTarget, Emphasis, Glance, Importance, Item, ItemBody, ItemKind,
    Layout, Metric, Rollup, Unit, ViewPlan,
};

use crate::{
    gather::Selection,
    intent::{Day, Intent, Scope},
};

struct Group<'a> {
    kind: ItemKind,
    items: Vec<&'a Item>,
}

impl Selection {
    fn groups(&self) -> Vec<Group<'_>> {
        let mut groups: Vec<Group<'_>> = vec![];
        for hit in &self.hits {
            let item = &hit.item;
            let kind = item.kind();
            if let Some(group) = groups.iter_mut().find(|g| g.kind == kind) {
                group.items.push(item);
            } else {
                groups.push(Group {
                    kind,
                    items: vec![item],
                });
            }
        }
        groups
    }

    pub fn plan(&self) -> Option<ViewPlan> {
        let groups = self.groups();
        let first = groups.first()?;
        let q = &self.intent;
        let mut cards = vec![];
        for group in &groups {
            let mut remaining = group.items.as_slice();
            while !remaining.is_empty() && cards.len() < MAX_CARDS {
                let emphasis = match cards.len() {
                    0 => Emphasis::Hero,
                    1 | 2 => Emphasis::Regular,
                    _ => Emphasis::Quiet,
                };
                let card = card(q, group.kind, remaining, emphasis);
                remaining = &remaining[card.items.len()..];
                cards.push(card);
                if groups.len() > 1 {
                    break;
                }
            }
        }
        let layout = match cards.len() {
            1 if first.kind == ItemKind::Media => Layout::Gallery,
            1 => Layout::Focus,
            _ if groups.len() == 1 => Layout::Column,
            2 => Layout::Split,
            _ => Layout::Board,
        };
        let title = match q.scope {
            Scope::Briefing if q.has("tomorrow") => "Tomorrow".into(),
            Scope::Briefing if q.has("week") => "The week ahead".into(),
            Scope::Briefing => "Today".into(),
            Scope::Launch => "Launch overview".into(),
            Scope::Related => self.request.clone(),
            _ if self.hits.len() == 1 && plain_text(&first.items[0].title, MAX_TITLE) => {
                first.items[0].title.clone()
            }
            _ if groups.len() == 1 => title(q, first.kind).into(),
            _ if groups.len() == 2 => format!(
                "{} and {}",
                title(q, first.kind),
                title(q, groups[1].kind).to_lowercase()
            ),
            _ => "At a glance".into(),
        };
        Some(ViewPlan {
            title,
            summary: Some(self.summary(&groups, false)),
            layout,
            cards,
            followups: self.followups(first.kind),
        })
    }

    pub fn glance(mut self, seq: u32) -> Glance {
        let groups = self.groups();
        let headline = groups.first().map(|_| self.summary(&groups, true));
        let suggestions = groups.first().map_or_else(
            || {
                vec![
                    "What needs me today?".into(),
                    "Show my files".into(),
                    "Recent photos".into(),
                ]
            },
            |g| self.followups(g.kind),
        );
        let detail = self.hits.first().and_then(|h| {
            let title = &h.item.title;
            (plain_text(title, MAX_TITLE) && !headline.as_ref().is_some_and(|s| s.contains(title)))
                .then(|| title.clone())
        });
        self.hits.truncate(5);
        Glance {
            seq,
            headline,
            detail,
            hits: self.hits,
            suggestions,
            took_us: 0,
        }
    }

    fn summary(&self, groups: &[Group<'_>], compact: bool) -> String {
        let mut lines = vec![];
        for group in groups.iter().take(if compact { 1 } else { 3 }) {
            lines.push(group.summary(&self.intent, self.day, compact || groups.len() > 1));
        }
        let line = lines.join(". ");
        if !plain_text(&line, 278) || (compact && line.chars().count() > 100) {
            return format!("{} matching items", self.hits.len());
        }
        if compact { line } else { format!("{line}.") }
    }

    fn followups(&self, kind: ItemKind) -> Vec<String> {
        let q = &self.intent;
        let mut prompts = vec![];
        if kind == ItemKind::Metric {
            let label = &self.hits[0].item.title;
            if plain_text(label, MAX_TITLE) {
                let days = if q.days < 30 { 30 } else { 7 };
                prompts.push(format!("Chart {label} for the last {days} days"));
                if q.days != 90 {
                    prompts.push(format!("Show {label} over 90 days"));
                }
            }
        }
        let choices: &[&str] = match kind {
            ItemKind::Email => &[
                "Which emails need a reply?",
                "Show unread mail",
                "Important emails",
                "Show my tasks",
            ],
            ItemKind::Todo => &[
                "Show overdue tasks",
                "What's due today?",
                "Show my agenda",
                "All tasks",
            ],
            ItemKind::Event => &[
                "My agenda this week",
                "What's next on my calendar?",
                "Tasks due today",
            ],
            ItemKind::Metric => &[
                "Show all metrics",
                "Compare preorders and revenue",
                "Chart my sleep",
            ],
            ItemKind::Media => &["Show all photos", "Show recent files", "My notes"],
            ItemKind::File => &[
                "Show my presentations",
                "All documents",
                "Recent notes",
                "Show photos",
            ],
            ItemKind::Note => &["Show all notes", "Recent files", "My tasks", "My calendar"],
        };
        prompts.extend(choices.iter().map(|s| (*s).to_owned()));
        prompts.retain(|s| !s.eq_ignore_ascii_case(&self.request));
        prompts.truncate(3);
        prompts
    }
}

fn title(q: &Intent, kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Email if q.has("reply") => "Waiting for a reply",
        ItemKind::Email if q.has("unread") => "Unread mail",
        ItemKind::Email if q.has("important") || q.scope == Scope::Briefing => "Important mail",
        ItemKind::Email => "Inbox",
        ItemKind::Metric if q.chart() => "Trends",
        ItemKind::Metric => "Metrics",
        ItemKind::Todo if q.has("overdue") => "Overdue tasks",
        ItemKind::Todo => "Tasks",
        ItemKind::Note => "Notes",
        ItemKind::File => "Files",
        ItemKind::Media => "Photos",
        ItemKind::Event => "Agenda",
    }
}

fn card(q: &Intent, kind: ItemKind, items: &[&Item], emphasis: Emphasis) -> CardPlan {
    use CardKind::*;
    let n = items.len();
    let (card_kind, style) = match kind {
        ItemKind::Email if n == 1 => (Email, "letter"),
        ItemKind::Email if n <= 8 && !q.has("all") => (Email, "digest"),
        ItemKind::Email => (Email, "inbox"),
        ItemKind::Metric if q.chart() && n > 1 => (Chart, "compare"),
        ItemKind::Metric if q.chart() && q.any(&["bar", "bars"]) => (Chart, "bars"),
        ItemKind::Metric if q.chart() => (Chart, "line"),
        ItemKind::Metric if n > 1 => (Metric, "strip"),
        ItemKind::Metric if matches!(&items[0].body, ItemBody::Metric(m) if m.goal.is_some()) => {
            (Metric, "goal")
        }
        ItemKind::Metric => (Metric, "stat"),
        ItemKind::Media if n == 1 => (Media, "lightbox"),
        ItemKind::Media if n <= 12 && !q.terms.is_empty() => (Media, "filmstrip"),
        ItemKind::Media => (Media, "grid"),
        ItemKind::Todo if n == 1 => (Todo, "task"),
        ItemKind::Todo if n >= 5 || q.scope == Scope::Briefing => (Todo, "grouped"),
        ItemKind::Todo => (Todo, "checklist"),
        ItemKind::Note if n == 1 => (Note, "page"),
        ItemKind::Note => (Note, "stack"),
        ItemKind::File if n == 1 => (File, "preview"),
        ItemKind::File
            if n <= 8
                && items
                    .iter()
                    .any(|i| matches!(&i.body, ItemBody::File(f) if f.cover.is_some())) =>
        {
            (File, "covers")
        }
        ItemKind::File => (File, "list"),
        ItemKind::Event if n == 1 => (Agenda, "event"),
        ItemKind::Event if q.has("week") || n > 4 => (Agenda, "week"),
        ItemKind::Event => (Agenda, "timeline"),
    };
    let def = akash_cards::library()
        .iter()
        .find(|c| c.kind == card_kind)
        .expect("built-in card");
    let count = n.min(def.accepts.max);
    debug_assert!(variant(card_kind, Some(style), count).is_some());
    let drill = match card_kind {
        Metric if n == 1 && plain_text(&items[0].title, MAX_TITLE) => DrillTarget::Ask {
            request: format!("Chart {} for {} days", items[0].title, q.days),
        },
        _ if q.scope == Scope::Item => DrillTarget::Related {
            id: items[0].id.clone(),
        },
        _ => DrillTarget::from(&items[0].id),
    };
    CardPlan {
        kind: card_kind,
        variant: Some(style.into()),
        emphasis,
        title: (n > 1).then(|| title(q, kind).into()),
        note: None,
        items: items.iter().take(count).map(|i| i.id.clone()).collect(),
        window_days: (kind == ItemKind::Metric).then_some(q.days),
        window_ended_days_ago: None,
        drill: Some(drill),
    }
}

fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

impl Group<'_> {
    fn summary(&self, q: &Intent, day: Day, compact: bool) -> String {
        let n = self.items.len();
        let first = self.items[0];
        match &first.body {
            ItemBody::Email(_) => {
                let replies = self
                    .items
                    .iter()
                    .filter(|i| matches!(&i.body, ItemBody::Email(m) if m.needs_reply))
                    .count();
                let unread = self
                    .items
                    .iter()
                    .filter(|i| matches!(&i.body, ItemBody::Email(m) if m.unread))
                    .count();
                let important = self.items.iter().all(
                    |i| matches!(&i.body, ItemBody::Email(m) if m.importance == Importance::High),
                );
                let label = if important {
                    "important email"
                } else {
                    "email"
                };
                if q.has("unread") && !q.has("reply") {
                    count(unread, "unread email")
                } else if replies == n || compact && replies > 0 && !q.has("important") {
                    format!(
                        "{} need{} a reply",
                        count(replies, "email"),
                        if replies == 1 { "s" } else { "" }
                    )
                } else if replies == 0 {
                    format!("{}, {unread} unread", count(n, label))
                } else {
                    format!(
                        "{}, {replies} need{} a reply",
                        count(n, label),
                        if replies == 1 { "s" } else { "" }
                    )
                }
            }
            ItemBody::Todo(_) => {
                let mut due = 0;
                let mut late = 0;
                let mut open = 0;
                for item in &self.items {
                    if let ItemBody::Todo(t) = &item.body
                        && !t.done
                    {
                        open += 1;
                        if let Some(ms) = t.due_ms {
                            let distance = day.distance(ms);
                            due += usize::from(distance == 0);
                            late += usize::from(distance < 0);
                        }
                    }
                }
                if open == 0 {
                    count(n, "completed task")
                } else if late == n {
                    count(late, "overdue task")
                } else if due == n {
                    format!("{} due today", count(due, "task"))
                } else if q.has("tomorrow") {
                    format!("{} due tomorrow", count(open, "task"))
                } else {
                    format!(
                        "{} open, {late} overdue and {due} due today",
                        count(open, "task")
                    )
                }
            }
            ItemBody::Event(event) => {
                let when = match day.distance(event.start_ms) {
                    0 => "today".into(),
                    1 => "tomorrow".into(),
                    -1 => "yesterday".into(),
                    d if d > 1 => format!("in {d} days"),
                    d => format!("{} days ago", -d),
                };
                let time = day.time(event.start_ms);
                if n == 1 {
                    format!("Starts {when} at {time}")
                } else {
                    format!("{}, first {when} at {time}", count(n, "event"))
                }
            }
            ItemBody::Metric(_) => {
                let mut values = vec![];
                for item in self.items.iter().take(if compact { 1 } else { 3 }) {
                    if let ItemBody::Metric(metric) = &item.body
                        && let Some(value) = reading(metric, q.days, 0)
                    {
                        let name = if plain_text(&item.title, 40) {
                            &item.title
                        } else {
                            "Value"
                        };
                        let mut line = format!("{name}: {}", display(value, &metric.unit));
                        if n == 1
                            && !compact
                            && let Some(previous) = reading(metric, q.days, 1)
                            && previous > 0.0
                        {
                            let diff = 100.0 * (value - previous) / previous;
                            if diff.is_finite() && diff.abs() >= 0.5 {
                                let direction = if diff > 0.0 { "up" } else { "down" };
                                line.push_str(&format!(
                                    ", {direction} {:.0}% on the prior period",
                                    diff.abs()
                                ));
                            }
                        }
                        values.push(line);
                    }
                }
                let window = if q.days == 1 {
                    "Today".into()
                } else {
                    format!("{} days", q.days)
                };
                format!("{window} - {}", values.join("; "))
            }
            ItemBody::Media(m)
                if m.album.is_some()
                    && self.items.iter().all(
                        |it| matches!(&it.body, ItemBody::Media(other) if other.album == m.album),
                    ) =>
            {
                let album = m.album.as_deref().unwrap_or_default();
                if plain_text(album, 64) {
                    format!("{} in {album}", count(n, "photo"))
                } else {
                    count(n, "photo")
                }
            }
            ItemBody::Media(_) => count(n, "photo"),
            ItemBody::File(f) if n == 1 && f.pages.is_some() => {
                let label = if f.format.to_lowercase().contains("deck") {
                    "slide"
                } else {
                    "page"
                };
                count(f.pages.unwrap_or_default() as usize, label)
            }
            ItemBody::File(_) => count(n, "file"),
            ItemBody::Note(_) => count(n, "note"),
        }
    }
}

pub(crate) fn reading(metric: &Metric, days: u16, period: usize) -> Option<f64> {
    let width = (i64::from(days) * 86_400_000)
        .checked_div(metric.step_ms)?
        .max(1) as usize;
    let end = metric
        .points
        .len()
        .checked_sub(period.checked_mul(width)?)?;
    if period > 0 && end < width {
        return None;
    }
    let points = &metric.points[end.saturating_sub(width)..end];
    let last = points.last()?;
    let sum = || points.iter().map(|p| p.value).sum::<f64>();
    Some(match metric.rollup {
        Rollup::Mean => sum() / points.len() as f64,
        Rollup::Last => last.value,
        Rollup::Sum => sum(),
    })
}

fn display(value: f64, unit: &Unit) -> String {
    match unit {
        Unit::Count => format!("{value:.0}"),
        Unit::Percent => format!("{value:.1}%"),
        Unit::Currency { code } if code == "USD" => format!("${value:.0}"),
        Unit::Currency { code } => format!("{value:.2} {code}"),
        Unit::Hours => format!("{value:.1} h"),
        Unit::Minutes => format!("{value:.0} min"),
        Unit::Rating { out_of } => format!("{value:.1}/{out_of}"),
    }
}
