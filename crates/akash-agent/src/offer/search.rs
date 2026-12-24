//! A request to look for literal text in project files. Only the person
//! supplies the text. Nothing has run or been found when the line appears.

use akash_proto::{Deed, Offer, Place};

use super::{Here, after_words, called, go_to, offer, shortened};

pub(super) fn search(text: &str, here: &Here) -> Option<Vec<Offer>> {
    let text = text.trim().trim_end_matches('?').trim_end();
    let first = text.split_whitespace().next()?.to_ascii_lowercase();
    if !matches!(
        first.as_str(),
        "search" | "grep" | "find" | "which" | "where" | "look"
    ) {
        return None;
    }
    let mut named = None;
    let mut command = text;
    // "In North Wind" is more specific than "in Wind". Match the whole
    // project name, including a parent folder when one was supplied.
    let names = here.names();
    let scope = names.iter().enumerate().filter_map(|(at, name)| {
        let cut = text.len().checked_sub(name.len())?;
        let (before, suffix) = text.split_at_checked(cut)?;
        if !name.eq_ignore_ascii_case(suffix) {
            return None;
        }
        let (rest, prep) = before.trim_end().rsplit_once(char::is_whitespace)?;
        (before.ends_with(char::is_whitespace)
            && matches!(
                prep.to_ascii_lowercase().as_str(),
                "in" | "inside" | "across"
            ))
        .then_some((at, rest.trim_end()))
    });
    if let Some((at, rest)) = scope.min_by_key(|(_, rest)| rest.len()) {
        named = Some(at);
        command = rest;
    }
    let prefix = |words| after_words(command, words);
    let needle = if let Some(rest) = prefix("search") {
        // "Search North Wind for ..." can name a different project from
        // the one in front of the person.
        if let Some((at, needle)) = names
            .iter()
            .enumerate()
            .find_map(|(at, name)| Some((at, after_words(after_words(rest, name)?, "for")?)))
        {
            if named.is_some() {
                return None;
            }
            named = Some(at);
            needle
        } else if let Some(needle) =
            after_words(rest, "files for").or_else(|| after_words(rest, "this project for"))
        {
            needle
        } else if named.is_some() {
            after_words(rest, "for").unwrap_or(rest)
        } else {
            return None;
        }
    } else if let Some(needle) = prefix("grep")
        .or_else(|| prefix("which files contain"))
        .or_else(|| prefix("which files mention"))
        .or_else(|| prefix("find in files"))
        .or_else(|| prefix("find occurrences of"))
    {
        needle
    } else if named.is_some() {
        if let Some(needle) = prefix("find").or_else(|| prefix("look for")) {
            if unquote(needle).is_none()
                && (needle.contains(char::is_whitespace)
                    || super::files::written_in(needle) && !needle.contains('_'))
            {
                return None;
            }
            needle
        } else {
            let akash_answers::Question::Uses(Some(name)) = crate::about(command, None)? else {
                return None;
            };
            return matches_in(here, named, &name);
        }
    } else {
        return None;
    };
    let needle = needle.trim();
    if needle.is_empty()
        || unquote(needle).is_none()
            && (needle.starts_with(['"', '`', '“'])
                || named.is_none()
                    && needle
                        .split_whitespace()
                        .any(|w| matches!(w, "in" | "inside" | "across")))
    {
        return None;
    }
    matches_in(here, named, unquote(needle).unwrap_or(needle))
}

fn unquote(s: &str) -> Option<&str> {
    [('"', '"'), ('`', '`'), ('“', '”')]
        .into_iter()
        .find_map(|(a, b)| s.strip_prefix(a)?.strip_suffix(b))
}

fn matches_in(here: &Here, named: Option<usize>, needle: &str) -> Option<Vec<Offer>> {
    if needle.trim().is_empty() {
        return None;
    }
    let places = here.meant(named);
    let find = |place: &Place| {
        let Some(project) = place.project.clone() else {
            return go_to(place);
        };
        offer(
            format!("Find “{}” in {}", shortened(needle), called(place)),
            "Searches the text of the project's files.",
            Deed::Find {
                project: Some(project),
                words: format!("find {needle}"),
            },
        )
    };
    (!places.is_empty()).then(|| places.into_iter().map(find).collect())
}
