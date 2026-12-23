//! What the launcher shows while someone types: soon useful, then settled.

use std::{sync::Arc, time::Instant};

use akash_proto::{GlanceRequest, Hit};

use super::{
    requests::{self, Case},
    world::{TODAY, planted, world},
};
use crate::{
    Agent,
    gather::{Answer, world::World},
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
    let world = world(TODAY);
    let answer = || {
        let glance = Answer::glance(&world, "How many people", TODAY, None, 0);
        let ids: Vec<_> = glance.hits.into_iter().map(|hit| hit.item.id).collect();
        (glance.headline, ids)
    };
    let first = answer();
    for _ in 0..60 {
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

/// `cargo test --release -p akash-agent keystrokes -- --ignored --nocapture`
#[test]
#[ignore = "measures the time for each keystroke, so it needs a release build"]
fn keystrokes() {
    let fs = planted(TODAY);
    let kernel = Arc::new(akash_kernel::MemoryKernel::new(TODAY.now).unwrap());
    let agent = Agent::new(fs, kernel).unwrap();
    let mut times = vec![];
    for case in all().iter().step_by(4) {
        let request = &case.turns[0];
        for (at, c) in request.char_indices() {
            let query = request[..at + c.len_utf8()].to_owned();
            let ask = GlanceRequest {
                seq: 0,
                query,
                utc_offset_min: TODAY.offset,
            };
            let start = Instant::now();
            agent.glance(&ask).unwrap();
            times.push(start.elapsed().as_secs_f64() * 1000.0);
        }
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
