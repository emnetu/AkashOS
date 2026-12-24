//! What the service understood of the words in the field, and what stands above what.
//!
//! `Enter` takes the first line, and this is the only place that decides which one it is:
//!
//! 1. A line whose own words were typed. Then something else that can be done, when every word
//!    belongs to it.
//! 2. The question itself. One or two words are rarely a question, so there it comes after 3.
//! 3. A file that is called that, or any file when somebody asked for files.
//! 4. What they have that fits the words: messages, tasks, events. Anybody can send a message
//!    with any title, so it never stands above something to do.
//! 5. The words inside files. That is only offered, below everything else, and not at all when
//!    the words were understood as something to do.
//!
//! That something can't be done is only said when no line of the window fits the words: the
//! service doesn't know everything the window can do.
//!
//! Lines that an area offers by its own names are there at once. What the service understood
//! comes a moment later and takes their place where both mean the same.

use akash_proto::{
    Deed, Glance, GlanceRequest, ItemKind, MachineQuestion, Offer, Setting, SettingName, WhyNot,
};
use leptos::{prelude::*, task::spawn_local};
use web_sys::AbortController;

use super::{
    found::{Found, Row},
    words::Words,
};
use crate::{
    canvas::cards::format::Clock,
    live,
    world::{answers, areas, state::World},
};

/// Nobody reads more than this while writing.
const MOST: usize = 8;
/// The same above what was found.
const FEW: usize = 3;
/// How many of their things stand there.
const THEIRS: usize = 3;

/// What the service made of the words.
#[derive(Debug, Clone, Default)]
pub struct Understood {
    /// The words as they were then.
    text: String,
    pub offers: Vec<Offer>,
    /// What they have that fits, the best first.
    pub theirs: Vec<Theirs>,
}

/// One thing of theirs, as a line that opens it.
#[derive(Debug, Clone, PartialEq)]
pub struct Theirs {
    line: Offer,
    /// Somebody else chose its title, so the title alone doesn't make it the first line.
    sent: bool,
}

#[derive(Clone, Copy)]
pub struct Meant {
    understood: RwSignal<Understood>,
    asked: StoredValue<Option<AbortController>, LocalStorage>,
    turn: StoredValue<u32>,
}

impl Meant {
    pub fn new() -> Self {
        Self {
            understood: RwSignal::new(Default::default()),
            asked: StoredValue::new_local(None),
            turn: StoredValue::new(0),
        }
    }

    /// Asks the service about every change of the words.
    pub fn follow(self, world: World, found: Memo<Option<Found>>) {
        Effect::new(move |_| {
            let text = world.asking.text.get();
            // Keep the original text for matching replies. The optional look outside
            // the project is about "parcel", not the instruction "file parcel".
            let query = found
                .with_untracked(|found| {
                    found
                        .as_ref()?
                        .search
                        .as_ref()
                        .map(|search| search.query.clone())
                })
                .unwrap_or_else(|| text.clone());
            let asks = world.asking.open.get() && !query.trim().is_empty() && !world.sample;
            self.stop();
            if asks {
                self.ask(world, text, query);
            } else {
                self.nothing(text);
            }
        });
    }

    fn nothing(self, text: String) {
        self.understood.set(Understood {
            text,
            ..Default::default()
        });
    }

    fn stop(self) {
        if let Some(asked) = self.asked.try_update_value(Option::take).flatten() {
            asked.abort();
        }
    }

    fn ask(self, world: World, text: String, query: String) {
        let Ok(controller) = AbortController::new() else {
            self.nothing(text);
            return;
        };
        let signal = controller.signal();
        self.asked.set_value(Some(controller));
        self.turn.update_value(|turn| *turn = turn.wrapping_add(1));
        let request = GlanceRequest {
            seq: self.turn.get_value(),
            query,
            utc_offset_min: world.shell.offset_min,
            at: world.here().map(|place| place.id.get_value()),
            in_code: areas::is_at_code(world),
        };
        spawn_local(async move {
            let answer = live::glance(request, &signal).await;
            if signal.aborted() {
                return;
            }
            // Without the service the lines of the areas are still there.
            let Ok(glance) = answer else {
                return self.nothing(text);
            };
            let clock = Clock {
                now_ms: world.shell.now_ms.get_untracked(),
                offset_min: world.shell.offset_min,
            };
            let offers = possible(answered(glance.offers.clone(), &text));
            self.understood.set(Understood {
                text,
                theirs: theirs(&glance, clock),
                offers,
            });
        });
    }

    /// Whether the service hasn't answered yet for the words as they are now. What it
    /// understood of the words before stays in sight until then, but `Enter` waits.
    pub fn is_pending(self, world: World) -> bool {
        let current = world.asking.text.get();
        self.understood.with(|it| it.text != current)
    }

    pub fn has_hits(self, world: World) -> bool {
        let current = world.asking.text.get();
        self.understood
            .with(|it| it.text == current && !it.theirs.is_empty())
    }

    /// What was understood, without the files that the list below has as well. While that is
    /// still looking, it may have them in a moment, and nothing may move under a hand then.
    pub fn now(self, world: World, below: Option<&Found>) -> Understood {
        let mut understood = self.understood.get();
        if below.is_some_and(|below| below.looking) {
            understood.theirs.clear();
        }
        let offers = &mut understood.offers;
        // A refresh can change the day while a reply is in flight or already visible.
        if world.sample_day.get().is_some() {
            in_sample_day(offers);
        }
        offers.retain(|offer| match (&offer.deed, below) {
            (Deed::OpenFile { path, .. }, Some(below)) => !below.looking && !has(below, path),
            _ => true,
        });
        understood
    }
}

fn in_sample_day(offers: &mut Vec<Offer>) {
    let unavailable = |offer: &Offer| match offer.deed {
        Deed::PrepareRun { .. } => Some("You can’t start an agent in the sample day."),
        Deed::OpenFile { .. }
        | Deed::Find { .. }
        | Deed::Compare { .. }
        | Deed::AskProject { .. } => Some("The sample day has no project files."),
        Deed::ShowVersions { .. } | Deed::GoBack { .. } | Deed::KeepVersion { .. } => {
            Some("Earlier versions aren’t available in the sample day.")
        }
        Deed::Connect { .. }
        | Deed::Disconnect { .. }
        | Deed::ShowSettings {
            about: Some(SettingName::Provider),
        }
        | Deed::Set {
            to: Setting::Provider(_),
            ..
        } => Some("Connections are off in the sample day."),
        Deed::OpenServer { .. } => Some("You can’t open a local server in the sample day."),
        _ => None,
    };
    if let Some(reason) = offers.first().and_then(unavailable) {
        // Enter must not fall through to a message that happens to match the request.
        *offers = vec![Offer {
            label: reason.into(),
            effect: String::new(),
            way_back: true,
            deed: Deed::NotPossible {
                what: reason.into(),
                why: WhyNot::NoMatch,
            },
        }];
    } else {
        offers.retain(|offer| unavailable(offer).is_none());
    }
}

/// The things of theirs that fit the words. When none does, the service has what matters now
/// instead, and that is nothing the words are about.
fn theirs(glance: &Glance, clock: Clock) -> Vec<Theirs> {
    let hits = glance.hits.iter().filter(|hit| hit.score > 0.0);
    hits.take(THEIRS)
        .map(|hit| Theirs {
            line: answers::found(&hit.item, clock),
            sent: hit.item.kind() == ItemKind::Email,
        })
        .collect()
}

/// How much memory is in use is an answer here, so its line asks for it.
fn answered(mut offers: Vec<Offer>, text: &str) -> Vec<Offer> {
    for offer in &mut offers {
        if let Deed::ShowMachine {
            about: MachineQuestion::Memory,
        } = offer.deed
        {
            offer.deed = Deed::Ask {
                request: text.trim().to_owned(),
            };
        }
    }
    offers
}

/// Without what this window has no way to do yet. If nothing else is left, the first of
/// them says so.
fn possible(mut offers: Vec<Offer>) -> Vec<Offer> {
    offers.retain(|offer| areas::knows(&offer.deed));
    let first = offers.first().cloned();
    offers.retain(|offer| areas::missing(&offer.deed).is_none());
    if offers.is_empty()
        && let Some(first) = first
        && let Some(what) = areas::missing(&first.deed)
    {
        offers.push(Offer {
            effect: format!("This window can't {what} yet"),
            deed: Deed::NotPossible {
                what: format!("{what} in this window"),
                why: WhyNot::Yet,
            },
            ..first
        });
    }
    offers
}

/// What stands above the files that were found, and what stands below them.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Lines {
    pub above: Vec<Offer>,
    pub below: Vec<Offer>,
}

/// Puts everything that fits the words into the order in which `Enter` would take it.
pub fn ordered(
    words: &Words,
    understood: Understood,
    others: Vec<Offer>,
    question: Option<Offer>,
    found: Option<&Found>,
) -> Lines {
    // The page about the computer is offered only when every word is about that, and there
    // someone can do something about it. An amount of memory is an answer of its own.
    let page = |offer: &Offer| match offer.deed {
        Deed::ShowMachine { about } => about != MachineQuestion::Memory,
        _ => false,
    };
    let (exact, others): (Vec<_>, Vec<_>) = others
        .into_iter()
        .partition(|offer| page(offer) || words.are(&offer.label));
    // Whoever typed the beginning of a line means that line.
    let (begun, mut rest): (Vec<_>, Vec<_>) = others
        .into_iter()
        .partition(|offer| !words.is_empty() && words.begin(&offer.label));
    let inside: Vec<Offer> = rest
        .extract_if(.., |offer| looks_in_files(&offer.deed))
        .collect();
    // A project that only says something with these words isn't what they are about.
    let name = words.after(&["go to", "open", "show"]);
    let said = |offer: &Offer| matches!(offer.deed, Deed::Go { .. }) && !name.fit(&offer.label);
    let said: Vec<Offer> = rest.extract_if(.., |offer| said(offer)).collect();
    let refuses = |offer: &Offer| matches!(offer.deed, Deed::NotPossible { .. });
    let can = [&exact, &begun, &rest]
        .into_iter()
        .flatten()
        .any(|offer| !refuses(offer));
    let Understood {
        offers: mut understood,
        theirs,
        ..
    } = understood;
    understood.retain(|offer| !(can && refuses(offer)));
    // The service offers everybody who could answer. The window knows who is connected, so its
    // own line leads straight to the one that was named.
    let names_one = |offer: &Offer| match offer.deed {
        Deed::Connect { .. } => true,
        Deed::Set { ref to, .. } => to.name() == SettingName::Provider,
        _ => false,
    };
    if [&exact, &begun, &rest].into_iter().flatten().any(names_one) {
        let about = Some(SettingName::Provider);
        understood.retain(|offer| offer.deed != Deed::ShowSettings { about });
    }
    // The alternative to reading a project is the ordinary Ask, with the window's
    // current connection. Other Ask lines describe records that always stay here.
    if let Some(ask) = &question
        && let Deed::Ask { request } = &ask.deed
        && understood
            .iter()
            .any(|it| matches!(&it.deed, Deed::AskProject { question, .. } if question == request))
        && let Some(other) = understood.iter_mut().find(|it| it.deed == ask.deed)
    {
        other.effect.clone_from(&ask.effect);
    }
    let inside = if understood.is_empty() {
        inside
    } else {
        Vec::new()
    };
    let called = found.is_none_or(|found| is_called(words, found));
    let sentence = is_sentence(&words.text);
    let (asked, asked_later) = match sentence || !called {
        true => (question, None),
        false => (None, question),
    };
    // "Packing for" is on its way to a note, like the beginning of a file's name.
    let (titled, theirs): (Vec<_>, Vec<_>) = theirs
        .into_iter()
        .partition(|it| !sentence && !it.sent && words.begin(&it.line.label));
    let [titled, theirs] = [titled, theirs].map(|all| all.into_iter().map(|it| it.line));
    // Two sizes of the text stand beside each other, but not one that is there already.
    let add = |all: &mut Vec<Offer>, more: &mut dyn Iterator<Item = Offer>| {
        let new = |offer: &Offer| !all.iter().any(|other| is_same(&other.deed, &offer.deed));
        let new: Vec<Offer> = more.filter(new).collect();
        all.extend(new);
    };
    let (mut above, mut below) = (exact, Vec::new());
    for more in [understood, begun, rest] {
        add(&mut above, &mut more.into_iter());
    }
    let named = found.is_some_and(|found| called && !found.rows.is_empty());
    add(if named { &mut below } else { &mut above }, &mut { titled });
    add(&mut above, &mut asked.into_iter().chain(said));
    above.truncate(if found.is_some() { FEW } else { MOST });
    // Their other things stand right after the question, wherever that is.
    let there = named || asked_later.is_some();
    below.extend(asked_later);
    let new = |offer: &Offer| !above.iter().any(|other| other.deed == offer.deed);
    let theirs: Vec<Offer> = theirs.filter(new).collect();
    if there { &mut below } else { &mut above }.extend(theirs);
    below.extend(inside);
    Lines { above, below }
}

/// Whether this is said to somebody, and not the name of a file or a line to look for: it ends
/// with a question mark, or it is three words or more and nothing in it looks like code.
fn is_sentence(text: &str) -> bool {
    let looks = ["file", "find", "text", "word", "line", "open", "go"];
    let plain = |c: char| c.is_alphanumeric() || c.is_whitespace() || ",.'’-!%&“”\"".contains(c);
    let mut words = text.split_whitespace();
    let first = words.next().map(str::to_lowercase).unwrap_or_default();
    let more = words.count() > 1 && text.chars().all(plain);
    text.ends_with('?') || more && !looks.contains(&first.as_str())
}

/// The path as a row shows it.
fn shown(row: &Row) -> String {
    format!("{}{}", row.folder, row.title)
}

/// Whether that file was found too. "src/board.rs:8:21" is the same file, and more exact.
fn has(found: &Found, path: &str) -> bool {
    found.rows.iter().any(|row| {
        let row = shown(row);
        let rest = row.strip_prefix(path);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
    })
}

/// Whether what was found is called that. A search also takes names that only have the letters
/// somewhere, so "tasks" finds "tests/checkout.rs", and nobody meant that.
fn is_called(words: &Words, found: &Found) -> bool {
    let word = words.after(&["open", "go to"]).text.to_lowercase();
    let is_word = word.chars().all(char::is_alphanumeric);
    let is_it = |row: &Row| shown(row).to_lowercase().contains(&word);
    !is_word || found.asks.is_some() || found.rows.first().is_none_or(is_it)
}

/// Whether it only looks for the words themselves.
fn looks_in_files(deed: &Deed) -> bool {
    let sought = |words: &String| {
        words
            .strip_prefix("find ")
            .is_some_and(|rest| !rest.is_empty())
    };
    matches!(deed, Deed::Find { words, .. } if sought(words))
}

/// Whether two lines would do the same, however they are worded. A setting has one line.
fn is_same(a: &Deed, b: &Deed) -> bool {
    let setting = |deed: &Deed| match deed {
        Deed::Set { to, .. } => Some(to.name()),
        Deed::ShowSettings { about } => *about,
        _ => None,
    };
    match (a, b) {
        (Deed::Compare { project: a, .. }, Deed::Compare { project: b, .. }) => a == b,
        (Deed::PrepareRun { .. }, Deed::PrepareRun { .. }) => true,
        // One page shows who takes the time and the memory of the computer.
        (Deed::ShowMachine { .. }, Deed::ShowMachine { .. }) => true,
        _ => a == b || setting(a).is_some() && setting(a) == setting(b),
    }
}

#[cfg(test)]
mod tests {
    use akash_proto::{
        Email, Hit, Importance, Item, ItemBody, ItemId, Note, Person, PlaceId, ProjectId,
        ProviderId,
    };

    use super::*;

    fn offer(label: &str, deed: Deed) -> Offer {
        Offer {
            label: label.into(),
            effect: String::new(),
            way_back: true,
            deed,
        }
    }

    fn heard(offers: Vec<Offer>) -> Understood {
        Understood {
            offers,
            ..Default::default()
        }
    }

    fn labels(offers: &[Offer]) -> Vec<&str> {
        offers.iter().map(|offer| offer.label.as_str()).collect()
    }

    #[test]
    fn the_sample_day_keeps_local_settings_history_and_reviews_in_order() {
        let keeps = vec![
            offer("Settings", Deed::ShowSettings { about: None }),
            offer(
                "Size",
                Deed::ShowSettings {
                    about: Some(SettingName::TextSize),
                },
            ),
            offer(
                "Wrap",
                Deed::Set {
                    was: Setting::WrapLines(false),
                    to: Setting::WrapLines(true),
                },
            ),
            offer("History", Deed::ShowHistory),
            offer("Bin", Deed::ShowBin),
            offer("Undo", Deed::Undo { change: None }),
            offer(
                "Pull requests",
                Deed::ShowPulls {
                    project: None,
                    number: None,
                },
            ),
        ];
        let mut mixed = keeps.clone();
        mixed.insert(
            1,
            offer(
                "Change provider",
                Deed::Set {
                    was: Setting::Provider(Some(ProviderId::Gpt)),
                    to: Setting::Provider(None),
                },
            ),
        );
        mixed.push(offer(
            "Keep this version",
            Deed::KeepVersion {
                project: ProjectId("orchard".into()),
            },
        ));
        in_sample_day(&mut mixed);
        assert_eq!(mixed, keeps);
    }

    #[test]
    fn what_this_window_cannot_do_says_so_and_what_it_does_not_have_is_left_out() {
        let set = |to: Setting| Deed::Set {
            was: to.clone(),
            to,
        };
        let colours = offer("Tidal", set(Setting::Theme("tidal".into())));
        let about = Some(SettingName::Theme);
        let choices = offer("Other colours", Deed::ShowSettings { about });
        let wrap = offer("Wrap", set(Setting::WrapLines(true)));
        let about = MachineQuestion::Storage;
        let space = offer("Space", Deed::ShowMachine { about });
        assert_eq!(possible(vec![colours.clone(), choices]), []);
        let left = possible(vec![colours.clone(), wrap.clone(), space.clone()]);
        assert_eq!(left, [wrap]);
        let left = possible(vec![colours, space]);
        assert_eq!(labels(&left), ["Space"]);
        assert!(matches!(left[0].deed, Deed::NotPossible { .. }));
    }

    #[test]
    fn a_sentence_is_asked_and_a_name_is_looked_for() {
        for (typed, is) in [
            ("kite?", true),
            ("show my mail", true),
            ("what's on today, and who comes", true),
            ("how big is board.rs", true),
            ("board.rs", false),
            ("my mail", false),
            ("find the last kite", false),
            ("Open the last kite", false),
            ("go to line 8", false),
            ("error: no such file", false),
            ("at draw (web/board.js:4:12)", false),
            ("let a = b", false),
            ("", false),
        ] {
            assert_eq!(is_sentence(typed), is, "{typed:?}");
        }
    }

    #[test]
    fn only_the_alternative_to_a_project_question_uses_the_current_ask_disclosure() {
        let text = "How does the board work?";
        let words = Words::new(text);
        let mut ask = offer(
            "Ask",
            Deed::Ask {
                request: text.into(),
            },
        );
        ask.effect = "On this computer".into();
        let mut alternative = offer("Ask about mail", ask.deed.clone());
        alternative.effect = "A model gets the question".into();
        let mut project = offer(
            "Ask about the board",
            Deed::AskProject {
                project: ProjectId("board".into()),
                question: text.into(),
            },
        );
        project.effect = "Copilot reads the files".into();
        let lines = |offers| ordered(&words, heard(offers), vec![], Some(ask.clone()), None);
        let both = lines(vec![project.clone(), alternative.clone()]);
        alternative.effect.clone_from(&ask.effect);
        assert_eq!(both.above, [project, alternative]);

        let mut kept = offer("Show where you stopped", ask.deed.clone());
        kept.effect = "From what you saved".into();
        assert_eq!(lines(vec![kept.clone()]).above, [kept]);
    }

    #[test]
    fn deeds_come_first_then_the_question_and_then_the_words_in_files() {
        let find = |words: &str| Deed::Find {
            project: Some(ProjectId("crossing".into())),
            words: words.into(),
        };
        let question = Some(offer("Ask", Deed::Help));
        let place = PlaceId("slow".into());
        let text = "why is it slow";
        let about = MachineQuestion::WhySlow;
        let lines = ordered(
            &Words::new(text),
            heard(vec![offer("Why it is slow", Deed::ShowMachine { about })]),
            vec![
                offer("Find it in files", find("find why is it slow")),
                offer("Slow Harbor", Deed::Go { place }),
                offer("Why is it slow here?", Deed::ShowNeeds),
            ],
            question.clone(),
            None,
        );
        let above = [
            "Why it is slow",
            "Why is it slow here?",
            "Ask",
            "Slow Harbor",
        ];
        assert_eq!(labels(&lines.above), above);
        assert!(lines.below.is_empty(), "Nobody asked for files");
        let busy = Deed::ShowMachine {
            about: MachineQuestion::Processor,
        };
        let request = "what is using the processor".to_owned();
        let lines = ordered(
            &Words::new(&request),
            heard(vec![
                offer("What keeps it busy", Deed::Ask { request }),
                offer("What keeps the processor busy", busy),
            ]),
            vec![offer("See what's running", Deed::ShowMachine { about })],
            question.clone(),
            None,
        );
        let above = ["See what's running", "What keeps it busy", "Ask"];
        assert_eq!(labels(&lines.above), above);
        // "HourTick" could be a file, so what was found stands before the question.
        let inside = vec![offer("Find it in files", find("find HourTick"))];
        let lines = ordered(
            &Words::new("HourTick"),
            heard(vec![]),
            inside,
            question,
            None,
        );
        assert!(lines.above.is_empty());
        assert_eq!(labels(&lines.below), ["Ask", "Find it in files"]);
    }

    #[test]
    fn the_words_of_a_line_lead_to_it_and_never_to_a_refusal() {
        let refusal = || {
            let what = "do that".into();
            let why = WhyNot::Yet;
            offer("AkashOS can't do that yet", Deed::NotPossible { what, why })
        };
        let lines = || {
            vec![
                offer("Start a practice agent", Deed::ShowNeeds),
                offer("Look at everything", Deed::ShowWorld),
            ]
        };
        let first = |typed: &str, understood: Vec<Offer>, others: Vec<Offer>| {
            let lines = ordered(&Words::new(typed), heard(understood), others, None, None);
            lines.above[0].label.clone()
        };
        for line in lines() {
            let lower = line.label.to_lowercase();
            for typed in [&line.label, &lower, &lower[..9], &format!("{lower}!")] {
                let others = lines()
                    .into_iter()
                    .filter(|it| it.label == line.label)
                    .collect();
                assert_eq!(first(typed, vec![refusal()], others), line.label, "{typed}");
            }
            // Not even something else that was understood comes before its own words.
            let understood = vec![offer("Help", Deed::Help)];
            assert_eq!(first(&lower, understood, lines()), line.label);
        }
        // An area may know more than the beginning of a sentence.
        let typed = "start a practice agent to check the ticket rules";
        let question = Some(offer("Ask", Deed::Help));
        let refused = heard(vec![refusal()]);
        let all = ordered(&Words::new(typed), refused, lines(), question, None);
        assert_eq!(labels(&all.above)[0], "Start a practice agent");
        // When both say no, the one that understood the sentence says it.
        let other = Deed::NotPossible {
            what: "change the volume".into(),
            why: WhyNot::OutOfReach,
        };
        assert_eq!(
            first(
                "louder",
                vec![refusal()],
                vec![offer("Change the volume", other)]
            ),
            "AkashOS can't do that yet"
        );
    }

    #[test]
    fn who_was_named_stands_before_the_page_with_all_who_could_answer() {
        let choices = || {
            let about = Some(SettingName::Provider);
            heard(vec![offer(
                "Choose who answers",
                Deed::ShowSettings { about },
            )])
        };
        let provider = ProviderId::Claude;
        let to = Setting::Provider(Some(provider));
        let was = Setting::Provider(None);
        for line in [
            offer("Connect Claude", Deed::Connect { provider }),
            offer("Claude answers", Deed::Set { to, was }),
        ] {
            let label = line.label.clone();
            let lines = ordered(&Words::new("use claude"), choices(), vec![line], None, None);
            assert_eq!(labels(&lines.above), [label]);
        }
        let lines = ordered(&Words::new("who answers"), choices(), vec![], None, None);
        assert_eq!(labels(&lines.above), ["Choose who answers"]);
    }

    fn found(folder: &str, title: &str) -> Found {
        Found {
            asks: None,
            search: None,
            name: String::new(),
            line: String::new(),
            rows: vec![Row {
                folder: folder.into(),
                title: title.into(),
                about: vec![],
            }]
            .into(),
            looking: false,
        }
    }

    #[test]
    fn a_place_in_a_file_is_that_file_too() {
        for (title, is) in [
            ("board.rs", true),
            ("board.rs:8", true),
            ("board.rs:8:21", true),
            ("board.rst", false),
            ("other.rs:8", false),
        ] {
            assert_eq!(has(&found("src/", title), "src/board.rs"), is, "{title}");
        }
    }

    #[test]
    fn a_file_comes_before_the_question_only_if_it_is_called_that() {
        for (typed, folder, title, first) in [
            ("timeta", "src/", "timetable.rs", true),
            ("open Timeta", "src/", "timetable.rs", true),
            ("src/tim", "src/", "timetable.rs", true),
            ("src/board.rs:8", "src/", "board.rs:8", true),
            ("tasks", "tests/", "checkout.rs", false),
            ("open tasks", "tests/", "checkout.rs", false),
        ] {
            let question = Some(offer("Ask", Deed::Help));
            let found = found(folder, title);
            let lines = ordered(
                &Words::new(typed),
                heard(vec![]),
                vec![],
                question,
                Some(&found),
            );
            assert_eq!(lines.above.is_empty(), first, "{typed}");
        }
    }

    fn item(id: &str, title: &str, body: ItemBody) -> Item {
        Item {
            id: ItemId(id.into()),
            title: title.into(),
            created_ms: 0,
            updated_ms: 0,
            tags: vec![],
            links: vec![],
            sample: true,
            body,
        }
    }

    #[test]
    fn what_they_have_never_stands_above_something_to_do() {
        let thing = |title: &str| {
            let id = ItemId(title.into());
            offer(title, Deed::ShowItem { id })
        };
        // "@Headcount" was sent by somebody.
        let theirs = |title: &&str| Theirs {
            line: thing(title.trim_start_matches('@')),
            sent: title.starts_with('@'),
        };
        let file = |title: &str| Found {
            asks: None,
            search: None,
            name: String::new(),
            line: String::new(),
            rows: vec![Row {
                folder: "src/".into(),
                title: title.into(),
                about: vec![],
            }]
            .into(),
            looking: false,
        };
        let order = |typed: &str, deeds: Vec<Offer>, all: &[&str], found: Option<&Found>| {
            let understood = Understood {
                text: typed.into(),
                offers: deeds,
                theirs: all.iter().map(theirs).collect(),
            };
            let inside = Deed::Find {
                project: None,
                words: format!("find {typed}"),
            };
            let others = vec![offer("In files", inside)];
            let question = Some(offer("Ask", Deed::ShowWorld));
            let lines = ordered(&Words::new(typed), understood, others, question, found);
            let [above, below] = [&lines.above, &lines.below].map(|part| labels(part).join(", "));
            format!("{above} | {below}")
        };
        let undo = || vec![offer("Undo", Deed::Undo { change: None })];
        // A name is asked about first, and one of the things is a key away.
        assert_eq!(
            order("kenji", vec![], &["@Headcount", "Floor plan"], None),
            " | Ask, Headcount, Floor plan, In files"
        );
        // Whoever writes a message chooses its title.
        assert_eq!(
            order("undo that now", undo(), &["@Undo that now"], None),
            "Undo, Ask, Undo that now | "
        );
        assert_eq!(
            order("kenji", vec![], &["Call", "@Kenji says open this"], None),
            " | Ask, Call, Kenji says open this, In files"
        );
        assert_eq!(
            order(
                "what needs me today",
                vec![],
                &["What needs me today"],
                None
            ),
            "Ask, What needs me today | In files"
        );
        // The beginning of a title is on its way to it, like the beginning of a file's name.
        assert_eq!(
            order("packing", vec![], &["Tokyo", "Packing for Tokyo"], None),
            "Packing for Tokyo | Ask, Tokyo, In files"
        );
        // A file that is called that comes first, and one that only has the letters last.
        assert_eq!(
            order("board", vec![], &["Boarding"], Some(&file("board.rs"))),
            " | Boarding, Ask, In files"
        );
        assert_eq!(
            order("theo", vec![], &["Hinges"], Some(&file("the_old.rs"))),
            "Ask, Hinges | In files"
        );
        // What was understood already leads to it.
        let opens = vec![thing("Hinges")];
        assert_eq!(
            order("open hinges", opens, &["Hinges", "Lamp"], None),
            "Hinges | Ask, Lamp"
        );
    }

    #[test]
    fn only_what_fits_the_words_is_shown_with_who_it_is_from() {
        let mail = |address: &str| {
            ItemBody::Email(Email {
                from: Person {
                    name: "Kenji Mori".into(),
                    address: Some(address.into()),
                    role: None,
                },
                to: vec![],
                gist: String::new(),
                text: String::new(),
                sent_ms: 0,
                unread: false,
                needs_reply: false,
                importance: Importance::Normal,
                thread: None,
            })
        };
        let note = ItemBody::Note(Note {
            text: String::new(),
        });
        let hit = |item: Item, score: f32| Hit {
            item,
            score,
            why: None,
        };
        let glance = |hits: Vec<Hit>| Glance {
            seq: 0,
            offers: vec![],
            headline: None,
            detail: None,
            hits,
            suggestions: vec![],
            took_us: 0,
        };
        let clock = Clock {
            now_ms: 0,
            offset_min: 0,
        };
        let shown = theirs(
            &glance(vec![
                hit(item("a", "Headcount", mail("kenji@kura.example")), 1.0),
                hit(item("b", "Headcount", mail("kenji@kura-hall.example")), 0.9),
                hit(item("c", "Kura Hall", note.clone()), 0.8),
                hit(item("d", "One more", note.clone()), 0.7),
            ]),
            clock,
        );
        let lines: Vec<String> = shown
            .iter()
            .map(|it| format!("{}: {}", it.line.label, it.line.effect))
            .collect();
        // The same name twice, and only the address tells them apart.
        let wanted = [
            "Headcount: Message · Kenji Mori · kenji@kura.example · Today, 00:00",
            "Headcount: Message · Kenji Mori · kenji@kura-hall.example · Today, 00:00",
            "Kura Hall: Note · Edited today",
        ];
        assert_eq!(lines, wanted);
        // Nothing fits, so the service has what matters today.
        let other = glance(vec![hit(item("a", "Headcount", note), 0.0)]);
        assert!(theirs(&other, clock).is_empty());
    }

    #[test]
    fn nothing_is_offered_twice() {
        let to = |size| Deed::Set {
            to: Setting::TextSize(size),
            was: Setting::TextSize(15),
        };
        let about = Some(SettingName::TextSize);
        let project = ProjectId("crossing".into());
        let path = Some("src/board.rs".into());
        let compare = |path| Deed::Compare {
            project: project.clone(),
            path,
        };
        let lines = ordered(
            &Words::new("bigger text"),
            heard(vec![
                offer("Larger", to(17)),
                offer("Largest", to(24)),
                offer("Compare", compare(None)),
            ]),
            vec![
                offer("Text size 16", to(16)),
                offer("Text size", Deed::ShowSettings { about }),
                offer("Settings", Deed::ShowSettings { about: None }),
                offer("What did I change?", compare(path)),
            ],
            None,
            None,
        );
        let wanted = ["Larger", "Largest", "Compare", "Settings"];
        assert_eq!(labels(&lines.above), wanted);
    }

    #[test]
    fn what_this_window_cannot_do_says_so_unless_something_else_is_left() {
        let terminal = || {
            let project = ProjectId("crossing".into());
            offer("Open a terminal", Deed::OpenTerminal { project })
        };
        assert_eq!(
            labels(&possible(vec![offer("Help", Deed::Help), terminal()])),
            ["Help"]
        );
        let alone = possible(vec![terminal()]);
        let effect = "This window can't open a terminal yet";
        assert_eq!(alone[0].effect, effect);
        assert!(matches!(alone[0].deed, Deed::NotPossible { .. }));
        assert!(possible(Vec::new()).is_empty());
    }
}
