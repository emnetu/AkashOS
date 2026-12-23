//! What an item says, piece by piece, and when it matters.

use std::borrow::Cow;

use akash_proto::{FileRef, Item, ItemBody, Metric, Person, Unit};

use crate::words::{is_filler, words};

/// How much of an item counts for finding it, in bytes, and how much of a request. A
/// mail can carry a whole log file, and reading all of that would take seconds and
/// hundreds of megabytes.
pub(crate) const MOST_READ: usize = 100_000;
/// How many of its tags count, and how many of its people.
const MOST_NAMES: usize = 200;

/// Where in an item something is said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Field {
    From,
    With,
    By,
    To,
    /// What somebody does or where to reach them.
    Role,
    Kind,
    Title,
    Album,
    Place,
    Project,
    Tag,
    Gist,
    Body,
}

/// The index keeps a field as its place in [`Field::ALL`].
const _: () = {
    let mut at = 0;
    while at < Field::ALL.len() {
        assert!(Field::ALL[at] as usize == at);
        at += 1;
    }
};

impl Field {
    pub const ALL: [Self; 13] = [
        Self::From,
        Self::With,
        Self::By,
        Self::To,
        Self::Role,
        Self::Kind,
        Self::Title,
        Self::Album,
        Self::Place,
        Self::Project,
        Self::Tag,
        Self::Gist,
        Self::Body,
    ];

    /// How much a word here tells about the whole item. Asked for a person, what they
    /// sent or attend says more than where they are mentioned.
    pub fn weight(self, is_name: bool) -> f32 {
        match self {
            Self::Title if is_name => 0.85,
            Self::Title | Self::From => 1.0,
            Self::With | Self::By => 0.95,
            Self::Kind | Self::Tag | Self::Album => 0.85,
            Self::Role | Self::Place | Self::Project => 0.8,
            Self::Gist => 0.75,
            Self::Body => 0.6,
            Self::To => 0.5,
        }
    }

    pub fn is_person(self) -> bool {
        matches!(self, Self::From | Self::With | Self::By | Self::To)
    }
}

pub(crate) struct Piece<'a> {
    pub field: Field,
    pub text: Cow<'a, str>,
    /// What a person would call it. Empty when that says nothing.
    pub name: &'a str,
}

pub(crate) fn pieces<'a>(item: &'a Item) -> Vec<Piece<'a>> {
    let mut pieces = Vec::new();
    let mut left = MOST_READ;
    let mut add = |field, text: Cow<'a, str>, name: &'a str| {
        let text = match text {
            Cow::Borrowed(text) => Cow::Borrowed(start(text, left)),
            Cow::Owned(text) => Cow::Owned(start(&text, left).into()),
        };
        left -= text.len();
        pieces.push(Piece { field, text, name });
    };
    add(Field::Title, (&item.title).into(), &item.title);
    for tag in item.tags.iter().take(MOST_NAMES) {
        add(Field::Tag, tag.into(), tag);
    }
    match &item.body {
        ItemBody::Email(email) => {
            add(Field::Kind, "email mail message".into(), "an email");
            add(Field::From, person(&email.from), &email.from.name);
            for to in email.to.iter().take(MOST_NAMES) {
                add(Field::To, person(to), &to.name);
            }
            add(Field::Gist, (&email.gist).into(), "");
            add(Field::Body, (&email.text).into(), "");
        }
        ItemBody::Note(note) => {
            add(Field::Kind, "note memo".into(), "a note");
            add(Field::Body, (&note.text).into(), "");
        }
        ItemBody::Metric(metric) => {
            let (words, name) = metric_words(metric);
            add(Field::Kind, words.into(), name);
            add(
                Field::Gist,
                metric.story.as_deref().unwrap_or("").into(),
                "",
            );
        }
        ItemBody::Media(media) => {
            let (words, name) = match media.mime.split('/').next() {
                Some("video") => ("video clip film", "a video"),
                Some("audio") => ("audio recording sound", "a recording"),
                _ => ("photo picture image shot photograph", "a photo"),
            };
            add(Field::Kind, words.into(), name);
            if let Some(album) = &media.album {
                add(Field::Album, album.into(), album);
            }
            if let Some(place) = &media.place {
                add(Field::Place, place.into(), place);
            }
            add(Field::Gist, (&media.caption).into(), "");
        }
        ItemBody::Todo(todo) => {
            add(Field::Kind, "todo task reminder".into(), "a to-do");
            if let Some(project) = &todo.project {
                add(Field::Project, project.into(), project);
            }
            add(Field::Gist, todo.detail.as_deref().unwrap_or("").into(), "");
        }
        ItemBody::File(file) => {
            add(Field::Kind, file_words(file).into(), &file.format);
            if let Some(author) = &file.author {
                add(Field::By, person(author), &author.name);
            }
            add(Field::Gist, (&file.summary).into(), "");
        }
        ItemBody::Event(event) => {
            add(
                Field::Kind,
                "event meeting appointment calendar".into(),
                "in your calendar",
            );
            if let Some(place) = &event.place {
                add(Field::Place, place.into(), place);
            }
            for with in event.people.iter().take(MOST_NAMES) {
                add(Field::With, person(with), &with.name);
            }
            add(
                Field::Gist,
                event.detail.as_deref().unwrap_or("").into(),
                "",
            );
        }
    }
    pieces
}

pub(crate) fn start(text: &str, most: usize) -> &str {
    &text[..text.floor_char_boundary(most)]
}

/// Its words in reading order, except those that say nothing.
pub(crate) fn said(item: &Item) -> Vec<(String, Field)> {
    let mut said = Vec::new();
    for piece in pieces(item) {
        let mut words = words(&piece.text).into_iter().peekable();
        while let Some(word) = words.next() {
            let field = match piece.field {
                field if field.is_person() && word.at.start >= piece.name.len() => Field::Role,
                field => field,
            };
            // "Check-in" is also "checkin".
            let joined = words
                .peek()
                .filter(|next| piece.text[word.at.end..next.at.start] == *"-")
                .map(|next| format!("{}{}", word.plain, next.plain));
            if !is_filler(&word.plain) {
                said.push((word.plain, field));
            }
            said.extend(joined.map(|joined| (joined, field)));
        }
    }
    said
}

fn person(person: &Person) -> Cow<'_, str> {
    let (role, address) = (person.role.as_deref(), person.address.as_deref());
    let known = [Some(person.name.as_str()), role, address];
    known
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
        .into()
}

fn metric_words(metric: &Metric) -> (&'static str, &'static str) {
    match metric.unit {
        Unit::Count => ("metric chart numbers", "a number over time"),
        Unit::Percent => ("metric chart numbers percent rate", "a percentage"),
        Unit::Currency { .. } => ("metric chart numbers money", "an amount of money"),
        Unit::Hours | Unit::Minutes => ("metric chart numbers hours", "hours over time"),
        Unit::Rating { .. } => (
            "metric chart numbers rating stars reviews satisfaction",
            "a rating",
        ),
    }
}

fn file_words(file: &FileRef) -> String {
    let format = file.format.to_lowercase();
    let is = |known: &[&str]| {
        let mut said = format.split(' ').chain([file.extension.as_str()]);
        said.any(|word| known.contains(&word))
    };
    // A deck saved as a PDF is still a presentation.
    let also = if is(&[
        "deck",
        "slides",
        "presentation",
        "key",
        "ppt",
        "pptx",
        "odp",
    ]) {
        "deck presentation slides powerpoint"
    } else if is(&["spreadsheet", "csv", "numbers", "xls", "xlsx", "ods"]) {
        "spreadsheet sheet table excel"
    } else {
        ""
    };
    format!("{} {also} document file", file.format)
}

/// The item as texts short enough to mean one thing each.
pub(crate) fn passages(item: &Item) -> Vec<String> {
    const FULL: usize = 200;
    const MOST: usize = 24;
    let gist = match &item.body {
        ItemBody::Email(email) => &email.gist,
        ItemBody::Media(media) => &media.caption,
        ItemBody::File(file) => &file.summary,
        ItemBody::Metric(metric) => metric.story.as_deref().unwrap_or(""),
        ItemBody::Todo(todo) => todo.detail.as_deref().unwrap_or(""),
        ItemBody::Event(event) => event.detail.as_deref().unwrap_or(""),
        ItemBody::Note(_) => "",
    };
    let text = match &item.body {
        ItemBody::Email(email) => &email.text,
        ItemBody::Note(note) => &note.text,
        _ => "",
    };
    let [title, gist, text] = [&item.title, gist, text].map(|text| start(text, MOST_READ));
    let mut passages = vec![title.to_owned()];
    if !gist.is_empty() {
        passages.push(format!("{title}. {gist}"));
    }
    let mut open = String::new();
    for paragraph in text.split("\n\n").map(str::trim) {
        open.push_str(paragraph);
        open.push('\n');
        if open.len() >= FULL && passages.len() < MOST {
            passages.push(std::mem::take(&mut open));
        }
    }
    if !open.trim().is_empty() {
        passages.push(open);
    }
    passages
}

/// When an item matters, from and until: an email when it was sent, an event while it
/// lasts, an open todo when it is due.
pub(crate) fn moment(item: &Item) -> (i64, i64) {
    let at = |ms| (ms, ms);
    match &item.body {
        ItemBody::Email(email) => at(email.sent_ms),
        ItemBody::Event(event) => (event.start_ms, event.end_ms.max(event.start_ms)),
        ItemBody::Media(_) => at(item.created_ms),
        ItemBody::Todo(todo) if !todo.done => at(todo.due_ms.unwrap_or(item.updated_ms)),
        ItemBody::Metric(metric) => match (metric.points.first(), metric.points.last()) {
            (Some(first), Some(last)) => (first.at_ms, last.at_ms.saturating_add(metric.step_ms)),
            _ => at(item.updated_ms),
        },
        _ => at(item.updated_ms),
    }
}
