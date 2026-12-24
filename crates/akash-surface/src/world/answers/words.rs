//! What somebody says about an answer. The answer is whole without it and stands at once.
//! The words get their room in the first frame and keep it, so nothing moves when they
//! come, when they are few, or when there are none.

use std::time::Duration;

use akash_proto::{Coming, Notice, NoticeReason, ProviderId, Room, Sentence, ViewSpec, Words};
use leptos::prelude::*;

use super::{Body, Drill, Here, WHOLE, Way, loses_focus, question::name};
use crate::{
    canvas::cards::format::typeset,
    live,
    onboarding::plan,
    world::{focus, memory},
};

/// Whoever says nothing for longer than this is no longer said to be reading.
const LONG: Duration = Duration::from_secs(8);
/// A shorter title could be any word of a sentence.
const NAME: usize = 4;

/// What was said so far.
#[derive(Clone)]
pub struct Spoken {
    pub words: Words,
    /// What ended it, if the service said so.
    pub reason: Option<NoticeReason>,
}

impl From<&Words> for Spoken {
    fn from(words: &Words) -> Self {
        Self {
            words: words.clone(),
            reason: None,
        }
    }
}

impl Spoken {
    /// The same place, for whoever is asked once more.
    pub fn again(words: &Words) -> Self {
        let (provider, room) = (words.provider, words.room);
        Self::from(&Words::new(Coming { provider, room }))
    }

    pub fn stop(&mut self, notice: Notice) {
        self.reason = Some(notice.reason);
        self.words.stopped = Some(live::why(notice));
    }

    fn now(&self, over: bool) -> Now {
        match (self.words.sentences.is_empty(), &self.words.stopped) {
            (true, None) if over => Now::Silent,
            (true, None) => Now::Reading,
            (true, Some(_)) => Now::Failed,
            (false, None) => Now::Speaking,
            (false, Some(_)) => Now::BrokenOff,
        }
    }
}

/// Whether the second answer shows nothing that the first one doesn't. Then only the words
/// about it are new.
pub fn same(a: &ViewSpec, b: &ViewSpec) -> bool {
    let words = |view: &ViewSpec| view.words.as_ref().map(|it| (it.provider, it.room));
    (words(a), &a.title, &a.summary, a.layout) == (words(b), &b.title, &b.summary, b.layout)
        && (&a.cards, &a.evidence, &a.followups) == (&b.cards, &b.evidence, &b.followups)
}

#[derive(Clone, Copy, PartialEq)]
enum Now {
    Reading,
    Speaking,
    Silent,
    Failed,
    BrokenOff,
}

/// `reads` is what they have in front of them: "these three messages".
#[component]
pub fn Said(body: Body, provider: ProviderId, room: Room, reads: String) -> impl IntoView {
    let Here { world, thing, .. } = Here::expect();
    let shell = world.shell;
    let who = name(provider);
    let of = move |what: fn(&Spoken) -> Option<String>| {
        body.spoken
            .with(|spoken| spoken.as_ref().and_then(what))
            .filter(|said| !said.is_empty())
    };
    let now = Memo::new(move |_| {
        let over = body.over.get();
        let now = |spoken: &Option<Spoken>| spoken.as_ref().map(|spoken| spoken.now(over));
        body.spoken.with(now).unwrap_or(Now::Silent)
    });
    let late = RwSignal::new(false);
    Effect::new(move |timer: Option<Option<TimeoutHandle>>| {
        if let Some(timer) = timer.flatten() {
            timer.clear();
        }
        late.set(false);
        let waits = now.get() == Now::Reading;
        waits.then(|| set_timeout_with_handle(move || _ = late.try_set(true), LONG).ok())?
    });
    let failed = Memo::new(move |_| matches!(now.get(), Now::Failed | Now::BrokenOff));
    Effect::new(move |was: Option<bool>| {
        let now = failed.get();
        if was == Some(true) && !now && loses_focus(world, thing) {
            focus::to_field(world, thing, WHOLE.into());
        }
        now
    });
    let says = move || match now.get() {
        Now::Reading if late.get() => " hasn\u{2019}t answered yet".to_owned(),
        Now::Reading => format!(" is reading {reads}"),
        Now::Silent => " had nothing to add".into(),
        Now::Failed => " couldn\u{2019}t say anything about it".into(),
        Now::Speaking | Now::BrokenOff => {
            let model = of(|spoken| Some(spoken.words.model.clone()));
            let why = of(|spoken| spoken.words.stopped.clone());
            let facts = model.into_iter().chain(why);
            facts.map(|fact| format!(" \u{b7} {fact}")).collect()
        }
    };
    let shared = move || body.over.get().then(|| memory::cited(world, body.asking));
    let again = move || {
        let limited = body.spoken.with(|spoken| {
            spoken.as_ref().and_then(|spoken| spoken.reason) == Some(NoticeReason::UsageLimit)
        });
        let left = (limited && plan::using(shell)).then(|| {
            view! {
                " "
                <a class="link" href=plan::USAGE target="_blank" rel="noopener noreferrer">
                    "See what is left in ChatGPT"
                </a>
            }
        });
        view! {
            <button
                type="button"
                class="link"
                data-field=WHOLE
                on:click=move |_| body.begin(world, false, || {})
            >
                "Try again"
            </button>
            {left}
        }
    };
    let sentences = move || {
        let said = body.spoken.with(|spoken| {
            let said = spoken.as_ref().map(|spoken| &spoken.words.sentences);
            said.cloned().unwrap_or_default()
        });
        said.into_iter().enumerate()
    };
    let size = match room {
        Room::Short => "short",
        Room::Long => "long",
    };
    let state = move || match now.get() {
        Now::Reading => "coming",
        Now::Speaking => "said",
        Now::Silent => "silent",
        Now::Failed | Now::BrokenOff => "stopped",
    };
    view! {
        <section class="w-answer-words" data-testid="words" data-room=size data-state=state>
            <p class="w-answer-by line">
                <span>
                    <strong>{who}</strong>
                    {says}
                    {shared}
                </span>
                {move || (now.get() == Now::BrokenOff).then(again)}
            </p>
            <div class="prose" data-fill=fill(room) aria-live="polite">
                <p>
                    <For each=sentences key=|(number, _)| *number let((_, sentence))>
                        <span>{linked(&sentence)} " "</span>
                    </For>
                    {move || {
                        (now.get() == Now::Failed)
                            .then(|| {
                                let why = of(|spoken| spoken.words.stopped.clone());
                                view! { <small>{why} " " {again()}</small> }
                            })
                    }}
                </p>
            </div>
        </section>
    }
}

/// Words nobody sees or hears, as many as may ever be said here. They hold the room open, so
/// it is right at every width and for every size of text.
fn fill(room: Room) -> String {
    const WORDS: &str = "as many words as may ever stand here, so that nothing around them moves ";
    let most = room.letters();
    WORDS.chars().cycle().take(most + most / 12).collect()
}

/// A sentence. What it calls by its name can be opened there.
fn linked(sentence: &Sentence) -> impl IntoView + use<> {
    let text = typeset(&sentence.text);
    let named = sentence.about.iter().map(|named| typeset(&named.title));
    let parts = split(&text, &named.collect::<Vec<_>>());
    let parts = parts.into_iter().map(|(part, which)| match which {
        None => part.into_any(),
        Some(which) => {
            let way = Way::open(&sentence.about[which].id, &part);
            view! { <Drill way>{part}</Drill> }.into_any()
        }
    });
    parts.collect_view()
}

/// The parts of a text, and which of these names each of them is.
fn split(text: &str, names: &[String]) -> Vec<(String, Option<usize>)> {
    let whole = |at: usize, name: &str| {
        let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        !letter(text[..at].chars().next_back()) && !letter(text[at + name.len()..].chars().next())
    };
    let mut found: Vec<(usize, usize)> = Vec::new();
    for (which, name) in names.iter().enumerate() {
        let long = name.chars().count() >= NAME;
        let at = text.match_indices(name.as_str()).map(|(at, _)| at);
        let at = at.filter(|_| long).find(|&at| whole(at, name));
        found.extend(at.map(|at| (at, which)));
    }
    // Of two names that begin at the same place the longer one is meant.
    found.sort_by_key(|&(at, which)| (at, std::cmp::Reverse(names[which].len())));
    let mut parts = Vec::new();
    let mut end = 0;
    for (at, which) in found {
        if at < end {
            continue;
        }
        parts.push((text[end..at].to_owned(), None));
        end = at + names[which].len();
        parts.push((text[at..end].to_owned(), Some(which)));
    }
    parts.push((text[end..].to_owned(), None));
    parts.retain(|(part, _)| !part.is_empty());
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_in_a_sentence_is_found_once_and_only_whole() {
        let names = |all: &[&str]| all.iter().map(|&it| it.to_owned()).collect::<Vec<_>>();
        let parts = |text: &str, all: &[&str]| -> Vec<String> {
            let parts = split(text, &names(all)).into_iter();
            parts
                .map(|(part, which)| match which {
                    Some(which) => format!("[{which}:{part}]"),
                    None => part,
                })
                .collect()
        };
        assert_eq!(
            parts(
                "Answer Venue headcount first.",
                &["Venue", "Venue headcount"]
            ),
            ["Answer ", "[1:Venue headcount]", " first."]
        );
        assert_eq!(
            parts("The avenue is closed.", &["avenu"]),
            ["The avenue is closed."]
        );
        assert_eq!(parts("Tea.", &["Tea"]), ["Tea."]);
        assert_eq!(parts("Größe zählt.", &["Größe"]), ["[0:Größe]", " zählt."]);
    }

    #[test]
    fn the_room_is_never_smaller_than_what_may_be_said() {
        for room in [Room::Short, Room::Long] {
            assert!(fill(room).chars().count() > room.letters());
        }
    }
}
