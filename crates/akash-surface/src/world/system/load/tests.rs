use akash_proto::{MachineSample, ProviderId, SessionId, WorkloadReading};

use super::{words::*, *};
use crate::canvas::cards::format::Clock;

const CLOCK: Clock = Clock {
    now_ms: 86_400_000,
    offset_min: 60,
};

fn term(id: &str) -> MachineOwner {
    MachineOwner::Terminal {
        session_id: SessionId(id.into()),
    }
}

fn copilot() -> MachineOwner {
    MachineOwner::Provider {
        provider: ProviderId::Copilot,
    }
}

/// What a reading says about each, in percent and megabytes.
fn read(all: &[(MachineOwner, Option<f32>, Option<u64>)]) -> MachineReading {
    let scope = |owner: &MachineOwner| match owner {
        MachineOwner::Terminal { .. } => MachineScope::WorkspaceContainer,
        _ => MachineScope::Container,
    };
    MachineReading {
        current: MachineSample {
            scope: MachineScope::Container,
            at_ms: 0,
            processor_percent: None,
            memory_used_bytes: None,
            memory_limit_bytes: None,
            volumes_used_bytes: None,
            volumes_free_bytes: None,
            network_in_bytes_per_second: None,
            network_out_bytes_per_second: None,
        },
        workloads: all
            .iter()
            .map(|(owner, share, memory)| WorkloadReading {
                owner: owner.clone(),
                scope: scope(owner),
                at_ms: 0,
                processor_percent: *share,
                resident_bytes: memory.map(|mb| mb * 1_000_000),
            })
            .collect(),
        why_slow: String::new(),
        history: Vec::new(),
    }
}

fn order(loads: &[Load]) -> Order {
    let mut order = Order::default();
    order.follow(loads);
    order
}

fn now(all: &[(MachineOwner, f32)]) -> Vec<Load> {
    let all: Vec<_> = all
        .iter()
        .map(|(owner, share)| (owner.clone(), Some(*share), Some(200)))
        .collect();
    loads(&read(&all)).unwrap()
}

#[test]
fn several_programs_of_one_owner_are_one_line_and_what_is_unknown_stays_unknown() {
    let all = loads(&read(&[
        (copilot(), Some(12.0), Some(200)),
        (term("a"), None, Some(40)),
        (copilot(), Some(30.0), Some(100)),
    ]))
    .unwrap();
    let [answers, terminal] = &all[..] else {
        panic!("{all:?}");
    };
    // They share some of their memory, so together it isn't 300 MB.
    assert_eq!((answers.share, answers.memory), (Some(42.0), None));
    assert_eq!((terminal.share, terminal.is_little()), (None, false));

    let half_known = read(&[(copilot(), Some(12.0), None), (copilot(), None, None)]);
    assert_eq!(loads(&half_known).unwrap()[0].share, None);

    let mut blind = read(&[]);
    blind.current.scope = MachineScope::Unavailable;
    assert_eq!(loads(&blind), None);
}

#[test]
fn a_build_in_a_terminal_is_the_cause_even_though_akashos_does_nothing() {
    let own = |owner: &MachineOwner| *owner == term("mine");
    let why = |loads: &[Load]| why(loads, |_| "The terminal in relay".into(), own);
    let slow = now(&[
        (MachineOwner::AkashOs, 0.4),
        (term("relay"), 75.0),
        (term("mine"), 24.0),
    ]);
    assert_eq!(cause(&slow), Some(Cause::One(term("relay"))));
    assert_eq!(
        why(&slow).unwrap(),
        "The terminal in relay takes most of the processor, so yours is slower."
    );
    // Nobody waits for it while the other terminal does nothing.
    let alone = now(&[(term("relay"), 97.0), (term("mine"), 0.0)]);
    assert_eq!(
        why(&alone).unwrap(),
        "The terminal in relay takes most of the processor."
    );
    // Terminals have a limit of their own, so AkashOS doesn't take anything from them.
    let answers = now(&[(copilot(), 92.0), (term("mine"), 60.0)]);
    assert!(!is_waiting(&answers, &copilot(), own));
}

#[test]
fn when_none_takes_most_of_it_all_of_them_are_the_cause() {
    let many = now(&[
        (term("a"), 48.0),
        (term("b"), 40.0),
        (term("c"), 6.0),
        (term("d"), 1.0),
    ]);
    assert_eq!(cause(&many), Some(Cause::Terminals(3)));
    let said = "3 terminals are busy at once and use all they may.";
    assert_eq!(lead(&many).unwrap(), said);
    // Below their limit nobody waits, and the lines say who is at work.
    let some = now(&[(term("a"), 60.0), (term("b"), 20.0)]);
    assert_eq!((cause(&some), lead(&some)), (None, None));
}

#[test]
fn it_is_only_quiet_when_all_of_it_was_measured() {
    let quiet = [(term("a"), Some(3.0), None), (copilot(), Some(24.0), None)];
    let said = "Nothing here uses much right now.";
    assert_eq!(lead(&loads(&read(&quiet)).unwrap()).unwrap(), said);
    let unknown = [(term("a"), None, None), (copilot(), Some(0.0), None)];
    assert_eq!(lead(&loads(&read(&unknown)).unwrap()), None);
    assert_eq!(lead(&[]), None);
}

#[test]
fn the_order_is_made_once_and_new_ones_come_last() {
    let terminals = |order: &Order, loads: &[Load]| {
        let (lines, _) = order.lines(Group::Terminals, loads, |_| false);
        lines
    };
    // The first reading knows no share yet, so it decides nothing.
    let unknown = loads(&read(&[(term("a"), None, None), (term("b"), None, None)])).unwrap();
    let mut order = order(&unknown);
    assert_eq!(terminals(&order, &unknown), [term("a"), term("b")]);
    let first = now(&[(term("a"), 2.0), (term("b"), 40.0), (copilot(), 9.0)]);
    order.follow(&first);
    assert_eq!(terminals(&order, &first), [term("b"), term("a")]);
    assert_eq!(order.groups(), [Group::Terminals, Group::Rest]);
    let later = now(&[
        (term("new"), 90.0),
        (term("a"), 60.0),
        (term("newer"), 95.0),
        (term("b"), 0.0),
    ]);
    order.follow(&later);
    let lines = ["b", "a", "new", "newer"].map(term);
    assert_eq!(terminals(&order, &later), lines);
    assert_eq!(
        [4, 3].map(|at| order.owners[at].clone()),
        [term("newer"), term("new")]
    );
}

#[test]
fn what_is_to_blame_stands_at_the_top() {
    let order = order(&now(&[(term("a"), 2.0), (copilot(), 95.0)]));
    assert_eq!(order.groups(), [Group::Rest, Group::Terminals]);
}

#[test]
fn after_ctrl_c_a_line_says_so_until_it_has_stopped_or_took_no_notice() {
    let at = |share: Option<f32>| {
        let all = loads(&read(&[(term("a"), share, Some(200))]));
        all.unwrap().remove(0)
    };
    let asked = News::Asked {
        at_ms: 60_000,
        busy: 0,
    };
    assert_eq!(asked.after(Some(&at(Some(2.0)))), None);
    assert_eq!(asked.after(None), None, "It isn't there any more");
    // Without a share nobody knows whether it stopped.
    assert_eq!(asked.after(Some(&at(None))), Some(asked));
    let mut now = asked;
    for _ in 0..5 {
        assert_eq!(news(now, &CLOCK), "Ctrl C went to it at 01:01.");
        now = now.after(Some(&at(Some(80.0)))).unwrap();
    }
    let ignored = "Ctrl C went to it at 01:01, but it's still busy.";
    assert_eq!(
        (now.is_ignored(), news(now, &CLOCK)),
        (true, ignored.into())
    );
    let closed = News::Closed { at_ms: 60_000 };
    assert_eq!(closed.after(None), Some(closed));
    assert_eq!(news(closed, &CLOCK), "You closed it at 01:01.");
}

#[test]
fn four_or_more_that_use_almost_nothing_are_put_away_until_they_do_something() {
    let little = |id: &str| (term(id), Some(0.2), Some(30));
    let mut all = vec![
        little("a"),
        little("b"),
        little("c"),
        (copilot(), Some(0.0), Some(9)),
    ];
    let away = |order: &Order, loads: &[Load]| {
        [Group::Terminals, Group::Rest].map(|group| order.lines(group, loads, |_| false).1)
    };
    let few = loads(&read(&all)).unwrap();
    assert_eq!(away(&order(&few), &few), [0, 0]);
    all.push(little("d"));
    let many = loads(&read(&all)).unwrap();
    let order = order(&many);
    // AkashOS and its agents always have their line.
    assert_eq!(away(&order, &many), [4, 0]);
    all[1].1 = Some(30.0);
    all.push(little("new"));
    let later = loads(&read(&all)).unwrap();
    assert_eq!(away(&order, &later), [3, 0]);
    // Somebody just closed that one, or wants to see all of them.
    let (lines, away) = order.lines(Group::Terminals, &later, |it| *it == term("a"));
    assert_eq!((lines.len(), away), (3, 2));
}

#[test]
fn numbers_and_names_read_like_a_person_would_write_them() {
    let shares = [None, Some(0.0), Some(0.3), Some(1.0), Some(74.6)].map(share);
    assert_eq!(shares, ["–", "0%", "<1%", "1%", "75%"]);
    let sizes = [
        None,
        Some(60_400_000),
        Some(999_600_000),
        Some(3_140_000_000),
    ]
    .map(size);
    assert_eq!(sizes, ["–", "60 MB", "1.0 GB", "3.1 GB"]);
    let names = [1, 2, 5, 6, 12, 22].map(|nth| terminal(Some("relay"), nth));
    let nth = ["", "second ", "fifth ", "6th ", "12th ", "22nd "];
    assert_eq!(names, nth.map(|nth| format!("The {nth}terminal in relay")));
    assert_eq!(inside(&names[1]), "the second terminal in relay");
    assert_eq!(inside(&terminal(None, 1)), "a terminal");
    assert_eq!(inside("AkashOS itself"), "AkashOS itself");
}
