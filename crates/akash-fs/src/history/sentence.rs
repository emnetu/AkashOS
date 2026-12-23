//! One plain sentence for each change, without who made it.

use akash_proto::{
    HistoryTarget,
    HistoryVersion::{self, Item, Memory, Pin, Settings},
    ItemBody, Live, Placement, PlacementContent, SettingName,
};

const LONGEST_NAME: usize = 80;

/// What became of a thing, and the name it goes by in the sentence. `back` marks an undo,
/// but not one that takes back another undo: that does the same thing once more.
pub(super) fn tell(
    target: &HistoryTarget,
    was: Option<&HistoryVersion>,
    is: Option<&HistoryVersion>,
    back: bool,
) -> Option<(String, Option<String>)> {
    if let (Some(Settings { settings: was }), Some(Settings { settings: is })) = (was, is)
        && let Some(name) = sayable(target)
    {
        let (was, is) = (was.get(name), is.get(name));
        let sentence = if back {
            is.as_before()
        } else {
            is.changed_from(&was)
        };
        return Some((sentence, None));
    }
    let (title, nameless) = match is.or(was)? {
        Item { item } => (item.title.as_str(), kind(&item.body)),
        Pin { placement } => match &placement.content {
            PlacementContent::View { view } => (view.title.as_str(), "a view"),
            PlacementContent::Live { live, .. } => ("", live_kind(live)),
        },
        Settings { .. } => ("", "your name"),
        Memory { .. } => ("", "a memory"),
    };
    let again = if back { " back" } else { "" };
    let (did, rest) = match (was, is) {
        (None, Some(Memory { .. })) if !back => ("Saved", ""),
        (Some(Memory { .. }), Some(Memory { .. })) if !back => ("Corrected", ""),
        (None, Some(Pin { .. })) => ("Pinned", if back { " again" } else { "" }),
        (None, _) => (if back { "Brought back" } else { "Added" }, ""),
        (Some(Pin { .. }), None) => ("Unpinned", ""),
        (_, None) => (if back { "Removed" } else { "Deleted" }, ""),
        (Some(Pin { placement: old }), Some(Pin { placement: new })) => (moved(old, new), again),
        (Some(Item { item: old }), Some(Item { item: new })) => match marked(old, new) {
            Some(mark) => ("Marked", mark),
            None => ("Changed", again),
        },
        _ => ("Changed", again),
    };
    let name = Some(one_line(title)).filter(|name| !name.is_empty());
    let shown = name.as_deref().unwrap_or(nameless);
    Some((format!("{did} {shown}{rest}"), name))
}

fn kind(body: &ItemBody) -> &'static str {
    match body {
        ItemBody::Email(_) => "an email",
        ItemBody::Note(_) => "a note",
        ItemBody::Metric(_) => "a number over time",
        ItemBody::Media(media) if media.mime.starts_with("video/") => "a video",
        ItemBody::Media(media) if media.mime.starts_with("audio/") => "a recording",
        ItemBody::Media(_) => "a photo",
        ItemBody::Todo(_) => "a to-do",
        ItemBody::File(_) => "a file",
        ItemBody::Event(_) => "an event",
    }
}

fn live_kind(live: &Live) -> &'static str {
    match live {
        Live::Terminal { .. } => "a terminal",
        Live::Code { .. } => "the code of a project",
        Live::Repository { .. } => "a repository",
        Live::Video(_) => "a video",
        Live::WebPage(_) => "a web page",
        Live::DevServer(_) => "a local development server",
    }
}

/// The setting that has a sentence of its own. All of them do, except the person's name.
fn sayable(target: &HistoryTarget) -> Option<SettingName> {
    let HistoryTarget::Setting { setting } = target else {
        return None;
    };
    let mut names = SettingName::ALL.into_iter();
    names.find(|name| name.recorded() == Some(*setting))
}

/// How an item was marked, if nothing else about it is different.
fn marked(old: &akash_proto::Item, new: &akash_proto::Item) -> Option<&'static str> {
    let mut expected = old.clone();
    expected.updated_ms = new.updated_ms;
    let mark = match (&mut expected.body, &new.body) {
        (ItemBody::Todo(todo), ItemBody::Todo(now)) if todo.done != now.done => {
            todo.done = now.done;
            if now.done { " as done" } else { " as not done" }
        }
        (ItemBody::Email(email), ItemBody::Email(now)) if email.unread != now.unread => {
            email.unread = now.unread;
            if now.unread { " as unread" } else { " as read" }
        }
        _ => return None,
    };
    (expected == *new).then_some(mark)
}

/// A pinned view that is saved again may show newer items without being another view.
fn moved(old: &Placement, new: &Placement) -> &'static str {
    use PlacementContent::{Live, View};
    let (same, old_height, new_height) = match (&old.content, &new.content) {
        (View { view: old }, View { view: new }) => (old.id == new.id, 0.0, 0.0),
        (
            Live { live, height },
            Live {
                live: new,
                height: new_height,
            },
        ) => (live == new, *height, *new_height),
        _ => (false, 0.0, 0.0),
    };
    if !same {
        "Changed"
    } else if (old.width, old_height) != (new.width, new_height) {
        "Resized"
    } else {
        "Moved"
    }
}

/// Without line breaks, and without what can't be seen or would turn the sentence around.
fn one_line(text: &str) -> String {
    let joins = |c: char| matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}');
    let words = text.split_whitespace().map(|word| {
        let shown = word.chars().filter(|c| !is_hidden(*c));
        shown.collect::<String>()
    });
    let line = words
        .filter(|word| !word.chars().all(joins))
        .collect::<Vec<_>>()
        .join(" ");
    if line.chars().count() <= LONGEST_NAME {
        return line;
    }
    let cut: String = line.chars().take(LONGEST_NAME).collect();
    format!("{}…", cut.trim_end())
}

fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{ad}'
                | '\u{61c}'
                | '\u{115f}'
                | '\u{1160}'
                | '\u{180e}'
                | '\u{200b}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{3164}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{e0000}'..='\u{e0fff}'
        )
}
