use akash_proto::{CardKind, ItemKind};

use crate::{Accepts, CardDef, Variant};

const fn accepts(kinds: &'static [ItemKind], min: usize, max: usize) -> Accepts {
    Accepts { kinds, min, max }
}

const fn style(id: &'static str, purpose: &'static str, accepts: Accepts) -> Variant {
    Variant {
        id,
        purpose,
        accepts,
    }
}

const NONE: &[ItemKind] = &[];
const EMAIL: &[ItemKind] = &[ItemKind::Email];
const METRIC: &[ItemKind] = &[ItemKind::Metric];
const MEDIA: &[ItemKind] = &[ItemKind::Media];
const TODO: &[ItemKind] = &[ItemKind::Todo];
const NOTE: &[ItemKind] = &[ItemKind::Note];
const FILE: &[ItemKind] = &[ItemKind::File];
const EVENT: &[ItemKind] = &[ItemKind::Event];

pub fn library() -> &'static [CardDef] {
    CARDS
}

const CARDS: &[CardDef] = &[
    CardDef {
        kind: CardKind::Answer,
        name: "Answer",
        purpose: "A short plain-text answer in the note, without items.",
        tags: &["answer", "overview", "summary", "briefing", "explain"],
        accepts: accepts(NONE, 0, 0),
        variants: &[
            style(
                "headline",
                "A single prominent takeaway.",
                accepts(NONE, 0, 0),
            ),
            style(
                "brief",
                "A short paragraph of context.",
                accepts(NONE, 0, 0),
            ),
        ],
        drill: "Ask for a more detailed view.",
    },
    CardDef {
        kind: CardKind::Email,
        name: "Email",
        purpose: "Read messages, triage the inbox and find mail that needs a reply.",
        tags: &[
            "mail",
            "email",
            "inbox",
            "reply",
            "unread",
            "messages",
            "sender",
            "important",
        ],
        accepts: accepts(EMAIL, 1, 32),
        variants: &[
            style(
                "inbox",
                "Compact sender and subject rows.",
                accepts(EMAIL, 1, 32),
            ),
            style(
                "digest",
                "Roomy summaries with reply cues.",
                accepts(EMAIL, 1, 8),
            ),
            style("letter", "One message in full.", accepts(EMAIL, 1, 1)),
        ],
        drill: "Read the message, then explore attachments and related work.",
    },
    CardDef {
        kind: CardKind::Metric,
        name: "Metric",
        purpose: "Show totals, averages, latest readings or progress towards a goal.",
        tags: &[
            "metrics",
            "numbers",
            "stats",
            "kpi",
            "total",
            "average",
            "revenue",
            "sleep",
            "preorders",
            "rating",
        ],
        accepts: accepts(METRIC, 1, 8),
        variants: &[
            style("stat", "One value and its change.", accepts(METRIC, 1, 1)),
            style(
                "strip",
                "Several values side by side.",
                accepts(METRIC, 2, 8),
            ),
            style(
                "goal",
                "One value against its target.",
                accepts(METRIC, 1, 1),
            ),
        ],
        drill: "Open the reading's history as a chart.",
    },
    CardDef {
        kind: CardKind::Chart,
        name: "Chart",
        purpose: "Plot changes over time or compare series like preorders and revenue.",
        tags: &[
            "graph", "plot", "chart", "history", "trend", "growth", "compare", "daily", "bars",
            "line",
        ],
        accepts: accepts(METRIC, 1, 4),
        variants: &[
            style("line", "One continuous trend.", accepts(METRIC, 1, 1)),
            style(
                "bars",
                "Individual intervals for one series.",
                accepts(METRIC, 1, 1),
            ),
            style(
                "compare",
                "Aligned small multiples with independent units.",
                accepts(METRIC, 2, 4),
            ),
        ],
        drill: "Inspect a single series or ask for a different time window.",
    },
    CardDef {
        kind: CardKind::Media,
        name: "Media",
        purpose: "Browse albums, compare shots and inspect a photo.",
        tags: &[
            "media", "photos", "pictures", "images", "gallery", "album", "shots", "video",
        ],
        accepts: accepts(MEDIA, 1, 24),
        variants: &[
            style("grid", "A contact sheet of images.", accepts(MEDIA, 1, 24)),
            style(
                "filmstrip",
                "A lead image with a strip of alternatives.",
                accepts(MEDIA, 2, 12),
            ),
            style(
                "lightbox",
                "One large image with its caption.",
                accepts(MEDIA, 1, 1),
            ),
        ],
        drill: "Open one image or explore the rest of the album.",
    },
    CardDef {
        kind: CardKind::Todo,
        name: "Todo",
        purpose: "See tasks, deadlines and what to do next.",
        tags: &[
            "tasks",
            "todo",
            "to-do",
            "checklist",
            "overdue",
            "due",
            "priorities",
            "errands",
            "done",
        ],
        accepts: accepts(TODO, 1, 24),
        variants: &[
            style(
                "checklist",
                "A flat list with completion controls.",
                accepts(TODO, 1, 24),
            ),
            style(
                "grouped",
                "Tasks grouped by due date or project.",
                accepts(TODO, 2, 24),
            ),
            style(
                "task",
                "One task with details and due date.",
                accepts(TODO, 1, 1),
            ),
        ],
        drill: "Open the task and see the work it belongs to.",
    },
    CardDef {
        kind: CardKind::Note,
        name: "Note",
        purpose: "Find written thoughts and read a note.",
        tags: &[
            "notes", "ideas", "writing", "thoughts", "memo", "draft", "journal",
        ],
        accepts: accepts(NOTE, 1, 16),
        variants: &[
            style("stack", "A collection of excerpts.", accepts(NOTE, 1, 16)),
            style(
                "page",
                "One note with paragraphs and lists.",
                accepts(NOTE, 1, 1),
            ),
        ],
        drill: "Read the full note or explore related material.",
    },
    CardDef {
        kind: CardKind::File,
        name: "File",
        purpose: "Find documents, presentations and other files.",
        tags: &[
            "files",
            "documents",
            "deck",
            "slides",
            "presentation",
            "pdf",
            "spreadsheet",
            "attachment",
        ],
        accepts: accepts(FILE, 1, 24),
        variants: &[
            style(
                "list",
                "Compact rows with format and size.",
                accepts(FILE, 1, 24),
            ),
            style("covers", "Visual document previews.", accepts(FILE, 1, 8)),
            style(
                "preview",
                "One file with cover, summary and metadata.",
                accepts(FILE, 1, 1),
            ),
        ],
        drill: "Inspect the file or find what links to it.",
    },
    CardDef {
        kind: CardKind::Agenda,
        name: "Agenda",
        purpose: "See a schedule of events, appointments and meetings.",
        tags: &[
            "calendar",
            "schedule",
            "agenda",
            "meetings",
            "events",
            "appointments",
            "upcoming",
            "when",
        ],
        accepts: accepts(EVENT, 1, 24),
        variants: &[
            style(
                "timeline",
                "Chronological appointments.",
                accepts(EVENT, 1, 24),
            ),
            style("week", "Events grouped by day.", accepts(EVENT, 1, 24)),
            style(
                "event",
                "One event with place and people.",
                accepts(EVENT, 1, 1),
            ),
        ],
        drill: "Open the event and find its people and related material.",
    },
];
