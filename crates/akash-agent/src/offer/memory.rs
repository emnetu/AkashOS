//! "Export my memory": what AkashOS remembers as a file, and back from one. Both only open the
//! place for it.

use akash_proto::{Deed, Offer};

use super::{offer, said::slipped};

const MEMORY: &[&str] = &["memory", "memories"];
const OUT: &[&str] = &["export", "download", "backup"];
const IN: &[&str] = &["import", "restore", "upload"];
/// These are said of much else, too, so it has to be "my memory" or "memories".
const SAVE: &[&str] = &["save", "copy", "back"];
const LOAD: &[&str] = &["load", "bring"];
const AROUND: &str =
    "a an all and another as back can computer could do file files folder from here how i
    in into is it like me my of on one other our out please somewhere the them this to up want what
    would you your akashos json now everything";

/// `None` as soon as one word says something else: "export the memories table".
pub(super) fn offers(words: &[String]) -> Option<Vec<Offer>> {
    let is = |all: &[&str], word: &str| {
        all.iter()
            .any(|known| *known == word || slipped(word, known))
    };
    let around = |word: &str| AROUND.split_whitespace().any(|known| known == word);
    let last = words.last()?;
    // "Export my mem"
    let begun =
        |word: &String| word == last && word.len() > 2 && "memories".starts_with(word.as_str());
    let memory = |word: &&String| is(MEMORY, word) || begun(word);
    let said = words.iter().find(memory)?;
    let has = |all: &[&str]| words.iter().any(|word| is(all, word));
    let mine = said.ends_with("ies") || words.windows(2).any(|w| w[0] == "my" && memory(&&w[1]));
    let known = |word: &String| {
        let verb = [OUT, IN, SAVE, LOAD].iter().any(|all| is(all, word));
        verb || memory(&word) || around(word)
    };
    if !words.iter().all(known) {
        return None;
    }
    let out = has(OUT) || mine && has(SAVE) && !has(IN) && !has(LOAD);
    let back = has(IN) || mine && has(LOAD);
    let (label, effect, deed) = match (out, back) {
        (true, false) => (
            "Export your memory",
            "Opens its page. A file is only saved when you press the button there.",
            Deed::ShowMemoryExport,
        ),
        (false, true) => (
            "Import memories",
            "Opens the memory page. Nothing is added before you choose a file.",
            Deed::ShowMemoryImport,
        ),
        _ => return None,
    };
    Some(vec![offer(label, effect, deed)])
}
