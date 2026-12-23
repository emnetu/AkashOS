use std::cmp::Ordering;

use akash_cards::{MAX_TITLE, plain_text, word_score};
use akash_fs::AkashFs;
use akash_proto::{
    Ask, DrillTarget, Hit, Importance, Item, ItemBody, ItemKind, Person, Relation, Unit,
};

use crate::intent::{Day, Intent, Scope, words};

pub(crate) struct Selection {
    pub request: String,
    pub day: Day,
    pub intent: Intent,
    pub hits: Vec<Hit>,
}

impl Selection {
    pub fn gather(fs: &AkashFs, ask: &Ask, day: Day) -> akash_fs::Result<Option<Self>> {
        let target = match ask {
            Ask::Request { request }
            | Ask::Drill {
                target: DrillTarget::Ask { request },
            } => {
                return Self::search(fs, request, day, false).map(Some);
            }
            Ask::Drill { target } => target,
        };
        let (key, scope) = match target {
            DrillTarget::Item { id } => (id, Scope::Item),
            DrillTarget::Related { id } => (id, Scope::Related),
            DrillTarget::Ask { .. } => unreachable!(),
        };
        let Some(item) = fs.get(key)? else {
            return Ok(None);
        };
        let mut intent = Intent::parse("", false);
        intent.scope = scope;
        let title = if plain_text(&item.title, MAX_TITLE - 12) {
            &item.title
        } else {
            "this item"
        };
        let (request, hits) = if scope == Scope::Item {
            (
                format!("Open {title}"),
                vec![Hit {
                    item,
                    score: 1.0,
                    why: None,
                }],
            )
        } else {
            let mut hits = fs.related(key, 16)?;
            hits.retain(|hit| hit.item.id != *key);
            (format!("Related to {title}"), hits)
        };
        Ok(Some(Self {
            request,
            day,
            intent,
            hits,
        }))
    }

    pub fn search(fs: &AkashFs, request: &str, day: Day, partial: bool) -> akash_fs::Result<Self> {
        let intent = Intent::parse(request, partial);
        let hits = fs.find(&intent.query())?;
        Ok(Self::select(request, day, intent, hits))
    }

    pub fn select(request: &str, day: Day, intent: Intent, mut hits: Vec<Hit>) -> Self {
        let mut best = 0.0_f32;
        hits.retain_mut(|hit| {
            let item = &hit.item;
            if !accepts(&intent, day, item) {
                return false;
            }
            let score = relevance(&intent, hit);
            if score <= 0.0 {
                return false;
            }
            best = best.max(score);
            hit.score = score.min(1.0);
            true
        });
        if intent.scope == Scope::Search && !intent.terms.is_empty() && intent.kinds.len() <= 1 {
            hits.retain(|h| h.score >= best * 0.6);
        }
        hits.sort_by(|a, b| order(&intent, a, b));
        if intent.has("next")
            && intent.kinds == [ItemKind::Event]
            && !intent.any(&["week", "day", "month"])
        {
            hits.truncate(1);
        }
        Self {
            request: request.to_owned(),
            day,
            intent,
            hits,
        }
    }
}

fn accepts(q: &Intent, day: Day, item: &Item) -> bool {
    if !q.kinds.is_empty() && !q.kinds.contains(&item.kind()) {
        return false;
    }
    let brief = q.scope == Scope::Briefing;
    let launch = q.scope == Scope::Launch;
    match &item.body {
        ItemBody::Email(m) => {
            if brief || launch {
                return m.needs_reply || m.importance == Importance::High;
            }
            (!q.has("reply") || m.needs_reply)
                && (!q.has("unread") || m.unread)
                && (!q.has("important") || m.importance == Importance::High)
                && (!q.any(&["attachment", "attachments"])
                    || item
                        .links
                        .iter()
                        .any(|l| l.relation == Relation::Attachment))
                && q.date_matches(day.distance(m.sent_ms), false)
        }
        ItemBody::Todo(t) => {
            if t.done != (q.has("done") && !q.has("get") && !brief)
                && !(q.has("all") && !q.any(&["overdue", "due", "unfinished", "done", "today"]))
            {
                return false;
            }
            if q.has("important") && !brief && t.priority != Importance::High {
                return false;
            }
            let due = t.due_ms.map(|ms| day.distance(ms));
            if brief {
                return due
                    .is_some_and(|d| (!q.has("tomorrow") && d < 0) || q.date_matches(d, true));
            }
            if q.has("overdue") {
                return due.is_some_and(|d| d < 0 || (q.has("today") && d == 0));
            }
            if q.any(&[
                "today",
                "tomorrow",
                "yesterday",
                "day",
                "week",
                "month",
                "upcoming",
            ]) {
                return due.is_some_and(|d| q.date_matches(d, true));
            }
            !q.has("due") || due.is_some()
        }
        ItemBody::Event(e) => {
            (!q.has("next") || e.end_ms > day.now) && q.date_matches(day.distance(e.start_ms), true)
        }
        ItemBody::Metric(m) => !m.points.is_empty(),
        _ => q.date_matches(day.distance(item.updated_ms), false),
    }
}

fn order(q: &Intent, a: &Hit, b: &Hit) -> Ordering {
    let (x, y) = (&a.item, &b.item);
    let score = b.score.total_cmp(&a.score);
    if q.kinds.is_empty() {
        return score.then(y.updated_ms.cmp(&x.updated_ms));
    }
    let rank = |item: &Item| q.kinds.iter().position(|&k| k == item.kind());
    let group = rank(x).cmp(&rank(y));
    let by_content = match (&x.body, &y.body) {
        (ItemBody::Email(l), ItemBody::Email(r)) if !q.has("recent") => (
            r.importance,
            r.needs_reply,
            r.unread,
            r.sent_ms,
        )
            .cmp(&(l.importance, l.needs_reply, l.unread, l.sent_ms)),
        (ItemBody::Todo(l), ItemBody::Todo(r)) => (l.done, l.due_ms.unwrap_or(i64::MAX))
            .cmp(&(r.done, r.due_ms.unwrap_or(i64::MAX)))
            .then(r.priority.cmp(&l.priority)),
        (ItemBody::Event(l), ItemBody::Event(r)) => l.start_ms.cmp(&r.start_ms),
        _ => y.updated_ms.cmp(&x.updated_ms),
    };
    // Do not let the filesystem's recency tie-break bury an urgent task.
    if q.terms.is_empty() && q.scope != Scope::Launch {
        group.then(by_content).then(score)
    } else {
        group.then(score).then(by_content)
    }
}

fn relevance(q: &Intent, hit: &Hit) -> f32 {
    let item = &hit.item;
    if q.scope == Scope::Launch {
        return match &item.body {
            ItemBody::Metric(m)
                if matches!(m.unit, Unit::Currency { .. } | Unit::Count | Unit::Percent) =>
            {
                0.9
            }
            ItemBody::Email(_) => 0.9,
            _ if keywords(item).iter().any(|w| w == "launch") => 1.0,
            _ => 0.0,
        };
    }
    if q.terms.is_empty() {
        return if q.kinds.is_empty() { 0.0 } else { 1.0 };
    }
    let labels = keywords(item);
    let body = match &item.body {
        ItemBody::Email(m) => words(&m.gist),
        ItemBody::Note(n) => words(&n.text),
        ItemBody::File(f) => words(&f.summary),
        ItemBody::Media(m) => words(&m.caption),
        ItemBody::Event(e) => e.detail.as_deref().map(words).unwrap_or_default(),
        ItemBody::Todo(t) => t.detail.as_deref().map(words).unwrap_or_default(),
        ItemBody::Metric(_) => vec![],
    };
    let mut terms: Vec<_> = q.terms.iter().map(String::as_str).collect();
    if let ItemBody::Metric(m) = &item.body {
        let wanted: Vec<_> = q.metric_terms().collect();
        if !wanted.is_empty() {
            let matches = wanted.iter().any(|&w| match w {
                "revenue" => matches!(m.unit, Unit::Currency { .. }),
                "preorders" | "visits" | "subscribers" => {
                    m.unit == Unit::Count && labels.iter().any(|l| l == w)
                }
                "conversion" => m.unit == Unit::Percent,
                "rating" => matches!(m.unit, Unit::Rating { .. }),
                _ => labels.iter().any(|l| l == w),
            });
            return if matches { 1.0 } else { 0.0 };
        }
    } else if q.kinds.len() > 1 {
        terms.retain(|t| !q.metric_terms().any(|m| m == *t));
        if terms.is_empty() {
            return 1.0;
        }
    }
    let mut matched = 0.0;
    for term in &terms {
        let best = |list: &[String]| {
            list.iter()
                .map(|w| {
                    if q.partial && !term.is_empty() && w.starts_with(term) {
                        1.0
                    } else {
                        word_score(term, w)
                    }
                })
                .fold(0.0, f32::max)
        };
        matched += best(&labels).max(best(&body) * 0.7);
    }
    if matched == 0.0 {
        // Strong semantic matches can bridge synonyms, but mere proximity in
        // embedding space is not evidence for an arbitrary sender or subject.
        return if !q.has("from") && hit.score >= 0.75 {
            hit.score * 0.5
        } else {
            0.0
        };
    }
    0.9 * matched / terms.len() as f32 + 0.1 * hit.score
}

fn keywords(item: &Item) -> Vec<String> {
    let mut labels = words(&item.title);
    labels.extend(item.tags.iter().flat_map(|s| words(s)));
    let person = |p: &Person| {
        let mut keys = words(&p.name);
        keys.extend(p.role.iter().chain(p.address.iter()).flat_map(|s| words(s)));
        keys
    };
    match &item.body {
        ItemBody::Email(m) => labels.extend(person(&m.from)),
        ItemBody::Event(e) => {
            labels.extend(e.people.iter().flat_map(person));
            labels.extend(e.place.iter().flat_map(|s| words(s)));
        }
        ItemBody::File(f) => {
            labels.extend(words(&f.format));
            labels.extend(words(&f.extension));
            labels.extend(f.author.iter().flat_map(person));
        }
        ItemBody::Media(m) => {
            labels.extend(m.album.iter().chain(m.place.iter()).flat_map(|s| words(s)))
        }
        ItemBody::Todo(t) => labels.extend(t.project.iter().flat_map(|s| words(s))),
        _ => {}
    }
    labels
}
