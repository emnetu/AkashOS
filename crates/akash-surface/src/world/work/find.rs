//! Finding: a file by its name, words in all files, or the line that a tool printed.
//!
//! A search starts with every letter, without waiting for a pause. Names come first, because
//! they are what most people look for, and then lines. The service answers in pages and
//! works on one search in a project at a time, so a new one takes the place of the last.

use std::{rc::Rc, time::Duration};

use akash_proto::{
    OpenFile, ProjectFile, ProjectSearch, SearchHit, SearchKind, SearchMore, SearchPage,
};
use leptos::{prelude::*, task::spawn_local};
use web_sys::{AbortController, AbortSignal};

use super::{
    super::{
        areas::{Found, Row, Search},
        state::Key,
    },
    hits::{Goal, Hunt, Name, row},
    query::{self, Query, Words},
    service::{self, TRIES, pause},
    spot::{Known, Refusal, Verdict, judge, judge_file},
    state::{Area, File, State, Work},
    text::Text,
};
use crate::live;

/// What a question begins with that is only about names, or only about lines.
pub const FILE: &str = "file ";
pub const FIND: &str = "find ";

#[derive(Clone, Copy)]
pub struct Find {
    hunt: RwSignal<Hunt>,
    /// Ctrl Shift F and the search button supply "find " themselves.
    prefixed: StoredValue<bool>,
    /// The project the hunt goes on in.
    place: StoredValue<Option<Key>>,
    known: RwSignal<Known, LocalStorage>,
    /// What is being read to say something about a printed line.
    reading: StoredValue<Option<String>>,
    /// Where the rows lead that the list shows.
    goals: StoredValue<Option<(Work, Vec<Goal>)>>,
    turn: StoredValue<u32>,
    stop: StoredValue<Option<AbortController>, LocalStorage>,
}

/// The service takes no longer words.
const LONGEST: usize = 256;
/// How long rows wait for each other.
const TOGETHER: Duration = Duration::from_millis(300);

/// What the list says and shows.
struct Shown {
    line: String,
    rows: Vec<(Row, Goal)>,
    looking: bool,
    missed: bool,
}

/// Why a search ended before its last page.
enum End {
    /// Another question has taken over.
    Replaced,
    Refused(live::Refused),
}

/// Resolve the project and the text together for both the service and the list.
/// A named project never falls back to the one under the caret.
fn request(area: Area, asked: &str) -> Result<Option<(Work, Query)>, String> {
    if area.world.sample_day.get().is_some() {
        if query::asks_for_files(asked) {
            return Err(super::NO_FILES.into());
        }
        if asked.trim().eq_ignore_ascii_case("show a page")
            || super::page::offer(&super::areas::Words::new(asked)).is_some()
        {
            return Err(super::NO_SERVER.into());
        }
        return Ok(None);
    }
    let query = area.find.query(asked);
    if query == Query::Nothing {
        return Ok(None);
    }
    let Query::InProject { project, words } = query else {
        return Ok(area.searched().map(|work| (work, query)));
    };
    if project.is_empty() {
        return Err("Name the project to search.".into());
    }
    let place = area.world.places.with(|places| {
        let mut matches = places.iter().filter(|place| {
            !place.desk
                && (place.name.with(|name| name.eq_ignore_ascii_case(&project))
                    || place.called().eq_ignore_ascii_case(&project))
        });
        let Some(place) = matches.next() else {
            return Err(format!("No project named {project} is open."));
        };
        if matches.next().is_some() {
            return Err(format!("More than one project is named {project}."));
        }
        Ok(*place)
    })?;
    if area.world.sample || place.project.with(Option::is_none) {
        return Err(format!("{project} isn't open in this window."));
    }
    Ok(Some((area.work(place), Query::Words(words))))
}

impl Find {
    pub fn new() -> Self {
        Self {
            hunt: RwSignal::new(Hunt::default()),
            prefixed: StoredValue::new(false),
            place: StoredValue::new(None),
            known: RwSignal::new_local(Known::default()),
            reading: StoredValue::new(None),
            goals: StoredValue::new(None),
            turn: StoredValue::new(0),
            stop: StoredValue::new_local(None),
        }
    }

    pub fn given(&self, words: &str) {
        self.prefixed.set_value(words.starts_with(FIND));
    }

    fn query(&self, asked: &str) -> Query {
        if self.prefixed.get_value() {
            if asked.starts_with(FIND) {
                return query::search(asked);
            }
            self.prefixed.set_value(false);
        }
        query::read(asked)
    }

    /// Looks for whatever is in the asking field.
    pub fn follow(self, area: Area) {
        Effect::new(move |_| self.look(area));
    }

    fn look(&self, area: Area) {
        let asked = area.world.asking.text.get();
        let (work, query) = match request(area, &asked) {
            Ok(None) => {
                area.meant.set(None);
                return self.forget();
            }
            Err(_) => return self.forget(),
            Ok(Some(request)) => request,
        };
        let words = match self.judged(work, &query) {
            Some(Verdict::Read(path)) => return self.read(work, path),
            Some(Verdict::Names(name)) => return self.list(work, name),
            Some(Verdict::Words) => plain(&asked),
            Some(Verdict::Says { .. }) => return self.halt(),
            None => match query {
                Query::Words(words) if (1..=LONGEST).contains(&words.text.len()) => words,
                _ => return self.halt(),
            },
        };
        self.search(work, words);
    }

    /// What there is to say about a printed line, if the question is one.
    fn judged(&self, work: Work, query: &Query) -> Option<Verdict> {
        let project = work.place.name.get_untracked();
        let current = work.current_path();
        let current = current.as_deref();
        self.known.with(|known| match query {
            Query::Line(printed) => Some(judge(printed, current, &project, known)),
            Query::LineOf(path) => Some(judge_file(path, current, &project, known)),
            _ => None,
        })
    }

    pub fn found(&self, area: Area) -> Option<Found> {
        let world = area.world;
        world.places.track();
        let asked = world.asking.text.get();
        let (work, query) = match request(area, &asked) {
            Ok(request) => request?,
            Err(line) => {
                self.goals.set_value(None);
                return Some(Found {
                    asks: Some("Find in files"),
                    // As with an empty "find", there is nothing to look up elsewhere.
                    search: Some(Search {
                        query: String::new(),
                        missed: false,
                        marked: None,
                    }),
                    name: "Find in files".into(),
                    line,
                    rows: [].into(),
                    looking: false,
                });
            }
        };
        let project = work.place.called();
        // Without a kind it is still a question to AkashOS, and can lead anywhere.
        let begins = |kind: &str| {
            let head = asked.trim_start().get(..kind.len());
            head.is_some_and(|head| head.eq_ignore_ascii_case(kind))
        };
        let file = begins(FILE);
        let find = begins(FIND) || query::literal_text(&asked);
        let asks = if file {
            Some("Find a file")
        } else if find {
            Some("Find in files")
        } else if query::is_place(&asked) {
            Some("Go to a line")
        } else {
            None
        };
        let sure = asks.is_some();
        let search = match &query {
            Query::Words(words) if file || find => Some(words.text.clone()),
            _ => None,
        };
        let looking = || Shown {
            looking: true,
            ..said(&format!("Looking in {project}"))
        };
        let shown = match (self.judged(work, &query), query) {
            (Some(Verdict::Read(_) | Verdict::Names(_)), _) => looking(),
            (Some(Verdict::Words), _) => self.shown(work, &project, &plain(&asked), sure)?,
            (Some(Verdict::Says { line, rows }), _) => Shown {
                line,
                rows,
                looking: false,
                missed: false,
            },
            (None, Query::Words(ref words)) if sure && words.text.is_empty() => {
                let mut shown = if words.lines {
                    said("")
                } else {
                    open_files(work)
                };
                shown.line = if shown.rows.is_empty() {
                    format!("Type what to find in {project}.")
                } else {
                    format!("In {project}")
                };
                shown
            }
            (None, Query::Words(words)) if words.text.is_empty() && words.lines => {
                said("Type the text to find in all files.")
            }
            (None, Query::Words(words)) if words.text.is_empty() => open_files(work),
            (None, Query::Words(words)) if words.text.len() > LONGEST => {
                asks?;
                said("That is too long to find. Use a part of it.")
            }
            (None, Query::Words(words)) => self.shown(work, &project, &words, sure)?,
            (None, _) => return None,
        };
        let (rows, goals): (Vec<Row>, Vec<Goal>) = shown.rows.into_iter().unzip();
        let search = search.map(|query| Search {
            query,
            missed: shown.missed,
            marked: world.asking.inspected.with(|inspected| {
                let (path, line) = inspected.as_ref()?;
                goals.iter().position(|goal| {
                    goal.path == *path && goal.target.map(|target| target.line) == *line
                })
            }),
        });
        self.goals.set_value(Some((work, goals)));
        Some(Found {
            asks,
            search,
            name: format!("Matches in {project}"),
            line: shown.line,
            rows: rows.into(),
            looking: shown.looking,
        })
    }

    /// Where a row of the list leads.
    pub fn goal(&self, row: usize) -> Option<(Work, Goal)> {
        self.goals.with_value(|goals| {
            let (work, goals) = goals.as_ref()?;
            Some((*work, goals.get(row)?.clone()))
        })
    }

    /// Nothing if a question that only might be about files isn't.
    fn shown(&self, work: Work, project: &str, words: &Words, sure: bool) -> Option<Shown> {
        self.hunt.with(|hunt| {
            // The field can change before the search effect runs. Never reuse a
            // matching row from a different project, even for the same identifier.
            if self
                .place
                .get_value()
                .is_some_and(|place| place != work.place.key)
            {
                return Some(Shown {
                    looking: true,
                    ..said(&format!("Looking in {project}"))
                });
            }
            let listed = hunt.listed(words, |name| about(work, name));
            let ended = hunt.has_ended(words);
            let trouble = hunt.trouble.as_ref().filter(|_| ended);
            let missed = trouble.is_none() && listed.rows.is_empty() && ended;
            let line = match trouble {
                Some(trouble) => trouble.clone(),
                None if missed && !sure => return None,
                None if missed && hunt.partial => {
                    format!("Nothing in {project}. There may be more.")
                }
                None if missed => format!("Nothing in {project}."),
                None if listed.rows.is_empty() && hunt.is_early() && !sure => String::new(),
                None if listed.rows.is_empty() => format!("Looking in {project}"),
                None if sure && hunt.partial => format!("In {project}. There may be more."),
                None if sure => format!("In {project}"),
                None if !ended => format!("{} so far", listed.line()),
                None if hunt.partial => format!("{}. There may be more.", listed.line()),
                None => listed.line(),
            };
            Some(Shown {
                line,
                rows: listed.rows,
                looking: !ended,
                missed,
            })
        })
    }

    // Asking the service.

    /// Whatever is under way doesn't count any more.
    fn next_turn(&self) -> u32 {
        if let Some(stop) = self.stop.try_update_value(Option::take).flatten() {
            stop.abort();
        }
        self.reading.set_value(None);
        let turn = self.turn.get_value().wrapping_add(1);
        self.turn.set_value(turn);
        turn
    }

    /// Nothing has to be looked for now, but what was found can still be of use.
    fn halt(&self) {
        self.next_turn();
        self.hunt.update_untracked(|hunt| hunt.words = None);
    }

    fn forget(&self) {
        self.next_turn();
        self.hunt.set(Hunt::default());
        self.known.set(Known::default());
        self.place.set_value(None);
    }

    fn begin(&self) -> (u32, Option<AbortSignal>) {
        let turn = self.next_turn();
        let stop = AbortController::new().ok();
        let signal = stop.as_ref().map(AbortController::signal);
        self.stop.set_value(stop);
        (turn, signal)
    }

    fn search(&self, work: Work, words: Words) {
        let Some(project_id) = work.project() else {
            return;
        };
        let place = Some(work.place.key);
        let same_place = self.place.get_value() == place;
        if same_place && self.hunt.with_untracked(|hunt| hunt.is_for(&words)) {
            return;
        }
        let (turn, signal) = self.begin();
        self.place.set_value(place);
        // One letter is in nearly every line. Whoever wants that says "find".
        let in_lines = words.lines && !(words.names && words.text.chars().count() < 2);
        self.hunt.update(|hunt| {
            if !same_place {
                *hunt = Hunt::default();
            }
            hunt.start(words.clone());
            for file in work.drafts().filter(|_| in_lines) {
                let path = file.path.get_value();
                file.text.with_value(|text| hunt.look_in(&path, text));
            }
        });
        let find = *self;
        let late = move || {
            let still = find.turn.get_value() == turn && find.hunt.with_untracked(Hunt::is_early);
            if still {
                find.hunt.update(Hunt::show_so_far);
            }
        };
        set_timeout(late, TOGETHER);
        let ask = move |kind, query: String| ProjectSearch {
            project_id: project_id.clone(),
            kind,
            query,
            include_ignored: false,
            case_sensitive: false,
        };
        spawn_local(async move {
            let signal = signal.as_ref();
            let took = |page, again| find.hunt.update(|hunt| hunt.take(page, again));
            let ended = async {
                if words.names {
                    let names = ask(SearchKind::Name, words.text.clone());
                    find.pages(turn, names, signal, took).await?;
                    find.hunt.update(Hunt::end_names);
                }
                if in_lines {
                    let lines = if words.whole {
                        ask(SearchKind::Regex, format!(r"\b{}\b", literal(&words.text)))
                    } else {
                        ask(SearchKind::Text, words.text.clone())
                    };
                    find.pages(turn, lines, signal, took).await?;
                }
                Ok(())
            };
            match ended.await {
                Ok(()) => find.hunt.update(Hunt::end),
                Err(End::Refused(refused)) => find.hunt.update(|hunt| {
                    hunt.trouble = Some(refused.message);
                    hunt.end();
                }),
                Err(End::Replaced) => {}
            }
        });
    }

    /// Takes in every page of one search. `each` also learns whether pages come again that
    /// it has seen before.
    async fn pages(
        &self,
        turn: u32,
        first: ProjectSearch,
        signal: Option<&AbortSignal>,
        each: impl Fn(SearchPage, bool),
    ) -> Result<(), End> {
        let mut cursor: Option<u64> = None;
        let mut tries = 0;
        loop {
            let answer = match cursor {
                None => live::post::<SearchPage>("/api/live/search", &first, signal).await,
                Some(cursor) => {
                    let more = SearchMore {
                        project_id: first.project_id.clone(),
                        cursor,
                    };
                    live::post("/api/live/search/more", &more, signal).await
                }
            };
            if self.turn.get_value() != turn {
                return Err(End::Replaced);
            }
            match answer {
                Ok(page) => {
                    cursor = page.cursor;
                    each(page, tries > 0);
                    if cursor.is_none() {
                        return Ok(());
                    }
                }
                // Another window looks for something in this project, or too much goes on.
                Err(refused) if matches!(refused.status, Some(409 | 429)) && tries < TRIES => {
                    tries += 1;
                    cursor = None;
                    pause(tries).await;
                    if self.turn.get_value() != turn {
                        return Err(End::Replaced);
                    }
                }
                Err(refused) => return Err(End::Refused(refused)),
            }
        }
    }

    fn read(&self, work: Work, path: String) {
        let known = work.known(&path);
        // A line that was printed from what isn't saved yet is found where it stands now.
        if let Some(file) = known.filter(File::has_draft) {
            let lines = file.text.with_value(|text| text.lines().to_vec());
            let text = Ok(Rc::new(Text::of(lines)));
            return self.known.update(|known| known.files.push((path, text)));
        }
        let Some(project_id) = work.project() else {
            return;
        };
        if self.reading.get_value().as_ref() == Some(&path) {
            return;
        }
        let (turn, signal) = self.begin();
        self.reading.set_value(Some(path.clone()));
        let find = *self;
        spawn_local(async move {
            let question = OpenFile {
                project_id,
                path: path.clone(),
                allow_private: known.is_some_and(|file| file.private.get_value()),
            };
            let answer = service::ask::<ProjectFile>("/api/live/read", &question, signal.as_ref());
            let answer = answer.await;
            if find.turn.get_value() != turn {
                return;
            }
            find.reading.set_value(None);
            let file = answer
                .map(|file| Rc::new(Text::new(&file.text)))
                .map_err(Refusal::from);
            find.known.update(|known| known.files.push((path, file)));
        });
    }

    /// All files with a name, for a path that was printed without its beginning.
    fn list(&self, work: Work, name: String) {
        let Some(project_id) = work.project() else {
            return;
        };
        if self.reading.get_value().as_ref() == Some(&name) {
            return;
        }
        let (turn, signal) = self.begin();
        self.reading.set_value(Some(name.clone()));
        let find = *self;
        spawn_local(async move {
            let first = ProjectSearch {
                project_id,
                kind: SearchKind::Name,
                query: name.clone(),
                include_ignored: false,
                case_sensitive: false,
            };
            let names = std::cell::RefCell::new(Vec::new());
            let each = |page: SearchPage, _| {
                let paths = page.matches.into_iter().filter_map(|hit| match hit {
                    SearchHit::Name { path, .. } => Some(path),
                    SearchHit::Text { .. } => None,
                });
                let has_it = |path: &String| {
                    let own = path.rsplit('/').next();
                    own.is_some_and(|own| own.eq_ignore_ascii_case(&name))
                };
                names.borrow_mut().extend(paths.filter(has_it));
            };
            let ended = find.pages(turn, first, signal.as_ref(), each).await;
            let mut names = names.into_inner();
            names.sort();
            names.dedup();
            let names = match ended {
                Ok(()) => Ok(names),
                Err(End::Refused(refused)) => Err(refused.into()),
                Err(End::Replaced) => return,
            };
            find.reading.set_value(None);
            find.known.update(|known| known.names.push((name, names)));
        });
    }
}

fn plain(asked: &str) -> Words {
    Words {
        text: asked.trim().to_owned(),
        names: true,
        lines: true,
        whole: false,
    }
}

fn said(line: &str) -> Shown {
    Shown {
        line: line.to_owned(),
        rows: Vec::new(),
        looking: false,
        missed: false,
    }
}

/// Before anything is written: the files that are open.
fn open_files(work: Work) -> Shown {
    let rows = work.files.get().into_iter().map(|file| {
        let path = file.path.get_value();
        let name = Name {
            path: path.clone(),
            private: false,
            score: 100,
        };
        let about = about(work, &name).map(|about| (about, false));
        let row = row(&path, "", about.into_iter().collect());
        (row, Goal { path, target: None })
    });
    let rows: Vec<_> = rows.collect();
    let line = if rows.is_empty() {
        "Type part of a file's name."
    } else {
        "Type part of a file's name, or choose an open one."
    };
    Shown { rows, ..said(line) }
}

/// What is worth saying about a file beside its name.
fn about(work: Work, name: &Name) -> Option<String> {
    let is_open = work.known(&name.path).filter(|file| {
        let is_open = work.files.with(|files| files.contains(file));
        is_open && file.state.get() == State::Ready
    });
    match is_open {
        Some(_) => Some("Open".to_owned()),
        None => name.private.then(|| "Private".to_owned()),
    }
}

/// The text as a pattern that means nothing but itself.
fn literal(text: &str) -> String {
    let mut pattern = String::with_capacity(text.len());
    for c in text.chars() {
        if r"\.+*?()|[]{}^$#&-~".contains(c) {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern
}

#[test]
fn the_shortcut_keeps_its_search_until_the_prefix_is_removed() {
    let owner = Owner::new();
    owner.set();
    let find = Find::new();
    for (prefix, text, names) in [
        (FILE, "timeta", true),
        (FIND, "a file", false),
        (FIND, "in files", false),
    ] {
        find.given(prefix);
        assert!(matches!(find.query(prefix), Query::Words(w) if w.text.is_empty()));
        let asked = format!("{prefix}{text}");
        let Query::Words(words) = find.query(&asked) else {
            panic!("Expected a search for {asked}");
        };
        assert_eq!(words.text, text);
        assert_eq!((words.names, words.lines), (names, !names));
        assert_eq!(find.query(""), Query::Nothing);
        assert_eq!(find.query("find a file"), Query::Nothing);
    }
}
