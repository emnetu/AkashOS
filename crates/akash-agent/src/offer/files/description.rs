//! File descriptions that can be checked against the known paths alone.
//! A language or a kind restricts the candidates. It cannot supply the
//! missing subject of a question about what the project does.

use akash_proto::Offer;

use super::{Asked, Files, Here, fit, matching, pieces};
use crate::offer::{Told, said};

#[derive(Debug, Clone, Copy)]
pub(super) enum Kind {
    Source,
    Test,
    Script,
    Extensions(&'static str),
}

impl Kind {
    fn named(word: &str) -> Option<Self> {
        let extensions = match word {
            "test" | "tests" | "spec" | "specs" => return Some(Self::Test),
            "source" | "code" | "module" | "component" => return Some(Self::Source),
            "script" => return Some(Self::Script),
            "image" | "picture" | "graphic" => "jpg jpeg png webp svg gif avif ico",
            "stylesheet" | "styles" | "styling" => "css scss sass less",
            "documentation" | "guide" | "manual" | "notes" => "md mdx rst txt adoc",
            "rust" => "rs",
            "python" => "py pyw",
            "javascript" => "js jsx mjs cjs",
            "typescript" => "ts tsx mts cts",
            "go" => "go",
            "java" => "java",
            "ruby" => "rb",
            "html" => "html htm",
            "css" => "css",
            "json" => "json",
            "yaml" => "yaml yml",
            "markdown" => "md mdx",
            _ => return None,
        };
        Some(Self::Extensions(extensions))
    }

    pub(super) fn matches(self, path: &str) -> bool {
        let extension = path.rsplit_once('.').map_or("", |(_, ext)| ext);
        let one_of = |list: &str| {
            list.split_whitespace()
                .any(|ext| extension.eq_ignore_ascii_case(ext))
        };
        match self {
            Self::Source => one_of(
                "rs ts tsx js jsx mjs cjs py go java rb cpp c h hpp cs php swift kt lua vue svelte",
            ),
            Self::Script => one_of("sh bash zsh ps1 cmd bat py rb js mjs ts"),
            Self::Extensions(list) => one_of(list),
            Self::Test => fit::parts(path)
                .iter()
                .any(|part| matches!(part.as_str(), "test" | "tests" | "spec" | "specs")),
        }
    }

    pub(super) fn folder_supports(self, path: &str) -> bool {
        let Some((folder, _)) = path.rsplit_once('/') else {
            return false;
        };
        folder.split('/').any(|dir| match self {
            Self::Script => matches!(dir, "scripts" | "bin" | "tools"),
            Self::Source => matches!(dir, "src" | "lib" | "source"),
            _ => false,
        })
    }
}

/// The path matcher still has to account for every word left after the
/// request, project and kind. In particular, don't drop unknown names.
pub(in crate::offer) fn described(
    text: &str,
    here: &Here,
    files: Files<'_>,
    told: &dyn Fn() -> Told,
) -> Option<Vec<Offer>> {
    let words = pieces(text);
    let first = words.first()?.as_str();
    let location = first == "where";
    let opening = matches!(first, "open" | "show" | "find" | "read" | "locate");
    let wants = matches!(words.as_slice(), [i, verb, ..] if i == "i" && matches!(verb.as_str(), "need" | "want"));
    let noun = matches!(first, "the" | "a" | "an" | "which" | "file");
    let bare = words.len() == 1 && first.len() >= 3 && !text.trim_end().ends_with('?');
    if !(location
        || opening
        || wants
        || noun
        || bare
        || words.iter().any(|w| w == "file") && Kind::named(first).is_some())
    {
        return None;
    }
    let mut asked = Asked::default();
    let mut described = false;
    let mut explicit = false;
    let names = here.names();
    for (at, word) in said::read(&words, &names).iter().enumerate() {
        if let Some(place) = word.place {
            if asked.place.replace(place).is_some() {
                return None;
            }
            continue;
        }
        let name = word.text.as_str();
        if at == 0 && (location || opening || first == "which") || wants && at < 2 {
            continue;
        }
        match name {
            "a" | "an" | "the" | "in" | "inside" | "of" | "for" | "with" | "please" | "called"
            | "named" => {}
            "is" | "are" if location => {}
            "file" => explicit = true,
            "that" | "where" | "which"
                if explicit
                    || !asked.kinds.is_empty()
                    || asked.name.last().is_some_and(|n| n == "thing") =>
            {
                if asked.name.last().is_some_and(|n| n == "thing") {
                    asked.name.pop();
                }
                described = true;
            }
            "implements" | "defines" | "handles" | "draws" | "renders" | "lives" | "happens"
            | "it"
                if described => {}
            "folder" | "directory" | "files" | "and" | "or" | "not" | "never" => return None,
            _ => {
                if !bare && let Some(kind) = Kind::named(name) {
                    asked.kinds.push(kind);
                } else if name.is_empty() {
                    return None;
                } else {
                    asked.name.push(word.text.clone());
                }
            }
        }
    }
    let qualified = explicit || !asked.kinds.is_empty() || described;
    if asked.name.is_empty()
        || !qualified && asked.place.is_none() && here.place()?.project.is_none()
    {
        return None;
    }
    if !qualified && !location && !bare && asked.name.len() < 2 {
        return None;
    }
    let local = told();
    if local.exact
        || local.person
        || local.time
        || local.state
        || local.day
        || local.counted
        || local.refused.is_some()
        || !qualified && (!local.kinds.is_empty() || local.subject)
        || local.item && words.iter().any(|w| w == "notes")
    {
        return None;
    }
    // Never try to complete a path from just the first letters of a description.
    asked.file = qualified;
    asked.verb = Some(if bare {
        super::Verb::Bare
    } else {
        super::Verb::Open
    });
    matching(asked, false, here, files)
}
