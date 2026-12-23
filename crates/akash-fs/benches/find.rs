//! How long the store takes on a real disk, with the sample world alone and among
//! thousands of other items. Fails when an answer is late or wrong.
//!
//! `cargo bench -p akash-fs`

use std::{
    env, fs,
    hint::black_box,
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use akash_fs::{AkashFs, Query};
use akash_kernel::LinuxKernel;
use akash_proto::{
    Email, Event, FileRef, Importance, Item, ItemBody, ItemId, ItemKind, Link, Note, Person,
    Relation, Todo,
};

const DAY: i64 = 24 * 60 * 60 * 1000;
const TO_BE_KILLED: &str = "AKASH_BENCH_TO_BE_KILLED";
const KINDS: [ItemKind; 7] = [
    ItemKind::Email,
    ItemKind::Note,
    ItemKind::Metric,
    ItemKind::Media,
    ItemKind::Todo,
    ItemKind::File,
    ItemKind::Event,
];
const REQUESTS: [&str; 16] = [
    "",
    "Kura",
    "the deck I made for the Tokyo launch",
    "tokoy lanch deck",
    "photos of the Moth",
    "latest email from Kenji",
    "how many people are coming",
    "when do I fly to Tokyo",
    "pre-orders this week",
    "present for my father",
    "what still needs an answer today",
    "notes about hinges and paper",
    "everything we agreed on about the big room before the doors open on the second evening",
    "recipe for banana bread",
    "blorf snarfle",
    "conversation with the insurance about the broken window",
];

fn main() {
    if env::var_os(TO_BE_KILLED).is_some() {
        let store = open();
        store.set_record("bench", "last", b"words").unwrap();
        println!("saved");
        loop {
            thread::park();
        }
    }
    let _ = fs::remove_dir_all(folder());
    let columns = ["median", "95%", "99%", "slowest"].map(|name| format!("{name:>10}"));
    println!("{:<32}{}", "milliseconds", columns.concat());
    let mut store = once("open an empty store", open);
    once("plant the sample world", || {
        store.prepare_sample_world(-720)
    })
    .unwrap();
    // The two offsets are 26 hours apart, so this is always another day.
    let moved = once("move it to another day", || store.prepare_sample_world(840));
    assert!(moved.unwrap());

    let mut writer = Writer::new();
    let mut others = 0;
    for more in [0, 5_000, 15_000] {
        let items: Vec<Item> = (others..others + more).map(|n| writer.item(n)).collect();
        others += more;
        println!("\nThe sample world and {others} other items");
        if more > 0 {
            import(&store, items);
        }
        measure(&store, &mut writer);
        drop(store);
        once("open", open);
        kill_a_writer();
        store = once("open after a kill", open);
    }
    drop(store);
    fs::remove_dir_all(folder()).unwrap();
}

fn measure(store: &AkashFs, writer: &mut Writer) {
    let mut requests = REQUESTS.map(String::from).to_vec();
    requests.extend((0..16).map(|_| writer.text(1, 8)));
    requests.push(writer.text(5_000, 5_001));
    let find = |n: usize, kinds: &[ItemKind], limit| {
        let query = Query {
            text: requests[n % requests.len()].clone(),
            kinds: kinds.into(),
            limit,
            ..Query::default()
        };
        store.find(&query).unwrap()
    };
    for deck in [2, 3] {
        let best = &find(deck, &[], 0)[0].item.id;
        assert_eq!(best.as_str(), "file-tokyo-deck", "{}", REQUESTS[deck]);
    }
    let all = Query {
        limit: usize::MAX,
        ..Query::default()
    };
    let all = store.find(&all).unwrap();
    let id = |n: usize| &all[n * 7_919 % all.len()].item.id;

    answers("find", 3_300, |n| find(n, &[], 0));
    answers("find 256 of one kind", 3_300, |n| {
        find(n, &[KINDS[n % KINDS.len()]], 256)
    });
    answers("find 256 of any kind", 3_300, |n| find(n, &[], 256));
    answers("related", 3_300, |n| store.related(id(n), 16));
    let save = |n: usize| {
        let mut item = store.get(id(n)).unwrap().unwrap();
        item.updated_ms += 1;
        store.put(item).unwrap();
    };
    answers("save an item", 300, save);
    let is_done = AtomicBool::new(false);
    thread::scope(|scope| {
        scope.spawn(|| {
            let mut n = 0;
            while !is_done.load(Ordering::Relaxed) {
                save(n);
                n += 1;
            }
        });
        answers("find while items are saved", 3_300, |n| find(n, &[], 0));
        is_done.store(true, Ordering::Relaxed);
    });
}

/// Saves thousands of items as one change while somebody searches without a pause.
fn import(store: &AkashFs, items: Vec<Item>) {
    let mut slowest = Duration::ZERO;
    thread::scope(|scope| {
        let saving = || once("save the others together", || store.put_all(items)).unwrap();
        let saving = scope.spawn(saving);
        for text in REQUESTS.iter().cycle() {
            if saving.is_finished() {
                break;
            }
            let query = Query {
                text: text.to_string(),
                ..Query::default()
            };
            let start = Instant::now();
            black_box(store.find(&query).unwrap());
            slowest = slowest.max(start.elapsed());
        }
    });
    println!("{:<32}{:>10.3}", "slowest find meanwhile", ms(slowest));
    assert!(slowest < Duration::from_secs(1), "an import holds up finds");
}

/// Times many answers and holds them to what AkashOS promises.
fn answers<T>(name: &str, rounds: usize, mut answer: impl FnMut(usize) -> T) {
    let mut took: Vec<Duration> = (0..rounds)
        .map(|n| {
            let start = Instant::now();
            black_box(answer(n));
            start.elapsed()
        })
        .collect();
    took.sort_unstable();
    let at = |percent: usize| took[(rounds * percent).div_ceil(100) - 1];
    let columns = [50, 95, 99, 100].map(|percent| format!("{:>10.3}", ms(at(percent))));
    println!("{name:<32}{}", columns.concat());
    let in_time = at(95) < Duration::from_millis(200) && at(100) < Duration::from_secs(1);
    assert!(in_time, "{name} takes too long");
}

fn once<T>(name: &str, work: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = work();
    println!("{name:<32}{:>10.3}", ms(start.elapsed()));
    result
}

fn ms(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("bench-find")
}

fn open() -> AkashFs {
    let kernel = LinuxKernel::new(folder().join("volumes"), folder().join("keys"), "[::1]:0");
    AkashFs::open(Arc::new(kernel.unwrap())).unwrap()
}

/// Another process saves something and has no chance to close the store.
fn kill_a_writer() {
    let mut writer = Command::new(env::current_exe().unwrap())
        .env(TO_BE_KILLED, "1")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = String::new();
    let mut output = BufReader::new(writer.stdout.take().unwrap());
    output.read_line(&mut said).unwrap();
    writer.kill().unwrap();
    writer.wait().unwrap();
    assert_eq!(said.trim(), "saved");
}

/// Makes up items from the words the model knows, the same on every run.
struct Writer {
    /// The most common first.
    words: Vec<String>,
    now_ms: i64,
    seed: u64,
}

impl Writer {
    fn new() -> Self {
        let model = include_str!("../model/tokenizer.json");
        let model: serde_json::Value = serde_json::from_str(model).unwrap();
        let known = model["model"]["vocab"].as_object().unwrap();
        let mut words: Vec<(u64, &String)> = known
            .iter()
            .filter(|(word, _)| word.len() > 2 && word.bytes().all(|b| b.is_ascii_lowercase()))
            .map(|(word, place)| (place.as_u64().unwrap(), word))
            .collect();
        words.sort_unstable();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        Self {
            words: words.into_iter().map(|(_, word)| word.clone()).collect(),
            now_ms: now.as_millis() as i64,
            seed: 7,
        }
    }

    /// From 0 to just under 1.
    fn chance(&mut self) -> f64 {
        self.seed = self.seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.seed;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (mixed ^ (mixed >> 31)) as f64 / 2f64.powi(64)
    }

    fn below(&mut self, end: usize) -> usize {
        ((self.chance() * end as f64) as usize).min(end - 1)
    }

    /// As in any language, the second word is half as common as the first, and so on.
    fn text(&mut self, least: usize, end: usize) -> String {
        let mut text = String::new();
        for _ in 0..least + self.below(end - least) {
            let place = (self.words.len() as f64).powf(self.chance()) as usize;
            text += &self.words[place - 1];
            text.push(' ');
        }
        text
    }

    fn person(&mut self) -> Person {
        let who = self.below(400);
        Person {
            name: format!("{} {}", self.words[4_000 + who], self.words[9_000 + who]),
            address: None,
            role: Some(self.words[2_000 + who].clone()),
        }
    }

    fn item(&mut self, n: usize) -> Item {
        let at_ms = self.now_ms - self.below(3 * 365) as i64 * DAY;
        let body = match n % 10 {
            0 => ItemBody::Note(Note {
                text: self.text(20, 200),
            }),
            1 => ItemBody::Todo(Todo {
                done: true,
                due_ms: Some(at_ms),
                priority: Importance::Normal,
                project: Some(self.text(1, 3)),
                detail: Some(self.text(5, 30)),
            }),
            2 => ItemBody::Event(Event {
                start_ms: at_ms,
                end_ms: at_ms + DAY / 24,
                place: Some(self.text(1, 4)),
                people: vec![self.person(), self.person()],
                detail: Some(self.text(5, 40)),
            }),
            3 => ItemBody::File(FileRef {
                format: "Document".into(),
                extension: "pdf".into(),
                size_bytes: 1_000_000,
                summary: self.text(10, 60),
                pages: None,
                author: Some(self.person()),
                cover: None,
            }),
            _ => ItemBody::Email(Email {
                from: self.person(),
                to: vec![self.person()],
                gist: self.text(6, 16),
                text: self.text(30, 250),
                sent_ms: at_ms,
                unread: false,
                needs_reply: false,
                importance: Importance::Normal,
                thread: None,
            }),
        };
        let follows = (n % 3 == 1).then(|| Link {
            to: ItemId(format!("made-up-{}", self.below(n))),
            relation: Relation::FollowsUp,
        });
        Item {
            id: ItemId(format!("made-up-{n}")),
            title: self.text(3, 9),
            created_ms: at_ms,
            updated_ms: at_ms,
            tags: vec![self.text(1, 2)],
            links: follows.into_iter().collect(),
            sample: false,
            body,
        }
    }
}
