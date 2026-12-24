use akash_proto::{MayChange, ProviderId, RunAbout, RunState, RunWith};
use tokio::time::advance;

use super::*;
use crate::{
    hostile::{with_rules, with_secrets},
    lab::{Lab, finish, shop, start, until_it, wait},
};

fn plan(may_change: MayChange) -> RunPlan {
    RunPlan {
        others: 0,
        project_id: shop(),
        about: None,
        may_change,
        with: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_stays_out_is_known_before_anything_starts() {
    use LeftOutWhy::{Git, HoldsKey, Private, Unsafe};
    let lab = with_secrets();
    let runs = lab.open().await;
    let preview = runs.preview(plan(MayChange::Everything)).unwrap();
    let left_out = preview
        .left_out
        .iter()
        .map(|left| (&left.path[..], left.why));
    let expected = [
        (".env", Private),
        (".git/", Git),
        ("same.txt", Unsafe),
        ("way-out", Unsafe),
        ("web/backup.txt", HoldsKey),
        ("web/local_secrets.py", Private),
        ("web/server.pem", Private),
    ];
    assert_eq!(left_out.collect::<Vec<_>>(), expected);
    assert_eq!((preview.left_out_count, preview.whole), (7, true));
    assert_eq!(preview.hurdles, []);
    assert_eq!(runs.since(0).runs, []);

    let run = start(&runs, vec![finish()]);
    let run = until_it(&runs, &run, RunState::Ready).await;
    assert_eq!(run.left_out, 7);
    assert_eq!(runs.get(&run.run_id).unwrap().left_out, preview.left_out);
}

#[tokio::test]
async fn it_says_when_the_persons_own_list_cant_be_seen() {
    let cant = "AkashOS can't see your computer's own Git ignore list.";
    for (lab, says) in [(Lab::new(), Some(cant)), (with_rules(), None)] {
        let preview = lab.open().await.preview(plan(MayChange::Everything));
        assert_eq!(preview.unwrap().blind_spot.as_deref(), says);
    }
}

#[tokio::test]
async fn every_gap_says_what_is_wrong_with_it() {
    let lab = Lab::new();
    let runs = lab.open().await;
    for _ in 0..16 {
        start(&runs, vec![wait(60_000)]);
    }
    let names = ["bookings/", "hours.toml", "Hours.toml"];
    let paths = names.map(String::from).into();
    let mut plan = plan(MayChange::Only { paths });
    plan.about = Some(RunAbout {
        path: "ours.toml".into(),
        line: 1,
        lines: vec![],
        revision: None,
    });
    let provider = ProviderId::Gpt;
    plan.with = Some(RunWith::Model { provider });
    let hurdles = runs.preview(plan).unwrap().hurdles;
    let hurdles = hurdles
        .iter()
        .map(|h| (h.at, h.path.as_deref(), &h.says[..]));
    let expected = [
        (
            RunGap::About,
            Some("ours.toml"),
            "There is no ours.toml in your project as it is saved.",
        ),
        (
            RunGap::MayChange,
            Some("bookings/"),
            "There's nothing called “bookings/” in shop.",
        ),
        (
            RunGap::MayChange,
            Some("Hours.toml"),
            "There's no “Hours.toml”, but there is “hours.toml”.",
        ),
        (RunGap::With, None, "Nobody is signed in."),
        (
            RunGap::Room,
            None,
            "16 agents are at work, the most there can be. Stop one, or wait.",
        ),
    ];
    assert_eq!(hurdles.collect::<Vec<_>>(), expected);
}

#[tokio::test(start_paused = true)]
async fn a_look_is_used_again_only_for_a_moment() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let left_out = |may_change| {
        let preview = runs.preview(plan(may_change));
        preview.unwrap().left_out_count
    };
    let everything = MayChange::Everything;
    let before = left_out(everything.clone());
    let ignored = "hours.toml\n";
    std::fs::write(lab.project().join(".gitignore"), ignored).unwrap();
    assert_eq!(left_out(everything.clone()), before);
    advance(FRESH).await;
    assert_eq!(left_out(everything), before + 1);
    // Naming a file changes what stays out, so it needs a look of its own.
    let paths = vec!["hours.toml".into()];
    assert_eq!(left_out(MayChange::Only { paths }), before);
}
