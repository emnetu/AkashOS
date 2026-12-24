//! A question about a project itself: "How does the board decide which ferries to show?"
//!
//! Even inside a project a question needs a connection to the code or a name there.
//! From further away it has to name the project,
//! or a file in it. Only an agent can read files, so without one there is a search instead.

use akash_proto::{Deed, Offer, Place, ProviderId};

use crate::intent::lexicon::lexicon;

use super::{
    Files, Here, Told, called, files, go_to, is_software, offer,
    said::{self, *},
};

/// Who could read a project for somebody right now. Only asked when it matters.
pub type Reader<'a> = &'a dyn Fn() -> Option<ProviderId>;

/// What a question can begin with, besides the words that ask.
const ASKING: &[&str] = &[
    "tell me about",
    "walk me through",
    "give me an overview",
    "explain",
    "describe",
    "summarise",
    "summarize",
    "help me understand",
    "i wonder",
    "i do not get",
    "i do not understand",
    "any idea",
    "show me how",
    "show me where",
    "show me why",
];
const FIRST: &str = "how what why where when which who whose is are was were does do did can could
    should would will has have";

/// Whether somebody wants to know something. "Can you order a pizza?" wants something done.
fn asks(text: &str, words: &[String]) -> bool {
    let word = |at: usize| words.get(at).map_or("", String::as_str);
    if word(0) == "do" && word(1) == "not" {
        return false;
    }
    if matches!(word(0), "can" | "could" | "would" | "will") && word(1) == "you" {
        let polite = if word(2) == "please" { 3 } else { 2 };
        return asks("", &words[polite.min(words.len())..]);
    }
    let begins = |phrase: &&str| {
        let phrase = phrase.split(' ');
        words.len() > phrase.clone().count() && phrase.zip(words).all(|(a, b)| a == b)
    };
    let first = |word: &str| FIRST.split_whitespace().any(|w| w == word);
    let told = word(0) == "tell" && word(1) == "me" && first(word(2));
    text.trim_end().ends_with('?') || told || first(word(0)) || ASKING.iter().any(begins)
}

/// Whether it is about what somebody has in front of them, "why do we round down here", or asks
/// how something works. Their things may explain every word of it, and still not answer it.
fn about_code(words: &[String], told: &Told) -> bool {
    let time = |word: &String| told.time || lexicon().days().any(|day| day == word);
    let points = (0..words.len()).any(|at| match words[at].as_str() {
        "here" => true,
        "this" => words.get(at + 1).is_none_or(|next| !time(next)),
        _ => false,
    });
    let has = |all: &[&str]| words.iter().any(|word| all.contains(&word.as_str()));
    let ends = |all: &[&str]| {
        words
            .last()
            .is_some_and(|word| all.contains(&word.as_str()))
    };
    let first = words[0].as_str();
    points
        || has(&["happens"]) && has(&["when", "if"])
        || first == "how" && ends(&["work", "works"])
        || first == "how" && has(&["calculated", "computed", "implemented", "decide", "decides"])
        || has(&["how"]) && matches!(words, [.., verb, out] if verb == "worked" && out == "out")
        || first == "what" && words[1] == "does" && ends(&["do"])
}

pub(crate) fn offers(
    text: &str,
    here: &Here,
    files: Files<'_>,
    told: &dyn Fn() -> Told,
    reader: Reader<'_>,
) -> Vec<Offer> {
    let cached = std::cell::OnceCell::new();
    let told = || cached.get_or_init(told).clone();
    files::described(text, here, files, &told)
        .or_else(|| asked(text, here, files, &told, reader))
        .unwrap_or_default()
}

fn asked(
    text: &str,
    here: &Here,
    files: Files<'_>,
    told: &dyn Fn() -> Told,
    reader: Reader<'_>,
) -> Option<Vec<Offer>> {
    let words = files::pieces(text);
    if words.len() < 3 || !asks(text, &words) || super::needs::about_runs(text, here) {
        return None;
    }
    let names = here.names();
    let read = said::read(&words, &names);
    let told = told();
    let kind = |word: &str| {
        told.kinds
            .iter()
            .any(|said| said.split(' ').next() == Some(word))
    };
    // A project can be called "notes", and "my notes" are still no project.
    let named = read
        .iter()
        .filter(|word| !kind(&word.text))
        .find_map(|word| word.place);
    let telling: Vec<&String> = words
        .iter()
        .filter(|word| files::is_name(word) || tells(word))
        .collect();
    // In "the email field" the email says what kind of field it is.
    let kept = words
        .windows(2)
        .any(|pair| kind(&pair[0]) && !is_software(&pair[1]))
        || words.last().is_some_and(|word| kind(word));
    // What was is more often about them than how something is now.
    let was = ["did", "was", "were", "had", "has", "have"];
    let mut start = words.iter().take(2);
    let past = start.any(|word| was.contains(&word.as_str()));
    let enough = if past { 0.45 } else { 0.55 };
    let how = about_code(&words, &told);
    let explained = !how && told.explained.is_some_and(|all| all > enough);
    // "Walk me through the code" only says to whom.
    let me = words.iter().skip(2).any(|word| word == "me");
    let here_is = here.place().filter(|place| place.project.is_some());
    // "My trains" are no part of a project, unless something in it is called that.
    let own = words.windows(2).any(|pair| {
        let all = here_is.and_then(|place| files(place.project.as_ref()?));
        let known = is_software(&pair[1]) || all.is_some_and(|all| files::holds(&all, &pair[1]));
        pair[0] == "my" && tells(&pair[1]) && !known
    });
    let plain = told.person
        || me
        || own
        || told.time
        || told.state
        || told.counted
        || told.day
        || told.refused.is_some()
        || kept;
    // One word says too little, unless software is made of it: "who's coming", "what's next".
    let software = words.iter().any(|word| is_software(word) && !kind(word));
    let thin = telling.len() < 2 && !how && !software;
    let written = words.iter().any(|word| files::is_name(word));
    let sure = named.is_some() || written;
    if plain && !sure {
        return None;
    }
    let holds = |place: &&Place| {
        let files = place.project.as_ref().and_then(files);
        files.is_some_and(|files| {
            if written {
                // A word like "login" in a different project doesn't
                // outweigh the actual name of the file in the question.
                telling
                    .iter()
                    .filter(|w| files::is_name(w))
                    .all(|word| files::holds(&files, word))
            } else {
                telling.iter().any(|word| files::holds(&files, word))
            }
        })
    };
    let place = if named.is_some() {
        here.meant(named).into_iter().next()?
    } else if let Some(here_is) = here_is {
        here_is
    } else {
        // "What does deeds.rs do" can only be about the one project that has it.
        let mut having = here.places.iter().filter(holds);
        let (only, more) = (having.next()?, having.next());
        if more.is_some() {
            return None;
        }
        only
    };
    // "What broke the checkout" can be about a mail as well as about checkout.rs. Then both are
    // there, and what is certain to have an answer comes first.
    let second = !sure && (explained || thin);
    if second && here_is.is_none() || !sure && !how && !software && !holds(&place) {
        return None;
    }
    let ask = offer(
        "Ask about your mail, notes and plans",
        match here.settings.provider {
            Some(provider) => format!(
                "{} gets the question and short extracts from what matches.",
                name(provider)
            ),
            None => "Answered on this computer, without a model.".into(),
        },
        Deed::Ask {
            request: text.trim().to_owned(),
        },
    );
    let Some(project) = place.project.clone() else {
        return Some(vec![go_to(place), ask]);
    };
    let Some(reader) = reader() else {
        if second {
            return None;
        }
        let there = files(&project).unwrap_or_default();
        // "In this project" and its name say where to look, and "page" is in every other file.
        let where_ = |word: &str| {
            let said = &said::read(&[word.to_owned()], &[])[0];
            said.roles.meets(PROJECT) || said::names(word, std::slice::from_ref(&place.name))
        };
        let verbs =
            "work works working keep keeps decide decides happen happens get gets come comes";
        let rank = |word: &&&String| match () {
            _ if files::is_name(word) => 0,
            _ if files::holds(&there, word) && !is_software(word) => 1,
            _ if is_software(word) => 4,
            _ if word.ends_with("ed") => 3,
            _ => 2,
        };
        let sought = telling
            .iter()
            .filter(|word| !where_(word) && !verbs.split_whitespace().any(|verb| verb == **word));
        let search = sought.min_by_key(rank).map(|word| {
            let typed = text
                .split_whitespace()
                .map(|w| w.trim_matches(['"', '“', '”', '.', ',', '?', '!']))
                .find(|w| w.eq_ignore_ascii_case(word))
                .unwrap_or(word);
            offer(
                format!("Find “{typed}” in {}", called(place)),
                "Shows every line with this word, if there is one.",
                Deed::Find {
                    project: Some(project),
                    words: format!("find {typed}"),
                },
            )
        });
        let connect = offer(
            "Connect an AI to ask about the code",
            "Copilot can read a project, once you sign in with GitHub. It changes nothing.",
            Deed::Connect {
                provider: ProviderId::Copilot,
            },
        );
        return Some(search.into_iter().chain([connect]).collect());
    };
    let question = text.trim().to_owned();
    let read = offer(
        format!("Ask about {}", called(place)),
        format!(
            "{} reads the project's files. It changes nothing.",
            name(reader)
        ),
        Deed::AskProject { project, question },
    );
    Some(if second {
        vec![ask, read]
    } else {
        vec![read, ask]
    })
}

/// Whether a word says what a question is about, instead of only asking it.
fn tells(word: &str) -> bool {
    let said = &said::read(&[word.to_owned()], &[])[0];
    let small = TINY | SMALL | I | IS | WHAT | WHERE | HOW | WHY | WHEN | NOT | DONE;
    let asking = "who whom whose do does did can could should would will has have been any anything
        may might must about if than but happens happen happened happening";
    word.len() > 2 && !said.roles.meets(small) && !asking.split_whitespace().any(|w| w == word)
}

fn name(provider: ProviderId) -> &'static str {
    match provider {
        ProviderId::Claude => "Claude",
        ProviderId::Gpt => "GPT",
        ProviderId::Copilot => "Copilot",
    }
}
