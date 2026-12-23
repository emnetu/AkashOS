use akash_cards::{MAX_WINDOW_DAYS, word_score};
use akash_fs::Query;
use akash_proto::ItemKind;

#[derive(Clone, Copy)]
pub(crate) struct Day {
    pub now: i64,
    pub offset: i32,
}

impl Day {
    fn minutes(self, ms: i64) -> i64 {
        ms.div_euclid(60_000) + i64::from(self.offset)
    }

    pub fn distance(self, ms: i64) -> i64 {
        self.minutes(ms).div_euclid(1440) - self.minutes(self.now).div_euclid(1440)
    }

    pub fn time(self, ms: i64) -> String {
        let t = self.minutes(ms).rem_euclid(1440);
        format!("{:02}:{:02}", t / 60, t % 60)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    Search,
    Briefing,
    Launch,
    Item,
    Related,
}

pub(crate) struct Intent {
    pub scope: Scope,
    pub kinds: Vec<ItemKind>,
    pub terms: Vec<String>,
    pub days: u16,
    pub partial: bool,
    words: Vec<String>,
}

// Normalize concepts in both the question and the item's own vocabulary.
fn concept(word: &str) -> &str {
    match word {
        "emails" | "mail" | "mails" | "inbox" | "messages" | "message" | "correspondence" => {
            "email"
        }
        "replies" | "respond" | "response" | "responses" | "unanswered" | "responding"
        | "answering" | "answer" => "reply",
        "unopened" => "unread",
        "priority" | "priorities" | "urgent" | "critical" | "flagged" | "essential"
        | "pressing" => "important",
        "tasks" | "todos" | "todo" | "checklist" | "errands" | "chores" | "reminders"
        | "reminder" => "task",
        "deadlines" | "deadline" => "due",
        "late" => "overdue",
        "completed" | "finished" | "checked" => "done",
        "incomplete" | "remaining" | "outstanding" => "unfinished",
        "notes" | "jottings" | "memos" | "memo" | "journal" | "notebook" | "wrote" | "written"
        | "thoughts" => "note",
        "documents" | "document" | "files" | "docs" | "doc" => "file",
        "decks" | "presentation" | "presentations" | "slides" | "slideshow" | "keynote" => "deck",
        "sheets" | "workbook" | "spreadsheets" => "spreadsheet",
        "pdfs" => "pdf",
        "media" | "photos" | "photographs" | "photography" | "images" | "image" | "picture"
        | "pictures" | "pics" | "shot" | "shots" | "gallery" | "album" | "albums" | "snapshots" => {
            "photo"
        }
        "calendar" | "schedule" | "events" | "event" | "appointments" | "appointment"
        | "meetings" | "meeting" | "itinerary" | "plans" | "booked" => "agenda",
        "metrics" | "stats" | "statistics" | "numbers" | "kpi" | "kpis" | "analytics" => "metric",
        "charts" | "plot" | "graph" | "graphs" | "trends" | "trend" | "history" | "historical"
        | "visualize" | "visualise" | "graphing" | "trajectory" => "chart",
        "preorder" | "orders" | "ordered" => "preorders",
        "sales" | "earnings" | "income" | "money" | "earned" => "revenue",
        "visitors" | "traffic" | "pageviews" | "hits" => "visits",
        "readers" | "subscriptions" | "signups" => "subscribers",
        "conversions" => "conversion",
        "slept" | "sleeping" | "rest" => "sleep",
        "productive" | "productivity" | "focused" | "concentration" => "focus",
        "ratings" | "stars" | "reviews" => "rating",
        "brief" | "digest" | "rundown" | "overview" | "roundup" | "recap" | "summary"
        | "summarize" => "briefing",
        "week" | "weeks" | "weekly" => "week",
        "months" | "monthly" => "month",
        "days" | "daily" | "nights" => "day",
        "tonight" => "today",
        "versus" | "vs" | "comparison" | "comparing" => "compare",
        "average" | "mean" => "average",
        "recently" | "lately" | "latest" | "newest" => "recent",
        "ideas" => "idea",
        "hinges" => "hinge",
        "lamps" => "lamp",
        _ => word,
    }
}

pub(crate) fn words(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let mut tokens = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .peekable();
    let mut result = vec![];
    while let Some(word) = tokens.next() {
        let compound = match (word, tokens.peek().copied()) {
            ("e", Some("mail" | "mails")) => "email",
            ("pre", Some("order" | "orders")) => "preorders",
            ("to", Some("do" | "dos")) => "task",
            ("past", Some("due")) => "overdue",
            ("not", Some("done" | "finished" | "completed")) => "unfinished",
            ("deep", Some("work")) => "focus",
            ("floor", Some("plan")) => "floorplan",
            _ => {
                result.push(concept(word).to_owned());
                continue;
            }
        };
        tokens.next();
        result.push(compound.to_owned());
    }
    result
}

const METRICS: &[&str] = &[
    "preorders",
    "revenue",
    "visits",
    "subscribers",
    "conversion",
    "sleep",
    "focus",
    "rating",
];

fn number(word: &str) -> Option<u16> {
    match word {
        "a" | "one" => Some(1),
        "two" | "couple" => Some(2),
        "three" => Some(3),
        "four" => Some(4),
        "five" => Some(5),
        "six" => Some(6),
        "seven" => Some(7),
        "ten" => Some(10),
        "fourteen" => Some(14),
        "thirty" => Some(30),
        "ninety" => Some(90),
        _ => word.parse().ok(),
    }
}

fn window(words: &[String]) -> Option<u16> {
    for (i, word) in words.iter().enumerate() {
        let scale = match word.as_str() {
            "today" | "yesterday" | "tomorrow" => return Some(1),
            "day" => 1,
            "week" => 7,
            "fortnight" => 14,
            "month" => 30,
            "quarter" => 90,
            "year" => 365,
            _ => continue,
        };
        let count = i
            .checked_sub(1)
            .and_then(|j| number(&words[j]))
            .unwrap_or(1);
        return Some(count.saturating_mul(scale).clamp(1, MAX_WINDOW_DAYS));
    }
    None
}

fn complete(word: &mut String, partial: bool) {
    if word.len() < 2 {
        return;
    }
    let options = [
        "email",
        "mail",
        "inbox",
        "unread",
        "reply",
        "important",
        "messages",
        "overdue",
        "due",
        "todo",
        "tasks",
        "agenda",
        "calendar",
        "meetings",
        "chart",
        "graph",
        "metrics",
        "photo",
        "pictures",
        "images",
        "media",
        "notes",
        "files",
        "deck",
        "preorders",
        "presentation",
        "today",
        "tomorrow",
        "launch",
        "revenue",
        "visits",
        "sleep",
        "focus",
        "subscribers",
        "conversion",
        "rating",
    ];
    if let Some(candidate) = options.iter().find(|w| {
        (partial && w.starts_with(word.as_str()))
            || (word.len() >= 5 && word_score(word, w) == 0.72)
    }) {
        *word = concept(candidate).to_owned();
    }
}

impl Intent {
    pub fn parse(request: &str, partial: bool) -> Self {
        use ItemKind::*;
        let mut tokens = words(request);
        let len = tokens.len();
        for (i, token) in tokens.iter_mut().enumerate() {
            complete(token, partial && i + 1 == len);
        }
        let mut intent = Self {
            days: window(&tokens).unwrap_or(30),
            words: tokens,
            scope: Scope::Search,
            kinds: vec![],
            terms: vec![],
            partial,
        };
        for word in &intent.words {
            let kind = match word.as_str() {
                "email" | "reply" | "unread" | "sender" => Email,
                "task" | "due" | "overdue" | "unfinished" => Todo,
                "photo" | "video" => Media,
                "note" => Note,
                "file" | "deck" | "spreadsheet" | "pdf" => File,
                "agenda" => Event,
                "chart" | "metric" => Metric,
                _ => continue,
            };
            if !intent.kinds.contains(&kind) {
                intent.kinds.push(kind);
            }
        }
        if intent.kinds.is_empty() {
            if intent.any(METRICS) || intent.has("average") {
                intent.kinds.push(Metric);
            } else if intent.any(&[
                "when",
                "upcoming",
                "flight",
                "dentist",
                "happening",
                "meet",
                "busy",
            ]) {
                intent.kinds.push(Event);
            } else if intent.any(&["budget", "contract", "floorplan"]) {
                intent.kinds.push(File);
            } else if intent.any(&["idea", "draft"]) {
                intent.kinds.push(Note);
            } else if intent.any(&["done", "pending"]) {
                intent.kinds.push(Todo);
            } else if intent.has("launch") {
                intent.scope = Scope::Launch;
                intent.kinds = vec![Metric, Todo, Email, Event, File, Note, Media];
            } else if intent.any(&[
                "today",
                "tomorrow",
                "briefing",
                "important",
                "attention",
                "needs",
                "prioritize",
                "matters",
                "morning",
                "day",
                "week",
                "ahead",
                "catch",
                "plate",
                "tackle",
                "miss",
                "missed",
                "workload",
                "outlook",
            ]) || intent.has("should") && intent.has("do")
            {
                intent.scope = Scope::Briefing;
                intent.kinds = vec![Email, Todo, Event];
            }
        } else if !intent.kinds.contains(&Metric) && intent.has("and") && intent.any(METRICS) {
            intent.kinds.push(Metric);
        }
        if intent.scope == Scope::Search {
            intent.terms = intent
                .words
                .iter()
                .filter(|w| significant(w))
                .cloned()
                .collect();
            if intent.has("preorders") && intent.has("revenue") && !intent.any(&["and", "compare"])
            {
                intent.terms.retain(|w| w != "preorders");
            }
        }
        intent
    }

    pub fn has(&self, word: &str) -> bool {
        self.words.iter().any(|w| w == word)
    }

    pub fn any(&self, words: &[&str]) -> bool {
        self.words.iter().any(|w| words.contains(&w.as_str()))
    }

    pub fn query(&self) -> Query {
        Query {
            text: self.terms.join(" "),
            kinds: self.kinds.clone(),
            limit: 256,
            ..Query::default()
        }
    }

    pub fn metric_terms(&self) -> impl Iterator<Item = &str> {
        self.terms
            .iter()
            .map(String::as_str)
            .filter(|s| METRICS.contains(s))
    }

    pub fn chart(&self) -> bool {
        self.scope == Scope::Item
            || self.any(&[
                "chart", "bars", "bar", "line", "compare", "growth", "changed", "changing", "over",
                "since",
            ])
    }

    pub fn date_matches(&self, delta: i64, future: bool) -> bool {
        if self.has("tomorrow") {
            return delta == 1;
        }
        if self.has("yesterday") {
            return delta == -1;
        }
        if self.has("today") || self.scope == Scope::Briefing && !self.has("week") {
            return delta == 0;
        }
        if self.any(&["day", "week", "month", "fortnight", "quarter", "year"]) {
            let days = i64::from(self.days);
            if self.any(&["past", "last"]) || !future {
                return (-days < delta) && delta <= 0;
            }
            return (0..days).contains(&delta);
        }
        !future || delta >= 0
    }
}

fn significant(w: &str) -> bool {
    const FILTERS: &str = "email reply unread read important sender attachment attachments task due
        overdue unfinished pending done photo note file agenda chart metric briefing compare bars bar
        line growth change changed changing average total rate hours hour trending progress day week
        month fortnight quarter year today tomorrow yesterday recent upcoming";
    const FILLER: &str = "me my our we the an is are am was were it that this those these be to of
        in on at as about around for from with by per out and or if over since during last past next
        before after ago now yet still just what when where how which who why much many do did does
        should would could can you please has had have been got get getting see show find fetch bring
        open look up pull check browse view give list display tell take need needs needing require
        requires waiting owe attention any all only everything every top most high new sent send
        received back called related going doing time project things anything happening busy ahead there
        matter matters really quick currently left outstanding action acted";
    w.len() >= 2
        && number(w).is_none()
        && !FILTERS
            .split_ascii_whitespace()
            .chain(FILLER.split_ascii_whitespace())
            .any(|s| s == w)
}
