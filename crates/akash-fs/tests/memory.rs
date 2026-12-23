//! Mail comes from anyone and can carry anything. The store keeps all of it, and what
//! that costs stays in proportion.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
};

use akash_fs::{AkashFs, Query};
use akash_kernel::MemoryKernel;
use akash_proto::{Email, Importance, Item, ItemBody, Person};

struct Counted;
static HELD: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let held = HELD.fetch_add(layout.size(), Relaxed) + layout.size();
        MOST.fetch_max(held, Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        HELD.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static MEMORY: Counted = Counted;

/// Words that nobody has ever used, each of them different.
fn noise(words: u64) -> String {
    let letter = |n: u64, place: u32| char::from(b'a' + (n / 26u64.pow(place) % 26) as u8);
    let word = |n: u64| (0..7).map(move |place| letter(n * 4_999_999_937, place));
    (0..words).flat_map(|n| word(n).chain([' '])).collect()
}

#[test]
fn a_huge_mail_is_kept_whole_and_costs_little() {
    let mail = Item {
        id: "email-huge".into(),
        title: "Lantern proofs".into(),
        created_ms: 0,
        updated_ms: 0,
        tags: vec![],
        links: vec![],
        sample: false,
        body: ItemBody::Email(Email {
            from: Person {
                name: "Ondine Paper".into(),
                address: None,
                role: None,
            },
            to: vec![],
            gist: "The printer sent its whole log.".into(),
            text: format!("The cardboard is too thin. {}", noise(300_000)),
            sent_ms: 0,
            unread: true,
            needs_reply: false,
            importance: Importance::Normal,
            thread: None,
        }),
    };
    let kernel = Arc::new(MemoryKernel::new(0).unwrap());
    AkashFs::open(kernel.clone())
        .unwrap()
        .put(mail.clone())
        .unwrap();

    let before = HELD.load(Relaxed);
    MOST.store(before, Relaxed);
    let fs = AkashFs::open(kernel).unwrap();
    let most = (MOST.load(Relaxed) - before) / 1_000_000;
    // The mail itself takes 2.4 MB, and reading it from the disk needs a few copies.
    assert!(most < 25, "opening the store took {most} MB");

    assert_eq!(fs.get(&mail.id).unwrap().as_ref(), Some(&mail));
    for text in ["lantern proofs", "mail from Ondine", "thin cardboard"] {
        let query = Query {
            text: text.into(),
            ..Query::default()
        };
        let found = fs.find(&query).unwrap();
        assert!(found.iter().any(|hit| hit.item.id == mail.id), "{text}");
    }
}
