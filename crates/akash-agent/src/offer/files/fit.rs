//! How well a file or a folder fits the words somebody has for it.

use std::{cmp::Ordering, collections::HashSet};

use crate::intent::{
    lexicon::lexicon,
    words::{slip, stem},
};

/// A word of a name, in lowercase. "ask/mod.rs" is one, too.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Word {
    pub text: String,
    /// It is still being typed.
    pub open: bool,
}

/// Smaller is better.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Fit {
    /// How many words of its name nobody has said.
    pub unsaid: usize,
    /// How many of the words are only the beginning of what it is called.
    pub unsure: usize,
    /// How many of the words are only about the folders it lies in.
    pub around: usize,
}

/// Whether somebody wrote it like a name: "checkout.rs", "src/lib", "run_state".
pub(super) fn written(word: &str) -> bool {
    let dotted = word.rsplit_once('.').is_some_and(|(_, ending)| {
        ending.starts_with(|c: char| c.is_alphabetic()) && ending.len() < 11
    });
    dotted || word.contains(['/', '_'])
}

/// "CheckoutForm" is a checkout and a form.
pub(super) fn parts(name: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut before = ' ';
    for c in name.chars() {
        let hump = c.is_uppercase() && (before.is_lowercase() || before.is_numeric());
        if hump || !c.is_alphanumeric() {
            parts.push(String::new());
        }
        if c.is_alphanumeric() {
            parts.last_mut().unwrap().extend(c.to_lowercase());
        }
        before = c;
    }
    parts.retain(|part| !part.is_empty());
    parts
}

/// The name without its ending. A name that is all ending, like ".gitignore", keeps it.
fn head(name: &str) -> &str {
    name.rsplit_once('.')
        .map_or(name, |(head, _)| if head.is_empty() { name } else { head })
}

/// The words to look for, as the words they consist of. Only the last can be open.
pub(super) fn words(said: &[String], open: bool) -> Vec<Word> {
    let mut words = vec![];
    for text in said {
        if text.contains(['/', '.']) {
            let text = text.trim_start_matches("./").trim_matches('/').to_owned();
            words.push(Word { text, open: false });
        } else {
            words.extend(
                parts(text)
                    .into_iter()
                    .map(|text| Word { text, open: false }),
            );
        }
    }
    // Of "./" nothing is left.
    words.retain(|word| !word.text.is_empty());
    if let Some(last) = words.last_mut() {
        last.open = open;
    }
    words
}

/// The same with every slip put right by what things are called here. `None` if there is a
/// word that nothing is called.
pub(super) fn corrected(said: &[String], files: &[String]) -> Option<Vec<Word>> {
    let digits = |text: &str| {
        text.chars()
            .filter(char::is_ascii_digit)
            .collect::<String>()
    };
    let mut known = HashSet::new();
    let mut before = "";
    for path in files {
        let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
        known.extend(parts(name));
        if folders != before {
            known.extend(folders.split('/').flat_map(parts));
            before = folders;
        }
    }
    let said = said.iter().flat_map(|text| parts(text));
    let right = said.map(|text| {
        if known.contains(&text) || known.contains(stem(&text).as_str()) {
            return Some(text);
        }
        if text.len() < 4 || lexicon().english(&text) {
            return None;
        }
        // "Page2" is no slip for "page3".
        let near = known.iter().filter(|part| digits(part) == digits(&text));
        let near = near.filter_map(|part| Some((slip(&text, part)?, part)));
        near.min().map(|(_, part)| part.clone())
    });
    right
        .map(|text| {
            Some(Word {
                text: text?,
                open: false,
            })
        })
        .collect()
}

/// Whether the path has this name anywhere, or the first letters of this word. Most don't, and
/// that is quick to see.
fn begins(path: &str, word: &str) -> bool {
    let end = word
        .char_indices()
        .nth(3)
        .map_or(word.len(), |(end, _)| end);
    let first = if word.contains(['/', '.']) {
        word
    } else {
        &word[..end]
    };
    let first = first.as_bytes();
    let letter = first[0].to_ascii_lowercase();
    let mut windows = path.as_bytes().windows(first.len());
    let same = |w: &[u8]| w[0].to_ascii_lowercase() == letter && w.eq_ignore_ascii_case(first);
    !path.is_ascii() || windows.any(same)
}

/// `None` unless every word has to do with this path, and one of them with its own name.
pub(super) fn fit(path: &str, words: &[Word]) -> Option<Fit> {
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
    let own = |word: &Word| word.text.contains(['/', '.']) || begins(name, &word.text);
    if !words.iter().any(own) || !words.iter().all(|word| begins(path, &word.text)) {
        return None;
    }
    let lower = path.to_lowercase();
    let own = parts(name);
    let said = &own[..parts(head(name)).len()];
    let together = said.concat();
    let mut heard = vec![false; own.len()];
    let mut fit = Fit {
        unsaid: 0,
        unsure: 0,
        around: 0,
    };
    let mut named = false;
    for word in words {
        if word.text.contains(['/', '.']) {
            let rest = match lower.strip_prefix(&word.text) {
                Some(rest) => rest,
                None => lower.split_once(&format!("/{}", word.text))?.1,
            };
            // "src/lib" is src/lib.rs, and "src/li" will be.
            let whole = rest.is_empty() || !word.text.contains('.') && rest.rfind('.') == Some(0);
            if rest.starts_with('/') {
                fit.around += 1;
            } else if !rest.contains('/')
                && (whole || word.open && !(word.text.contains('.') && rest.contains('.')))
            {
                heard.fill(true);
                named = true;
                fit.unsure += usize::from(!whole);
            } else {
                return None;
            }
            continue;
        }
        if together == word.text {
            heard[..said.len()].fill(true);
            named = true;
            continue;
        }
        let near = own.iter().enumerate();
        let near = near.filter_map(|(i, part)| Some((close(part, word)?, i)));
        if let Some((off, i)) = near.min() {
            heard[i] = true;
            named = true;
            fit.unsure += usize::from(off);
        } else {
            let mut folders = folders.split('/').flat_map(parts);
            folders.find(|part| close(part, word) == Some(false))?;
            fit.around += 1;
        }
    }
    fit.unsaid = heard[..said.len()].iter().filter(|heard| !**heard).count();
    named.then_some(fit)
}

/// Whether a part of a name is this word: `false` for exactly, `true` for a beginning of it.
fn close(part: &str, word: &Word) -> Option<bool> {
    if part == word.text || word.text.len() > 2 && stem(part) == stem(&word.text) {
        return Some(false);
    }
    let begun = word.open && word.text.chars().count() > 2 && part.starts_with(&word.text);
    begun.then_some(true)
}

/// The better one first: by how it fits, then what lies nearer to the top.
pub(super) fn order(a: &(Fit, &str), b: &(Fit, &str)) -> Ordering {
    let depth = |path: &str| path.matches('/').count();
    let key = |it: &(Fit, &str)| (it.0, depth(it.1), it.1.len());
    key(a).cmp(&key(b)).then_with(|| a.1.cmp(b.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 12] = [
        "README.md",
        "Cargo.toml",
        "docs/README.md",
        "src/lib.rs",
        "src/checkout.rs",
        "src/checkout/form.rs",
        "src/ui/CheckoutForm.tsx",
        "src/ui/checkout_summary.tsx",
        "src/run_state.rs",
        "tests/checkout.rs",
        "akash-live/src/lib.rs",
        ".gitignore",
    ];

    fn best(said: &str) -> Vec<&'static str> {
        let open = said.ends_with('…');
        let said: Vec<String> = said
            .trim_end_matches('…')
            .split(' ')
            .map(str::to_owned)
            .collect();
        let fits = |words: Vec<Word>| {
            let found = FILES.iter().filter_map(|f| Some((fit(f, &words)?, *f)));
            found.collect::<Vec<_>>()
        };
        let mut found = fits(words(&said, open));
        if found.is_empty() {
            let files = FILES.map(str::to_owned);
            found = corrected(&said, &files).map(fits).unwrap_or_default();
        }
        found.sort_by(order);
        let first = found.first().map(|(fit, _)| *fit);
        let found = found.into_iter().filter(|(fit, _)| Some(*fit) == first);
        found.map(|(_, path)| path).collect()
    }

    #[test]
    fn a_file_is_found_by_its_name_or_by_words_of_it() {
        let typed = words(&["settings.json".into()], true);
        assert!(fit("settings.json.bak", &typed).is_none());
        for (said, wanted) in [
            ("readme", &["README.md", "docs/README.md"][..]),
            ("cargo toml", &["Cargo.toml"]),
            ("checkout.rs", &["src/checkout.rs", "tests/checkout.rs"]),
            ("checkout.r…", &["src/checkout.rs", "tests/checkout.rs"]),
            ("checkout.r", &[]),
            ("checkout.rs.bak", &[]),
            ("checkout form", &["src/ui/CheckoutForm.tsx"]),
            ("checkoutform", &["src/ui/CheckoutForm.tsx"]),
            ("checkout summary", &["src/ui/checkout_summary.tsx"]),
            ("checkout tests", &["tests/checkout.rs"]),
            ("run_state", &["src/run_state.rs"]),
            ("run sta…", &["src/run_state.rs"]),
            ("chekcout", &["src/checkout.rs", "tests/checkout.rs"]),
            ("src/lib", &["src/lib.rs", "akash-live/src/lib.rs"]),
            ("akash-live/src/lib.rs", &["akash-live/src/lib.rs"]),
            ("akash-live lib", &["akash-live/src/lib.rs"]),
            (".gitignore", &[".gitignore"]),
            ("checkout2", &[]),
            ("checkout payment", &[]),
            ("ui", &[]),
        ] {
            assert_eq!(best(said), wanted, "{said}");
        }
    }
}
