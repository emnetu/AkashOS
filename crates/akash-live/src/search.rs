//! One short page at a time, on blocking workers separate from file edits.
//! There is no task or open response between pages.

pub(crate) mod walk;

use std::{
    collections::{HashMap, VecDeque},
    io::ErrorKind,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use akash_kernel::{Kernel, Project, ProjectReader};
use akash_proto::{
    ProjectId, ProjectSearch, SearchHit, SearchKind, SearchMore, SearchPage, TextSpan,
};
use regex::{Regex, RegexBuilder};
use tokio::sync::Semaphore;

use crate::{Error, Result, Workspace, files::MAX_TEXT};
use walk::{Step, Walk};

const PAGE: usize = 64;
const HITS: usize = 512;
const PAGE_US: u64 = 35_000;

pub(super) struct Searches {
    active: Mutex<HashMap<ProjectId, Active>>,
    serial: AtomicU64,
    workers: Arc<Semaphore>,
}

struct Active {
    cancelled: Arc<AtomicBool>,
    cursor: u64,
    next: Option<Box<Scan>>,
}

impl Searches {
    pub fn new() -> Self {
        Self {
            active: Mutex::default(),
            serial: AtomicU64::new(1),
            workers: Arc::new(Semaphore::new(2)),
        }
    }
}

impl Workspace {
    pub async fn search(&self, request: ProjectSearch) -> Result<SearchPage> {
        let id = request.project_id.clone();
        self.project(&id)?;
        let cancelled = Arc::new(AtomicBool::new(false));
        let current = Active {
            cancelled: cancelled.clone(),
            cursor: 0,
            next: None,
        };
        let previous = self
            .searches
            .active
            .lock()
            .map_err(|_| Error::Storage)?
            .insert(id.clone(), current);
        if let Some(old) = &previous {
            old.cancelled.store(true, Ordering::Relaxed);
        }
        self.search_page(id, cancelled, move |project| {
            drop(previous);
            Scan::start(project, request)
        })
        .await
    }

    pub async fn search_more(&self, request: SearchMore) -> Result<SearchPage> {
        self.project(&request.project_id)?;
        let (cancelled, scan) = {
            let mut active = self.searches.active.lock().map_err(|_| Error::Storage)?;
            let current = active
                .get_mut(&request.project_id)
                .filter(|s| s.cursor == request.cursor)
                .ok_or(Error::Superseded)?;
            (
                current.cancelled.clone(),
                current.next.take().ok_or(Error::Superseded)?,
            )
        };
        self.search_page(request.project_id, cancelled, |_| Ok(scan))
            .await
    }

    async fn search_page(
        &self,
        id: ProjectId,
        cancelled: Arc<AtomicBool>,
        resume: impl FnOnce(&dyn Project) -> Result<Box<Scan>> + Send + 'static,
    ) -> Result<SearchPage> {
        let project = self.project(&id)?.clone();
        let kernel = self.kernel.clone();
        let permit = self
            .searches
            .workers
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| Error::Busy)?;
        let generation = cancelled.clone();
        let (mut page, scan) = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            if cancelled.load(Ordering::Relaxed) {
                return Err(Error::Superseded);
            }
            let start = kernel.uptime_us();
            let mut scan = resume(project.as_ref())?;
            let page = scan.page(project.as_ref(), kernel.as_ref(), start, &cancelled)?;
            if cancelled.load(Ordering::Relaxed) {
                return Err(Error::Superseded);
            }
            Ok((page, scan))
        })
        .await
        .map_err(|_| Error::Storage)??;
        let mut active = self.searches.active.lock().map_err(|_| Error::Storage)?;
        let current = active
            .get_mut(&id)
            .filter(|entry| Arc::ptr_eq(&entry.cancelled, &generation))
            .ok_or(Error::Superseded)?;
        if !scan.done || !scan.pending.is_empty() {
            current.cursor = self.searches.serial.fetch_add(1, Ordering::Relaxed);
            current.next = Some(scan);
            page.cursor = Some(current.cursor);
        } else {
            active.remove(&id);
        }
        Ok(page)
    }
}

struct Scan {
    query: Query,
    walk: Walk,
    bytes: usize,
    hits: usize,
    pending: VecDeque<SearchHit>,
    done: bool,
}

enum Query {
    Name {
        query: String,
        letters: Vec<char>,
        case_sensitive: bool,
    },
    Text {
        pattern: Regex,
        literal: bool,
    },
}

impl Scan {
    fn start(project: &dyn Project, request: ProjectSearch) -> Result<Box<Self>> {
        let ProjectSearch {
            query,
            kind,
            case_sensitive,
            include_ignored,
            ..
        } = request;
        if query.is_empty() || query.len() > 256 || query.contains(['\0', '\n', '\r']) {
            return Err(Error::Query);
        }
        let query = match kind {
            SearchKind::Name => {
                let query = if case_sensitive {
                    query
                } else {
                    query.to_lowercase()
                };
                let letters = query
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .collect::<Vec<_>>();
                if letters.is_empty() {
                    return Err(Error::Query);
                }
                Query::Name {
                    query,
                    letters,
                    case_sensitive,
                }
            }
            SearchKind::Text | SearchKind::Regex => {
                let pattern = if matches!(kind, SearchKind::Text) {
                    regex::escape(&query)
                } else {
                    query
                };
                Query::Text {
                    literal: matches!(kind, SearchKind::Text),
                    pattern: RegexBuilder::new(&pattern)
                        .case_insensitive(!case_sensitive)
                        .size_limit(512 << 10)
                        .dfa_size_limit(512 << 10)
                        .nest_limit(64)
                        .build()
                        .map_err(|_| Error::Query)?,
                }
            }
        };
        Ok(Box::new(Self {
            query,
            walk: Walk::start(project, include_ignored, 100_000)?,
            bytes: 128 << 20,
            hits: HITS,
            pending: VecDeque::new(),
            done: false,
        }))
    }

    fn page(
        &mut self,
        project: &dyn Project,
        kernel: &dyn Kernel,
        start: u64,
        cancelled: &AtomicBool,
    ) -> Result<SearchPage> {
        let mut matches = Vec::new();
        let mut reader = project.reader();
        let mut advanced = false;
        loop {
            if cancelled.load(Ordering::Relaxed) {
                return Err(Error::Superseded);
            }
            let take = self.pending.len().min(PAGE - matches.len());
            matches.extend(self.pending.drain(..take));
            let elapsed = kernel.uptime_us().saturating_sub(start);
            if self.done
                || matches.len() == PAGE
                || (advanced && elapsed >= PAGE_US)
                || (!matches.is_empty() && elapsed >= 15_000)
            {
                break;
            }
            // Even if preparing this page used its time slice, advance the cursor.
            advanced = true;
            match self.walk.step(&mut reader, |_| false) {
                Ok(Step::Continue) => continue,
                Ok(Step::Done) => self.done = true,
                Ok(Step::File { path, private }) => {
                    self.visit(&mut reader, path, private, cancelled)?;
                    self.hits -= self.pending.len();
                    if self.hits == 0 {
                        self.done = true;
                        self.walk.partial = true;
                    }
                }
                Err(Error::Limit) => {
                    self.done = true;
                    self.walk.partial = true;
                }
                Err(e) => return Err(e),
            }
        }
        if matches!(self.query, Query::Name { .. }) {
            matches.sort_by_key(|hit| match hit {
                SearchHit::Name { score, .. } => std::cmp::Reverse(*score),
                _ => unreachable!(),
            });
        }
        Ok(SearchPage {
            matches,
            cursor: None,
            partial: self.walk.partial,
        })
    }

    fn visit(
        &mut self,
        reader: &mut ProjectReader<'_>,
        path: String,
        private: bool,
        cancelled: &AtomicBool,
    ) -> Result<()> {
        match &self.query {
            Query::Name {
                query,
                letters,
                case_sensitive,
            } => {
                let folded;
                let candidate = if *case_sensitive {
                    path.as_str()
                } else {
                    folded = path.to_lowercase();
                    &folded
                };
                if let Some((score, mut positions)) = name_match(candidate, query, letters) {
                    if !case_sensitive && !path.is_ascii() {
                        let offsets = path
                            .chars()
                            .enumerate()
                            .flat_map(|(i, c)| c.to_lowercase().map(move |_| i as u32))
                            .collect::<Vec<_>>();
                        for position in &mut positions {
                            *position = offsets[*position as usize];
                        }
                        positions.dedup();
                    }
                    self.pending.push_back(SearchHit::Name {
                        path,
                        score,
                        private,
                        positions,
                    });
                }
            }
            Query::Text { pattern, literal } if !private => {
                let bytes = match reader.read_tracked(&path, MAX_TEXT.min(self.bytes)) {
                    Ok((bytes, _)) => bytes,
                    Err(e)
                        if matches!(
                            e.kind(),
                            ErrorKind::NotFound
                                | ErrorKind::PermissionDenied
                                | ErrorKind::FileTooLarge
                                | ErrorKind::NotADirectory
                        ) =>
                    {
                        self.walk.partial = true;
                        return Ok(());
                    }
                    Err(e) => return Err(e.into()),
                };
                self.bytes -= bytes.len();
                if bytes.contains(&0) {
                    return Ok(());
                }
                let Ok(text) = std::str::from_utf8(&bytes) else {
                    return Ok(());
                };
                if *literal && !pattern.is_match(text) {
                    return Ok(());
                }
                for (number, line) in text.lines().enumerate() {
                    if cancelled.load(Ordering::Relaxed) {
                        return Err(Error::Superseded);
                    }
                    let (mut byte, mut column) = (0, 1);
                    for found in pattern.find_iter(line) {
                        if cancelled.load(Ordering::Relaxed) {
                            return Err(Error::Superseded);
                        }
                        column += line[byte..found.start()].chars().count() as u32;
                        byte = found.start();
                        let length = found.as_str().chars().count() as u32;
                        let before = line[..byte].chars().rev().take(64).count();
                        let start = line[..byte]
                            .char_indices()
                            .rev()
                            .nth(before)
                            .map_or(0, |(i, c)| i + c.len_utf8());
                        let visible = length.min(144);
                        let snippet = line[start..]
                            .chars()
                            .take(before + visible as usize + 64)
                            .collect();
                        self.pending.push_back(SearchHit::Text {
                            path: path.clone(),
                            line: number as u32 + 1,
                            column,
                            length,
                            snippet,
                            highlight: TextSpan {
                                start: before as u32,
                                end: before as u32 + visible,
                            },
                        });
                        if self.pending.len() == self.hits {
                            return Ok(());
                        }
                    }
                }
            }
            Query::Text { .. } => {}
        }
        Ok(())
    }
}

fn name_match(path: &str, query: &str, letters: &[char]) -> Option<(u8, Vec<u32>)> {
    let name = path.rsplit('/').next()?;
    let prefix = path.len() - name.len();
    if let Some(byte) = name
        .find(query)
        .map(|i| i + prefix)
        .or_else(|| path.find(query))
    {
        let score = if name == query || path == query {
            100
        } else if byte == prefix {
            95
        } else if byte > prefix {
            90
        } else {
            85
        };
        let start = path[..byte].chars().count() as u32;
        return Some((
            score,
            (start..start + query.chars().count() as u32).collect(),
        ));
    }
    let (candidate, offset, (score, skipped)) = if let Some(hit) = subsequence(name, letters) {
        (name, path[..prefix].chars().count(), hit)
    } else {
        let (score, skip) = subsequence(path, letters)?;
        (path, 0, (score - 20, skip))
    };
    let mut positions = Vec::with_capacity(letters.len());
    let mut chars = candidate.chars().enumerate();
    for (i, letter) in letters.iter().enumerate() {
        if Some(i) != skipped {
            let (pos, _) = chars.find(|(_, c)| c == letter)?;
            positions.push((offset + pos) as u32);
        }
    }
    Some((score, positions))
}

// Keep the longest subsequence with and without one missed letter. This
// admits insertions, replacements and adjacent swaps without an edit matrix.
fn subsequence(candidate: &str, query: &[char]) -> Option<(u8, Option<usize>)> {
    let (mut exact, mut typo, mut skipped) = (0, 1, 0);
    for c in candidate.chars() {
        if query.get(typo) == Some(&c) {
            typo += 1;
        }
        if query.get(exact) == Some(&c) {
            exact += 1;
            if typo < exact + 1 {
                typo = exact + 1;
                skipped = exact;
            }
        }
    }
    if exact == query.len() {
        Some((75, None))
    } else if query.len() >= 4 && typo >= query.len() {
        Some((65, Some(skipped)))
    } else {
        None
    }
}
