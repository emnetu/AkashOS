//! What going back to an earlier version does, in words. Nothing in here knows the window or
//! the service.

use akash_proto::{
    NotSaved, NotSavedWhy, RestoreList, RestorePreview, RestoreSkipped, RestoreSkippedWhy, Restored,
};

use super::past;
use crate::{canvas::cards::format::Clock, world::areas::grouped};

/// How many files are named before it only says how many more there are.
const NAMES: u64 = 3;

/// "at 09:04", "yesterday at 09:04", "on Monday at 09:04", "on 20 December at 09:04".
pub fn moment(clock: &Clock, ms: i64) -> String {
    let when = past::when(clock, ms);
    match clock.days_away(ms) {
        -1 | 0 => when,
        _ => format!("{when} at {}", clock.exact(ms)),
    }
}

/// The same behind "back to": "09:04", "yesterday at 09:04", "Monday at 09:04".
pub fn time(clock: &Clock, ms: i64) -> String {
    let when = moment(clock, ms);
    let bare = ["at ", "on "].iter().find_map(|at| when.strip_prefix(at));
    bare.unwrap_or(&when).into()
}

/// One of the things that going back does: "Deletes" and what.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub does: &'static str,
    pub names: Vec<String>,
    /// Among them are those that the service didn't name.
    pub count: u64,
}

impl Part {
    fn of(does: &'static str, list: &RestoreList) -> Option<Self> {
        let named = |path: &String, files: u64| match files {
            1 => path.clone(),
            files => format!("{path} ({} files)", counted(files)),
        };
        let names = list.entries.iter().map(|one| named(&one.path, one.files));
        (list.entries_count > 0).then(|| Self {
            does,
            names: names.collect(),
            count: list.entries_count,
        })
    }

    /// The first names, and how many more there are.
    pub fn short(&self) -> (String, u64) {
        short(&self.names, self.count)
    }
}

/// What Enter does at a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Nothing, because it's exactly like that now, or nothing in it can go back.
    Closed,
    /// All of it goes back.
    Whole,
    /// What can't go back stays, and everything else goes back.
    Others,
    /// Nothing. This may be another project by now, so someone has to choose.
    Doubtful,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Effect {
    pub way: Way,
    pub parts: Vec<Part>,
    /// What stays as it is and why, one sentence each.
    pub stays: Vec<String>,
    /// There were commits since.
    pub commits: bool,
}

/// `known` is what no version holds. It's said once for all of them.
pub fn of(preview: &RestorePreview, known: &[NotSaved]) -> Effect {
    let parts = [
        ("Changes back", &preview.changes_back),
        ("Brings back", &preview.comes_back),
        ("Deletes", &preview.goes_away),
    ];
    let parts = parts.into_iter();
    let parts: Vec<_> = parts.filter_map(|(does, it)| Part::of(does, it)).collect();
    let way = match (parts.is_empty(), preview.blocked_count) {
        (true, _) => Way::Closed,
        _ if preview.other_project => Way::Doubtful,
        (false, 0) => Way::Whole,
        (false, _) => Way::Others,
    };
    let is_new = |one: &&NotSaved| !known.iter().any(|known| known.path == one.path);
    let others: Vec<_> = preview.not_covered.iter().filter(is_new).cloned().collect();
    let mut stays = why_not(&preview.blocked, |one| match one {
        true => "so it stays",
        false => "so they stay",
    });
    if let Some(more) = beyond(preview.blocked_count, preview.blocked.len()) {
        stays.push(format!("{more} more files stay too."));
    }
    stays.extend(not_kept(&others, others.len() as u64));
    Effect {
        way,
        parts,
        stays,
        commits: preview.history_changed,
    }
}

/// What is said once it's done, and whether nothing came of it.
pub fn after(restored: &Restored, project: &str, when: &str) -> (String, bool) {
    let skipped = &restored.skipped;
    let names: Vec<_> = skipped.iter().map(|file| file.path.clone()).collect();
    let Some(files) = few(&names, restored.skipped_count) else {
        return (format!("{project} is as it was {when}."), false);
    };
    if restored.files == 0 {
        let why = why_not(skipped, |_| "so nothing was put back");
        return (why.join(" "), true);
    }
    let mut text = format!("{project} is as it was {when}, except {files}.");
    if skipped.iter().all(|file| file.why == skipped[0].why) {
        text.push(' ');
        text.push_str(match (skipped[0].why, restored.skipped_count) {
            (RestoreSkippedWhy::Changed, 1) => "It changed just now.",
            (RestoreSkippedWhy::Changed, _) => "They changed just now.",
            (RestoreSkippedWhy::InTheWay, 1) => "What's in its place now couldn't be kept.",
            (RestoreSkippedWhy::InTheWay, _) => "What's in their place now couldn't be kept.",
            (RestoreSkippedWhy::Failed, 1) => "AkashOS can't change it.",
            (RestoreSkippedWhy::Failed, _) => "AkashOS can't change them.",
            (RestoreSkippedWhy::Damaged, 1) => "That version of it can't be read any more.",
            (RestoreSkippedWhy::Damaged, _) => "That version of them can't be read any more.",
        });
    }
    (text, false)
}

/// Why files can't go back, one sentence for each reason. `so` is what comes of that, for a
/// single file or for several.
fn why_not(files: &[RestoreSkipped], so: impl Fn(bool) -> &'static str) -> Vec<String> {
    use RestoreSkippedWhy::{Changed, Damaged, Failed, InTheWay};
    let sentence = |why| {
        let names = files.iter().filter(|file| file.why == why);
        let names: Vec<_> = names.map(|file| file.path.clone()).collect();
        let what = few(&names, names.len() as u64)?;
        let so = so(names.len() == 1);
        Some(match why {
            Changed => format!("{what} changed just now, {so}."),
            InTheWay => format!("What's in the place of {what} now couldn't be kept, {so}."),
            Failed => format!("AkashOS can't change {what}, {so}."),
            Damaged => format!("That version of {what} can't be read any more, {so}."),
        })
    };
    let whys = [Changed, InTheWay, Failed, Damaged];
    whys.into_iter().filter_map(sentence).collect()
}

/// What no way back leads to, one sentence for each reason. `count` may be more than are
/// named.
pub fn not_kept(files: &[NotSaved], count: u64) -> Vec<String> {
    use NotSavedWhy::{Busy, Cache, Changing, Packages, Special, TooLarge, Unreadable};
    let sentence = |why| {
        let names = files.iter().filter(|file| file.why == why);
        let names: Vec<_> = names.map(|file| file.path.clone()).collect();
        let what = few(&names, names.len() as u64)?;
        let (it, them) = match names.len() {
            1 => ("it", "it's"),
            _ => ("them", "they're"),
        };
        Some(match why {
            Packages => format!("Not kept: {what}. Installing brings {it} back."),
            Cache => format!("Not kept: {what}. Building makes {it} again."),
            TooLarge => format!("Not kept: {what}, because {them} over 100 MB."),
            Unreadable => format!("Not kept: {what}, because AkashOS can't read {it}."),
            Special if names.len() == 1 => {
                format!("Not kept: {what}, because it isn't an ordinary file.")
            }
            Special => format!("Not kept: {what}, because they aren't ordinary files."),
            Busy => format!("Not kept: {what}, because Git was using {it}."),
            Changing if names.len() == 1 => {
                format!("{what} never stopped changing, so it may not come back whole.")
            }
            Changing => format!("{what} never stopped changing, so they may not come back whole."),
        })
    };
    let whys = [
        Packages, Cache, TooLarge, Unreadable, Special, Busy, Changing,
    ];
    let more = beyond(count, files.len()).map(|more| format!("{more} more files aren't kept."));
    let sentences = whys.into_iter().filter_map(sentence);
    sentences.chain(more).collect()
}

/// How many there are that nobody named.
fn beyond(count: u64, named: usize) -> Option<String> {
    let more = count.saturating_sub(named as u64);
    (more > 0).then(|| counted(more))
}

/// "a, b and c", or "a, b and 4 more".
fn few(names: &[String], count: u64) -> Option<String> {
    let (first, more) = short(names, count);
    (!names.is_empty()).then(|| match more {
        0 => first,
        more => format!("{first} and {} more", counted(more)),
    })
}

/// The first names as part of a sentence, and how many more there are. A single one more is
/// named instead.
fn short(names: &[String], count: u64) -> (String, u64) {
    let shown = if count <= NAMES { NAMES } else { NAMES - 1 };
    let shown = &names[..names.len().min(shown as usize)];
    let more = count.saturating_sub(shown.len() as u64);
    let text = match shown {
        [first @ .., last] if more == 0 && !first.is_empty() => {
            format!("{} and {last}", first.join(", "))
        }
        shown => shown.join(", "),
    };
    (text, more)
}

pub fn counted(number: u64) -> String {
    grouped(usize::try_from(number).unwrap_or(usize::MAX))
}

#[cfg(test)]
mod tests;
