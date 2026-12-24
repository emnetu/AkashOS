//! A file or a folder, asked for by its name or by some words of it.
//!
//! "Open the checkout test" means a file only if there is one whose path explains every one of
//! these words. So nothing here has to know what else people open.

mod description;
mod fit;

pub(super) use description::described;

use std::{collections::HashSet, sync::Arc};

use akash_proto::{Deed, Offer, Place, ProjectId, WhyNot};

use super::{
    Here, MOST_OFFERS, called, go_to, not_possible, offer,
    said::{self, *},
};
use fit::{Fit, Word, fit, order, written};

/// The files of a project as last seen, with `/` between the folders. Never waits.
pub type Files<'a> = &'a dyn Fn(&ProjectId) -> Option<Arc<[String]>>;

/// In a larger project only exact names are found, because everything takes longer there.
const MOST_WITH_SLIPS: usize = 20_000;

/// What was said about a file.
#[derive(Debug, Default)]
struct Asked {
    name: Vec<String>,
    line: Option<u32>,
    place: Option<usize>,
    /// "File" was said, or "folder".
    file: bool,
    folder: bool,
    verb: Option<Verb>,
    kinds: Vec<description::Kind>,
    compare: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Verb {
    /// A name typed on its own inside a project.
    Bare,
    /// Then a name is enough.
    Open,
    /// Then the name of a file is enough: "go to work" is no way into a folder.
    Go,
    /// That could be about anything else, too.
    Show,
}

/// One thing it can be.
struct Found<'a> {
    fit: Fit,
    path: String,
    place: &'a Place,
    project: ProjectId,
    folder: bool,
    test: bool,
    kind_in_path: bool,
}

pub(super) fn offers(text: &str, here: &Here, files: Files<'_>) -> Option<Vec<Offer>> {
    if written_in(text)
        && let Some(diff) = comparison(text, here)
    {
        return matching(diff, false, here, files);
    }
    whole(text, here, files).or_else(|| {
        // "Open lib.rs ag" is still about the same, until it can't be "again" any more.
        let (before, last) = text.rsplit_once(' ')?;
        let goes_on = said::tiny().any(|word| word.starts_with(&last.to_lowercase()));
        (goes_on && !last.is_empty()).then(|| whole(before, here, files))?
    })
}

/// A saved file against the last commit. Dates, authors, branches and
/// comparing two named files all ask for something else.
fn comparison(text: &str, here: &Here) -> Option<Asked> {
    let pieces = pieces(text);
    let words = said::read(&pieces, &here.names());
    let mut place = None;
    let mut name = None;
    let mut difference = false;
    let mut what = false;
    for word in words {
        if let Some(at) = word.place {
            if place.replace(at).is_some() {
                return None;
            }
        } else if written(&word.text) && word.text.contains(['/', '.']) {
            if name.replace(word.text).is_some() {
                return None;
            }
        } else {
            match word.text.as_str() {
                "what" => what = true,
                "diff" | "differences" | "changes" | "edits" => difference = true,
                "changed" | "change" if what => difference = true,
                "please" | "show" | "see" | "compare" | "the" | "file" | "for" | "in" | "to"
                | "of" | "my" | "me" | "i" | "did" | "has" | "is" | "local" => {}
                _ => return None,
            }
        }
    }
    let name = name?;
    difference.then(|| Asked {
        name: vec![name],
        file: true,
        place,
        compare: true,
        ..Asked::default()
    })
}

fn whole(text: &str, here: &Here, files: Files<'_>) -> Option<Vec<Offer>> {
    let mut asked = asked(text, here)?;
    if let Some(path) = explicit_path(text, &asked, here)
        && let [place] = here.meant(asked.place).as_slice()
        && let Some(project) = &place.project
    {
        let scope = called(place);
        let Some(names) = files(project) else {
            // The first glance starts the index. Until it is available, keep
            // the path in this project's file search without claiming a miss.
            return Some(vec![offer(
                format!("Find “{path}” in {scope}"),
                "Look for this file in the project.",
                Deed::Find {
                    project: Some(project.clone()),
                    words: format!("file {path}"),
                },
            )]);
        };
        let name = path.trim_start_matches("./").to_lowercase();
        // Short labels such as "ask/mod.rs" can omit leading folders.
        // A path starting at an actual top-level folder is more specific.
        let rooted = name.split_once('/').is_some_and(|(first, _)| {
            names.iter().any(|file| {
                file.split_once('/')
                    .is_some_and(|(dir, _)| dir.eq_ignore_ascii_case(first))
            })
        });
        let matches = |file: &str| {
            let Some(start) = file.len().checked_sub(name.len()) else {
                return false;
            };
            (start == 0 || !rooted && file.as_bytes()[start - 1] == b'/')
                && file.as_bytes()[start..].eq_ignore_ascii_case(name.as_bytes())
        };
        if !names
            .iter()
            .any(|file| matches(file) || !file.is_ascii() && matches(&file.to_lowercase()))
        {
            let message = format!("Couldn't find “{path}” in {scope}.");
            return Some(vec![not_possible(&message, WhyNot::NoMatch)]);
        }
        asked.name = vec![name];
        // Use the same snapshot for ranking and labeling even if the index
        // finishes refreshing in the meantime.
        return matching(asked, false, here, &|id| {
            (id == project).then(|| names.clone())
        });
    }
    let open = text.ends_with(|c: char| c.is_alphanumeric() || ".-_".contains(c));
    matching(asked, open, here, files)
}

/// Only a concrete path, never a description, task or unfinished prefix.
/// Keep the spelling in the field, including spaces and capital letters.
fn explicit_path(text: &str, asked: &Asked, here: &Here) -> Option<String> {
    if asked.folder {
        return None;
    }
    let name = asked.name.join(" ");
    let base = name.rsplit('/').next()?;
    if !base.contains('.') || !written(base) || name.contains("://") {
        return None;
    }
    if asked.name.len() > 1 {
        // An unquoted path can have spaces too. Only join the whole argument
        // of "open", never separate names in a longer instruction.
        let rest = super::after_words(text.trim(), "open")?;
        let (path, _) = piece(rest);
        return (name.contains('/') && path.to_lowercase() == name).then_some(path);
    }
    // A bare filename can still be a completion, a typo or a file in a
    // different project. A project called "Fix" can also start a real task.
    if !name.contains('/') && asked.place.is_none() && !name.contains(' ')
        || asked.verb.is_none()
            && asked.place.is_some()
            && super::task::verb(&pieces(text), false, &here.names()).is_some()
    {
        return None;
    }
    path_pieces(text)
        .map(|(path, _)| path)
        .find(|path| path.to_lowercase() == name)
}

fn matching<'a>(asked: Asked, open: bool, here: &'a Here, files: Files<'_>) -> Option<Vec<Offer>> {
    let near = if asked.place.is_some() || here.place().is_some() {
        here.meant(asked.place)
    } else {
        here.places.iter().collect()
    };
    if asked.place.is_some() && near.iter().all(|place| place.project.is_none()) {
        return Some(near.into_iter().map(go_to).collect());
    }
    let written_name = asked.name.iter().any(|n| written(n));
    let look = |places: Vec<&'a Place>| {
        let mut found: Vec<Found> = vec![];
        for place in places {
            let Some(project) = &place.project else {
                continue;
            };
            let Some(files) = files(project) else {
                continue;
            };
            let fits = looked(&asked, open, &files).into_iter();
            found.extend(fits.map(|(fit, path, folder)| Found {
                test: !folder && !written_name && description::Kind::Test.matches(&path),
                kind_in_path: asked.kinds.iter().any(|kind| kind.folder_supports(&path)),
                fit,
                path,
                place,
                project: project.clone(),
                folder,
            }));
        }
        found
    };
    let mut found = look(near);
    if here.place().is_some()
        && asked.place.is_none()
        && (found.is_empty() || written_name && found.iter().all(|f| f.fit.unsure > 0))
    {
        // An exact filename elsewhere beats a completion or a spelling
        // correction here. Never leave an explicitly named project.
        let others = here.places.iter();
        let elsewhere = look(
            others
                .filter(|place| here.at.as_ref() != Some(&place.id))
                .collect(),
        );
        if found.is_empty() || elsewhere.iter().any(|f| f.fit.unsure == 0) {
            found = elsewhere;
        }
    }
    found.sort_by(|a, b| {
        let rank = |it: &Found| {
            (
                it.fit,
                !it.kind_in_path,
                it.test && asked.verb == Some(Verb::Bare),
                it.folder,
                it.test,
            )
        };
        let first = rank(a).cmp(&rank(b));
        first.then_with(|| order(&(a.fit, &a.path), &(b.fit, &b.path)))
    });
    let best = found.first()?.fit;
    found.retain(|it| (it.fit.unsaid, it.fit.unsure) == (best.unsaid, best.unsure));
    let first = &found[0];
    let (project, place, folder) = (first.project.clone(), first.place, first.folder);
    let all = found.iter().filter(|it| it.project == project).count();
    // Several files are called "mod.rs". The likeliest come first, and then a way to all.
    let more =
        (all > MOST_OFFERS && !folder && !asked.compare && asked.kinds.is_empty()).then(|| {
            let name = asked.name.join(" ");
            let label = format!("Show all {all} files that fit “{name}”");
            offer(
                label,
                called(place),
                Deed::Find {
                    project: Some(project),
                    words: format!("file {name}"),
                },
            )
        });
    let most = MOST_OFFERS - usize::from(more.is_some());
    let elsewhere = |place: &Place| here.at.as_ref() != Some(&place.id);
    found.truncate(most);
    let offers = found.iter().map(|it| {
        let (above, _) = it.path.rsplit_once('/').unwrap_or(("", ""));
        // Every other file with that name has another label.
        let all = files(&it.project).unwrap_or_default();
        let others = all.iter().chain(found.iter().map(|other| &other.path));
        let others = others
            .filter(|other| **other != it.path)
            .map(String::as_str);
        let name = apart(&it.path, others);
        let place = elsewhere(it.place).then(|| format!(" in {}", called(it.place)));
        let place = place.unwrap_or_default();
        if asked.compare {
            return offer(
                format!("Compare changes in {name}{place}"),
                "Compares the saved file with the last commit.",
                Deed::Compare {
                    project: it.project.clone(),
                    path: Some(it.path.clone()),
                },
            );
        }
        if it.folder {
            let words = format!("file {}/", it.path);
            let project = Some(it.project.clone());
            return offer(
                format!("Show the files in {}{place}", it.path),
                "Then choose one of them.",
                Deed::Find { project, words },
            );
        }
        let line = asked
            .line
            .map_or(String::new(), |line| format!(" at line {line}"));
        let effect = if it.fit.unsure > 0 {
            format!("Closest name to “{}”.", asked.name.join(" "))
        } else if above.is_empty() {
            "At the top of the project.".into()
        } else {
            above.to_owned()
        };
        offer(
            format!("Open {name}{line}{place}"),
            effect,
            Deed::OpenFile {
                project: it.project.clone(),
                path: it.path.clone(),
                line: asked.line,
            },
        )
    });
    Some(offers.chain(more).collect())
}

/// As much of a path as tells it from the others: "ask/mod.rs" beside "work/mod.rs".
fn apart<'a>(path: &'a str, others: impl Iterator<Item = &'a str> + Clone) -> &'a str {
    let starts = path.rmatch_indices('/').map(|(at, _)| &path[at + 1..]);
    let same = |other: &str, end: &str| {
        other
            .strip_suffix(end)
            .is_some_and(|rest| rest.is_empty() || rest.ends_with('/'))
    };
    let mut names = starts.filter(|end| !others.clone().any(|other| same(other, end)));
    names.next().unwrap_or(path)
}

/// "`src/lib.rs:40`" as the name and the line. Others write it "lib.rs#L40" or "lib.rs(40)".
fn piece(text: &str) -> (String, Option<u32>) {
    let text = text.trim_start_matches(|c: char| !c.is_alphanumeric() && !"._/\\".contains(c));
    let text = text.trim_end_matches(|c: char| !c.is_alphanumeric() && !"_/\\".contains(c));
    let (name, rest) = text.split_at(text.find([':', '#', '(']).unwrap_or(text.len()));
    let line = rest.trim_start_matches(|c: char| ":#(L".contains(c));
    let digits = line.find(|c: char| !c.is_ascii_digit());
    let line = line[..digits.unwrap_or(line.len())].parse().ok();
    let name = if rest.is_empty() || line.is_some() {
        name
    } else {
        text
    };
    let name = name.trim_end_matches(['"', '”', '\'', '’']);
    (name.replace('\\', "/"), line)
}

/// Keep a quoted path with spaces together, including a line number
/// immediately after the closing quote. Leave unfinished input usable.
fn path_pieces(mut text: &str) -> impl Iterator<Item = (String, Option<u32>)> + '_ {
    std::iter::from_fn(move || {
        text = text.trim_start();
        let first = text.chars().next()?;
        let close = match first {
            '"' | '\'' => Some(first),
            '“' => Some('”'),
            '‘' => Some('’'),
            _ => None,
        };
        let after = close
            .and_then(|end| text[first.len_utf8()..].split_once(end))
            .filter(|(inside, _)| written(inside))
            .map_or(text, |(_, rest)| rest);
        let end = text.len() - after.len() + after.find(char::is_whitespace).unwrap_or(after.len());
        let (word, rest) = text.split_at(end);
        text = rest;
        Some(piece(word))
    })
}

/// Whether there is a name in it that was written like one.
pub(super) fn written_in(text: &str) -> bool {
    path_pieces(text).any(|(name, _)| written(&name))
}

/// Whether this word was written like a name.
pub(crate) fn is_name(word: &str) -> bool {
    written(word)
}

/// The words, where a name that was written like one stays whole.
pub(super) fn pieces(text: &str) -> Vec<String> {
    let pieces = path_pieces(text).map(|(name, _)| name.to_lowercase());
    let words = pieces.flat_map(|name| {
        if written(&name) {
            vec![name]
        } else {
            said::words(&name)
        }
    });
    words.collect()
}

/// Whether something in the project is called like this. A folder counts when it was written
/// with the one above it: "src/world" is a folder, but "the world" is not.
pub(super) fn holds(files: &[String], word: &str) -> bool {
    let words = fit::words(&[word.to_owned()], false);
    let within = |path: &str| {
        let mut ends = path.match_indices('/');
        word.contains('/') && ends.any(|(end, _)| fit(&path[..end], &words).is_some())
    };
    let is = |path: &String| fit(path, &words).is_some() || within(path);
    // Every question asks this, so a very large project is only searched for a written name.
    let quick = is_name(word) || files.len() <= MOST_WITH_SLIPS;
    word.len() > 2 && quick && files.iter().any(is)
}

/// Whether one thing in the project is called all of this.
pub(super) fn holds_all(files: &[String], said: &[&String]) -> bool {
    let said: Vec<String> = said.iter().map(|word| (*word).clone()).collect();
    let words = fit::words(&said, false);
    !said.is_empty() && files.iter().any(|path| fit(path, &words).is_some())
}

/// `None` when it can't be about a file, whatever there is.
fn asked(text: &str, here: &Here) -> Option<Asked> {
    let mut asked = Asked {
        folder: text.ends_with('/'),
        ..Asked::default()
    };
    let mut said = vec![];
    for (name, line) in path_pieces(text) {
        if written(&name) {
            asked.line = asked.line.or(line);
            said.push(name.to_lowercase());
        } else {
            said.extend(said::words(&name));
        }
    }
    let names = here.names();
    let (said, asks) = plain(said, &names);
    let mut rest = said.as_slice();
    let mut place = None;
    let mut asking = false;
    while let Some(next) = rest.first() {
        if written(next) {
            asked.name.push(next.clone());
            rest = &rest[1..];
            continue;
        }
        let run = rest
            .iter()
            .position(|word| written(word))
            .unwrap_or(rest.len());
        let mut read = read(&rest[..run], &names).into_iter().peekable();
        while let Some(word) = read.next() {
            // "Where can I find" is all about showing.
            let first = asked.name.is_empty() && (asked.verb.is_none() || asking);
            let can = |roles| word.roles.meets(roles);
            if can(LINE)
                && let Some(number) = read.peek().and_then(|next| next.number)
            {
                read.next();
                asked.line = Some(number);
                // "Open lib.rs and go to line 40"
                asked.name.retain(|name| !name.starts_with("go"));
            } else if word.place.is_some() && asked.place.is_none() {
                asked.place = word.place;
                place = Some(word.text);
            } else if first && can(OPEN | SHOW | GO | READ | WHERE | WHAT)
                || can(OPEN) && asked.verb.is_none()
            {
                asking = can(WHERE | WHAT);
                asked.verb = Some(if can(OPEN) {
                    Verb::Open
                } else if can(GO) {
                    Verb::Go
                } else {
                    Verb::Show
                });
            } else if can(FILES) {
                asked.file |= word.text == "file";
                asked.folder |= word.text != "file";
            } else if can(FOLDER | ALL) {
                asked.folder = true;
            } else if !can(TINY | I) && !(can(IS) && asks) {
                asked.name.push(word.text);
            }
        }
        rest = &rest[run..];
    }
    let told = asked.file || asked.folder;
    // "Open the harbor file"
    if asked.name.is_empty()
        && told
        && let Some(name) = place
    {
        asked.place = None;
        asked.name = said::words(&name);
    }
    let marked = asked.name.iter().any(|name| written(name));
    // "Where is checkout.rs" and "what is in docs", but not "is checkout.rs done".
    let first = said.first().map_or("", String::as_str);
    let within = asked.folder && said.iter().any(|word| word == "in" || word == "inside");
    let asks = asks && first != "where" && !(within && matches!(first, "what" | "which"));
    let meant = match asked.verb {
        Some(Verb::Open | Verb::Go | Verb::Bare) => true,
        // Two words that both belong to one file are hardly about anything else.
        Some(Verb::Show) => told || marked || asked.name.len() > 1,
        None => told || marked && asked.name.len() == 1,
    };
    (meant && !asks && !asked.name.is_empty()).then_some(asked)
}

/// Files and folders of one project that fit.
fn looked(asked: &Asked, open: bool, files: &[String]) -> Vec<(Fit, String, bool)> {
    // "Open checkout" is not yet about "checkout_summary", but "the checkout file" may be.
    let marked = asked.file || asked.folder || asked.name.iter().any(|word| written(word));
    let enough = |fit: &Fit| marked || fit.unsaid == 0;
    let look = |words: &[Word]| {
        let mut found = vec![];
        if !asked.folder {
            let fits = files.iter().filter_map(|path| {
                let score = fit(path, words)?;
                asked
                    .kinds
                    .iter()
                    .all(|kind| kind.matches(path))
                    .then(|| (score, path.clone(), false))
            });
            found.extend(fits.filter(|(fit, ..)| enough(fit)));
        }
        if !asked.file
            && (marked || matches!(asked.verb, Some(Verb::Open | Verb::Bare)))
            && asked.line.is_none()
        {
            let mut folders = HashSet::new();
            let mut before = "";
            for path in files {
                let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
                if folder != before {
                    folders.extend(path.match_indices('/').map(|(end, _)| &path[..end]));
                    before = folder;
                }
            }
            let fits = folders
                .into_iter()
                .filter_map(|path| Some((fit(path, words)?, path.to_owned(), true)));
            found.extend(fits.filter(|(fit, ..)| enough(fit)));
        }
        found
    };
    let found = look(&fit::words(&asked.name, open));
    if asked.compare
        || !found.is_empty()
        || files.len() > MOST_WITH_SLIPS
        || asked.name.iter().any(|word| word.contains('/'))
    {
        return found;
    }
    let Some(words) = fit::corrected(&asked.name, files) else {
        return found;
    };
    let mut matches = look(&words);
    // Correct a misspelt basename without turning a source file into a
    // backup or another file whose name only includes the extension.
    if let Some((_, extension)) = asked.name.iter().find_map(|name| name.rsplit_once('.')) {
        matches.retain(|(_, path, _)| {
            path.rsplit_once('.')
                .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case(extension))
        });
    }
    for (fit, ..) in &mut matches {
        fit.unsure += 1;
    }
    matches
}
