//! What the launcher shows while someone types: soon useful, then settled.

use std::{sync::Arc, time::Instant};

use akash_proto::{GlanceRequest, Hit};

use super::{
    requests::{self, Case},
    world::{TODAY, planted, world},
};
use crate::{
    Agent,
    gather::{Answer, Gap, world::World},
};

fn first(hits: &[Hit]) -> Option<&str> {
    hits.first().map(|hit| hit.item.id.as_str())
}

fn all() -> Vec<Case> {
    let text = match std::env::var("AKASH_REQUESTS") {
        Ok(path) => std::fs::read_to_string(path).unwrap(),
        Err(_) => include_str!("requests.txt").into(),
    };
    requests::cases(&text, TODAY)
}

/// Every headline on the way to a request, without repeats of the one before.
fn typed(world: &Arc<World>, request: &str) -> Vec<(usize, String)> {
    let mut seen: Vec<(usize, String)> = vec![];
    let ends = request.char_indices().map(|(at, c)| at + c.len_utf8());
    for (n, end) in ends.enumerate() {
        let glance = Answer::glance(world, &request[..end], TODAY, None, 0);
        let headline = glance.headline.expect("there is always something to say");
        if seen.last().is_none_or(|(_, last)| *last != headline) {
            seen.push((n + 1, headline));
        }
    }
    seen
}

#[test]
fn the_same_words_get_the_same_answer_every_time() {
    let fs = planted(TODAY);
    let answer = || {
        // Indexed again each time, as nothing in the order of an index may show.
        let world = World::load(&fs, None).unwrap();
        let glance = Answer::glance(&world, "How many people", TODAY, None, 0);
        let ids: Vec<_> = glance.hits.into_iter().map(|hit| hit.item.id).collect();
        (glance.headline, ids)
    };
    let first = answer();
    for _ in 0..20 {
        assert_eq!(answer(), first);
    }
}

#[test]
fn a_finished_request_reads_the_same_in_the_launcher_and_on_the_wall() {
    let world = world(TODAY);
    let mut apart = vec![];
    for case in all() {
        let [request] = case.turns.as_slice() else {
            continue;
        };
        let answer = Answer::read(&world, request, TODAY, None);
        if answer.plan().is_none() {
            continue;
        }
        let glance = Answer::glance(&world, request, TODAY, None, 0);
        if first(&answer.hits) != first(&glance.hits) {
            let (a, b) = (first(&answer.hits), first(&glance.hits));
            apart.push(format!("{request}: {a:?} but {b:?} while typing"));
        }
    }
    assert!(apart.is_empty(), "{apart:#?}");
}

/// Somebody who tells the launcher to do something hears there that it can't, and does not see
/// whatever shares a word with it.
#[test]
fn the_launcher_says_what_cannot_be_done() {
    let world = world(TODAY);
    let mut told = 0;
    for case in all() {
        let [request] = case.turns.as_slice() else {
            continue;
        };
        let answer = Answer::read(&world, request, TODAY, None);
        let Some(Gap::Cannot(what)) = answer.gap else {
            continue;
        };
        told += 1;
        let glance = Answer::glance(&world, request, TODAY, None, 0);
        let headline = glance.headline.as_deref();
        assert_eq!(headline, Some(format!("AkashOS can't {what} yet").as_str()));
        assert_eq!(first(&glance.hits), first(&answer.hits), "{request}");
    }
    assert!(told > 40, "{told}");
    // Not understood, and it says so above whatever else is worth knowing.
    let lost = Answer::glance(&world, "the thing from the other day", TODAY, None, 0);
    assert!(
        lost.detail
            .unwrap()
            .starts_with("Not sure yet what you mean.")
    );
}

/// "What", "what needs": the answer to half a question is never that there is nothing.
#[test]
fn an_unfinished_request_does_not_claim_there_is_nothing() {
    let world = world(TODAY);
    let mut claims = vec![];
    for case in all().iter().step_by(7) {
        let [request] = case.turns.as_slice() else {
            continue;
        };
        if Answer::read(&world, request, TODAY, None).hits.is_empty() {
            continue;
        }
        for (_, headline) in typed(&world, request) {
            if headline.starts_with("Nothing about") || headline.starts_with("Nothing from") {
                claims.push(format!("{request}: {headline}"));
            }
        }
    }
    assert!(claims.is_empty(), "{claims:#?}");
}

/// `cargo test -p akash-agent typing -- --ignored --nocapture`
#[test]
#[ignore = "types every request letter by letter and prints how the answers move"]
fn typing() {
    let world = world(TODAY);
    let mut moves = vec![];
    for case in all() {
        let [request] = case.turns.as_slice() else {
            continue;
        };
        let seen = typed(&world, request);
        // Going back to an answer that was already dropped is what feels nervous.
        let back = (2..seen.len())
            .filter(|&i| seen[1..i].iter().any(|(_, h)| *h == seen[i].1))
            .count();
        let last = seen.last().unwrap().0 as f64 / request.chars().count() as f64;
        moves.push((seen.len() - 1, back, last, request.clone(), seen));
    }
    let n = moves.len() as f64;
    moves.sort_by_key(|m| (m.1, m.0));
    let mean = |of: &dyn Fn(&(usize, usize, f64)) -> f64| {
        moves.iter().map(|m| of(&(m.0, m.1, m.2))).sum::<f64>() / n
    };
    for (changes, back, _, request, seen) in moves.iter().rev().take(40) {
        println!("\n{request}: {changes} changes, {back} back");
        for (letters, headline) in seen {
            println!("  {letters:>3} {headline}");
        }
    }
    println!(
        "\n{n} requests: {:.2} changes each, {:.2} back, settled after {:.0}% of the letters",
        mean(&|m| m.0 as f64),
        mean(&|m| m.1 as f64),
        100.0 * mean(&|m| m.2)
    );
}

/// The sample world, and copies of it from other years until there are `n` items.
fn crowded(n: usize) -> Arc<akash_fs::AkashFs> {
    const YEAR: i64 = 365 * 86_400_000;
    let fs = planted(TODAY);
    let items = world(TODAY).items.clone();
    let mut copies = vec![];
    for (i, item) in items.iter().cycle().enumerate().take(n - items.len()) {
        let round = (i / items.len() + 1) as i64;
        let mut copy = item.clone();
        copy.id = format!("{}-{round}", item.id).as_str().into();
        copy.title = format!("{} {round}", item.title);
        copy.created_ms -= round * YEAR / 12;
        copy.updated_ms -= round * YEAR / 12;
        copy.links.clear();
        match &mut copy.body {
            akash_proto::ItemBody::Email(m) => m.sent_ms -= round * YEAR / 12,
            akash_proto::ItemBody::Todo(t) => t.done = true,
            akash_proto::ItemBody::Event(e) => {
                e.start_ms -= round * YEAR / 12;
                e.end_ms -= round * YEAR / 12;
            }
            _ => {}
        }
        copies.push(copy);
    }
    fs.put_all(copies).unwrap();
    fs
}

/// `cargo test --release -p akash-agent keystrokes -- --ignored --nocapture`, with
/// `AKASH_ITEMS=5000` for a store of that size.
#[test]
#[ignore = "measures the time for each keystroke, so it needs a release build"]
fn keystrokes() {
    let n = std::env::var("AKASH_ITEMS").map_or(0, |n| n.parse().unwrap());
    let fs = if n > 100 { crowded(n) } else { planted(TODAY) };
    let start = Instant::now();
    let loaded = World::load(&fs, None).unwrap();
    println!(
        "{} items indexed in {:.1} ms",
        loaded.items.len(),
        start.elapsed().as_secs_f64() * 1000.0
    );
    let kernel = Arc::new(akash_kernel::MemoryKernel::new(TODAY.now).unwrap());
    let agent = Agent::new(fs, kernel).unwrap();
    let mut times = vec![];
    let mut slowest: Vec<(f64, String)> = vec![];
    for case in all().iter().step_by(if n > 100 { 40 } else { 4 }) {
        let request = &case.turns[0];
        for (at, c) in request.char_indices() {
            let query = request[..at + c.len_utf8()].to_owned();
            let ask = GlanceRequest {
                seq: 0,
                query,
                utc_offset_min: TODAY.offset,
                ..GlanceRequest::default()
            };
            let here = super::offers::here("");
            let start = Instant::now();
            agent.glance(&ask, here, &|_| None, &|| None).unwrap();
            let took = start.elapsed().as_secs_f64() * 1000.0;
            times.push(took);
            slowest.push((took, ask.query));
        }
    }
    slowest.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (took, query) in slowest.iter().take(12) {
        println!("  {took:.1} ms  {query}");
    }
    times.sort_by(f64::total_cmp);
    let at = |share: f64| times[((times.len() - 1) as f64 * share) as usize];
    println!(
        "{} keystrokes: {:.1} ms median, {:.1} ms at 95%, {:.1} ms at 99%, {:.1} ms at most",
        times.len(),
        at(0.5),
        at(0.95),
        at(0.99),
        at(1.0)
    );
}

/// A window shows these as matches, so what matters today must not pass for one.
#[test]
fn only_what_fits_the_words_has_a_score() {
    let world = world(TODAY);
    for (typed, fits) in [
        ("kenji", true),
        ("theo", true),
        ("keni", true),
        ("packing for tokyo", true),
        ("what needs a reply?", true),
        ("zeb", false),
        ("wha", false),
        ("zebra", false),
        ("How does the board decide which ferries to show?", false),
    ] {
        let glance = Answer::glance(&world, typed, TODAY, None, 0);
        assert!(!fits || !glance.hits.is_empty(), "{typed}");
        let scored = glance.hits.iter().filter(|hit| hit.score > 0.0).count();
        assert_eq!(scored, if fits { glance.hits.len() } else { 0 }, "{typed}");
    }
}

/// Beside a word that is nowhere, whatever matters today would look like an answer to it.
#[test]
fn a_word_that_is_nowhere_is_said_to_be_missing_and_nothing_else_is() {
    let world = world(TODAY);
    for typed in ["zebra crossing", "zebra ", "is there anything about zebras"] {
        let glance = Answer::glance(&world, typed, TODAY, None, 0);
        let headline = glance.headline.unwrap();
        assert!(headline.starts_with("Nothing"), "{typed}: {headline}");
        assert!(glance.hits.is_empty() && glance.detail.is_none(), "{typed}");
    }
}

/// It looks through what somebody keeps, and not into their projects. So it says where there is
/// nothing.
#[test]
fn nothing_is_only_said_about_where_it_looked() {
    let world = world(TODAY);
    for (asked, title) in [
        (
            "How does the board decide which ferries to show?",
            "Nothing in your mail, notes or plans matches “board decide which ferries”",
        ),
        (
            "anything about zebras",
            "Nothing about zebras in your mail, notes or plans",
        ),
    ] {
        let answer = Answer::read(&world, asked, TODAY, None);
        let notice = answer.notice();
        assert_eq!(notice.title, title);
        assert!(
            notice.detail.ends_with("Projects weren't searched."),
            "{}",
            notice.detail
        );
    }
}
