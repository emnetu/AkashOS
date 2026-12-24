//! What changed and the way back, as a window asks for it.

use std::{slice::from_ref, time::Duration};

use akash_proto::{
    Acted, Actor, Appearance, Glance, History, HistoryEntry, HistoryVersion, Item, ItemDetail,
    PastChange, Since, UndoOutcome,
};
use tokio::{sync::Barrier, task::JoinSet, time::sleep};

use super::*;

const TICKETS: &str = "/api/item/todo-tickets";
const MINE: &str = "/api/history?by=person";
const BIN: &str = "/api/history?bin=true";

/// A machine with one item on it, that AkashOS put there.
fn with_item(item: &Value) -> Arc<MemoryKernel> {
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let fs = AkashFs::open(kernel.clone()).unwrap();
    fs.put(serde_json::from_value(item.clone()).unwrap())
        .unwrap();
    kernel
}

async fn done(app: &Router, method: Method, path: &str, body: Value) -> Answer {
    let answer = call(app, method.clone(), path, &body.to_string()).await;
    let status = answer.status;
    assert!(status.is_success(), "{method} {path}: {:?}", answer.body);
    answer
}

async fn delete(app: &Router, path: &str) -> PastChange {
    done(app, Method::DELETE, path, json!(null)).await.json()
}

async fn set_done(app: &Router, is_done: bool) -> Acted {
    let action = json!({ "action": "set_done", "done": is_done });
    let path = format!("{TICKETS}/act");
    done(app, Method::POST, &path, action).await.json()
}

async fn undo(app: &Router, seq: u64) -> UndoOutcome {
    let answer = call(app, Method::POST, &format!("/api/history/{seq}/undo"), "").await;
    assert_eq!(answer.status, StatusCode::OK);
    answer.json()
}

async fn changes(app: &Router, path: &str) -> Vec<PastChange> {
    let history = call(app, Method::GET, path, "").await.json::<History>();
    let entries = history.entries.into_iter();
    entries.map(|HistoryEntry::Change(change)| change).collect()
}

async fn next(app: &Router, back: bool) -> Option<PastChange> {
    let path = format!("/api/history/next?back={back}");
    call(app, Method::GET, &path, "").await.json()
}

async fn canvas(app: &Router) -> Vec<Placement> {
    call(app, Method::GET, "/api/canvas", "").await.json()
}

async fn set(app: &Router, change: Value) -> Option<PastChange> {
    done(app, Method::POST, "/api/setting", change).await.json()
}

async fn settings(app: &Router) -> Settings {
    let boot = call(app, Method::GET, "/api/boot", "").await;
    boot.json::<Boot>().settings
}

#[tokio::test]
async fn a_deleted_item_waits_in_the_bin_and_comes_back_as_it_was() {
    let app = service_on(with_item(&todo("todo-tickets"))).await;
    let found = async || {
        let ask = json!({ "seq": 1, "query": "book the tickets" });
        let glance = done(&app, Method::POST, "/api/glance", ask).await;
        let hits = glance.json::<Glance>().hits.into_iter();
        hits.map(|hit| hit.item).collect::<Vec<Item>>()
    };
    let before = found().await;
    assert_eq!(before.len(), 1);

    let deleted = delete(&app, TICKETS).await;
    assert_eq!(deleted.sentence, "Deleted Book the tickets");
    assert_eq!(deleted.by, Actor::Person);
    assert_eq!(changes(&app, BIN).await, from_ref(&deleted));
    assert_eq!(found().await, []);
    let gone = call(&app, Method::GET, TICKETS, "").await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);

    let UndoOutcome::Done {
        change,
        undone,
        now,
    } = undo(&app, deleted.seq).await
    else {
        panic!("nothing stands in the way")
    };
    let listed = changes(&app, "/api/history?without_undos=true").await;
    assert_eq!(listed[0], undone);
    let back = Some(HistoryVersion::Item {
        item: before[0].clone(),
    });
    assert_eq!((change.undoes, now), (Some(deleted.seq), back));
    assert_eq!(changes(&app, BIN).await, []);
    assert_eq!(found().await, before);
}

#[tokio::test]
async fn taking_back_a_tick_leaves_the_task_as_old_as_it_was() {
    let app = service_on(with_item(&todo("todo-tickets"))).await;
    let task = async || {
        let detail = call(&app, Method::GET, TICKETS, "").await;
        detail.json::<ItemDetail>().item
    };
    let before = task().await;

    let ticked = set_done(&app, true).await;
    assert_eq!(ticked.item, task().await);
    assert_ne!(ticked.item.updated_ms, before.updated_ms);
    // It is done already, so there is nothing to take back, and not the change before either.
    assert_eq!(set_done(&app, true).await.change, None);

    let outcome = undo(&app, ticked.change.unwrap()).await;
    assert!(matches!(outcome, UndoOutcome::Done { .. }));
    assert_eq!(task().await, before);
}

#[tokio::test]
async fn an_undo_that_comes_too_late_changes_nothing_and_shows_both_versions() {
    let todo = todo("todo-tickets");
    let app = service_on(with_item(&todo)).await;
    for x in [10.0, 20.0, 30.0] {
        let mut pin = pin("one", 1, &todo);
        pin["x"] = json!(x);
        done(&app, Method::PUT, "/api/canvas/one", pin).await;
    }
    for name in ["Mira", "Mika", "Mina"] {
        let settings = json!({ "name": name, "onboarded": true });
        done(&app, Method::PUT, "/api/settings", settings).await;
    }
    set_done(&app, true).await;
    let before = changes(&app, MINE).await;
    let [_, _, renamed, _, _, moved, _] = before.as_slice() else {
        panic!("{before:?}")
    };

    let UndoOutcome::ChangedSince {
        now: Some(HistoryVersion::Pin { placement: now }),
        before: Some(HistoryVersion::Pin { placement: was }),
    } = undo(&app, moved.seq).await
    else {
        panic!("the pin was moved again since")
    };
    assert_eq!((now.x, was.x), (30.0, 10.0));
    // Both show the to-do as it is now, like the canvas.
    assert_eq!(now.content, was.content);
    assert_eq!(canvas(&app).await, [now]);

    let UndoOutcome::ChangedSince {
        now: Some(HistoryVersion::Settings { settings: now }),
        before: Some(HistoryVersion::Settings { settings: was }),
    } = undo(&app, renamed.seq).await
    else {
        panic!("the name was changed again since")
    };
    assert_eq!(now.name.as_deref(), Some("Mina"));
    let name = Some("Mira".into());
    assert_eq!(
        was,
        Settings {
            name,
            ..now.clone()
        }
    );
    assert_eq!(settings(&app).await, now);
    assert_eq!(changes(&app, MINE).await, before);
}

#[tokio::test]
async fn an_unpinned_view_comes_back_and_shows_its_items_as_they_are_now() {
    let todo = todo("todo-tickets");
    let app = service_on(with_item(&todo)).await;
    let one = "/api/canvas/one";
    let unpin = async || {
        done(&app, Method::DELETE, one, json!(null)).await;
        changes(&app, MINE).await.swap_remove(0)
    };
    done(&app, Method::PUT, one, pin("one", 1, &todo)).await;
    let unpinned = unpin().await;
    assert_eq!(unpinned.sentence, "Unpinned Left to do");
    // It is kept as long as something deleted, but nobody deleted it.
    assert!(unpinned.bin_until_ms.is_some());
    assert_eq!(changes(&app, BIN).await, []);
    set_done(&app, true).await;
    let UndoOutcome::Done { now, .. } = undo(&app, unpinned.seq).await else {
        panic!("nothing stands in the way")
    };
    let Some(HistoryVersion::Pin { placement }) = now else {
        panic!("it has something to show")
    };
    let shown = serde_json::to_value(&placement).unwrap();
    assert_eq!(shown["view"]["cards"][0]["items"][0]["body"]["done"], true);
    assert_eq!(canvas(&app).await, from_ref(&placement));

    // Without its only item it is pinned again, but there is nothing to show.
    let unpinned = unpin().await;
    let deleted = delete(&app, TICKETS).await;
    let UndoOutcome::Done { now: None, .. } = undo(&app, unpinned.seq).await else {
        panic!("a pin without content must not be shown")
    };
    assert_eq!(canvas(&app).await, []);
    undo(&app, deleted.seq).await;
    assert_eq!(canvas(&app).await, [placement]);
}

#[tokio::test]
async fn undoing_everything_asks_no_provider_that_was_disconnected() {
    let app = service().await;
    let connected = json!({ "provider": "claude", "name": "Mira", "text_size": 18 });
    done(&app, Method::PUT, "/api/settings", connected).await;
    done(&app, Method::DELETE, "/api/providers/claude", json!(null)).await;
    for _ in 0..3 {
        for change in changes(&app, MINE).await {
            undo(&app, change.seq).await;
            assert_eq!(settings(&app).await.provider, None);
        }
    }
    let history = call(&app, Method::GET, "/api/history", "").await;
    let history = String::from_utf8_lossy(&history.body).to_lowercase();
    assert!(history.contains("your name"), "{history}");
    assert!(!history.contains("claude") && !history.contains("provider"));
}

#[tokio::test]
async fn changing_one_setting_keeps_what_another_window_changed() {
    let app = service().await;
    let size = |value: u8, continues| {
        let to = json!({ "setting": "text_size", "value": value });
        json!({ "to": to, "continues": continues })
    };
    let first = set(&app, size(16, None)).await.unwrap();
    let dark = json!({ "to": { "setting": "appearance", "value": "dark" } });
    let dark = set(&app, dark).await.unwrap();
    assert_eq!(
        (dark.sentence.as_str(), &dark.by),
        ("AkashOS is now dark", &Actor::Person)
    );
    let larger = set(&app, size(17, Some(first.seq))).await.unwrap();
    let largest = set(&app, size(18, Some(larger.seq))).await.unwrap();
    assert_eq!(largest.seq, larger.seq);
    assert_eq!(largest.sentence, "Text size is now 18. It was 16");
    assert_eq!(set(&app, size(18, None)).await, None);
    let made = changes(&app, MINE).await;
    assert_eq!(
        made.iter().map(|change| change.seq).collect::<Vec<_>>(),
        [3, 2, 1]
    );

    // Who answers isn't part of the history, so no undo changes it.
    let provider = json!({ "to": { "setting": "provider", "value": "claude" } });
    assert_eq!(set(&app, provider).await, None);
    assert_eq!(changes(&app, MINE).await, made);
    undo(&app, largest.seq).await;
    let expected = Settings {
        appearance: Appearance::Dark,
        text_size: 16,
        provider: Some(ProviderId::Claude),
        ..Settings::default()
    };
    assert_eq!(settings(&app).await, expected);
}

#[tokio::test]
async fn undo_without_saying_more_goes_further_back_and_everything_can_come_back() {
    let app = service_on(with_item(&todo("todo-tickets"))).await;
    // AkashOS put the item there, and nobody means that.
    assert_eq!(next(&app, false).await, None);
    set_done(&app, true).await;
    delete(&app, TICKETS).await;
    let mut made = [
        "Deleted Book the tickets",
        "Marked Book the tickets as done",
    ];
    for expected in made {
        let change = next(&app, false).await.unwrap();
        assert_eq!(change.sentence, expected);
        undo(&app, change.seq).await;
    }
    assert_eq!(next(&app, false).await, None);
    let without_undos = "/api/history?by=person&without_undos=true&words=tickets%20del";
    let [deleted] = changes(&app, without_undos).await.try_into().unwrap();
    assert!(deleted.removed && matches!(deleted.since, Some(Since::Undone { by: None, .. })));

    made.reverse();
    for expected in made {
        let last = next(&app, true).await.unwrap();
        assert_eq!(last.sentence, expected);
        let Some(Since::Undone { by: Some(by), .. }) = last.since else {
            panic!("it says which undo to undo")
        };
        let UndoOutcome::Done { change, .. } = undo(&app, by).await else {
            panic!("nothing stands in the way")
        };
        assert_eq!(change.sentence, expected);
    }
    assert_eq!(next(&app, true).await, None);
    let [deleted] = changes(&app, BIN).await.try_into().unwrap();
    assert_eq!(next(&app, false).await.unwrap().target, deleted.target);
}

#[tokio::test]
async fn saying_twice_that_something_is_done_is_one_change() {
    let kernel = with_item(&todo("todo-tickets"));
    let app = service_on(kernel.clone()).await;
    set_done(&app, true).await;
    kernel.set_now_ms(NOW + 60_000);
    set_done(&app, true).await;
    let [change] = changes(&app, MINE).await.try_into().unwrap();
    assert_eq!(change.sentence, "Marked Book the tickets as done");
    assert!(change.can_undo);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_windows_take_a_change_back_only_once() {
    let kernel = with_item(&todo("todo-tickets"));
    let router = app(kernel.clone(), Surface::Bundled(SURFACE)).unwrap();
    let mut windows = Vec::new();
    for _ in 0..2 {
        let ticket = kernel.window_ticket().unwrap();
        windows.push(window::opened(router.clone(), &ticket).await);
    }
    let deleted = delete(&windows[0], TICKETS).await;
    let start = Arc::new(Barrier::new(10));
    let mut undos = JoinSet::new();
    for app in windows.iter().cycle().take(10) {
        let (app, start) = (app.clone(), start.clone());
        undos.spawn(async move {
            start.wait().await;
            undo(&app, deleted.seq).await
        });
    }
    let (done, refused): (Vec<_>, Vec<_>) = (undos.join_all().await.into_iter())
        .partition(|outcome| matches!(outcome, UndoOutcome::Done { .. }));
    assert_eq!((done.len(), refused.len()), (1, 9));
    for outcome in refused {
        let UndoOutcome::ChangedSince { now, before } = outcome else {
            unreachable!()
        };
        assert!(now.is_some() && now == before);
    }
    assert_eq!(changes(&windows[1], MINE).await.len(), 2);
}

#[tokio::test]
async fn an_item_changed_while_it_is_being_deleted_stays_deleted() {
    // Deleting this much takes long enough for the other window to get between.
    let mut long = todo("todo-tickets");
    long["body"]["detail"] = json!("word ".repeat(600_000));
    let app = service_on(with_item(&long)).await;
    let change = async {
        sleep(Duration::from_millis(5)).await;
        let body = r#"{"action":"set_done","done":true}"#;
        call(&app, Method::POST, &format!("{TICKETS}/act"), body).await
    };
    let (deleted, changed) = tokio::join!(delete(&app, TICKETS), change);
    assert_eq!(changed.status, StatusCode::NOT_FOUND);
    let gone = call(&app, Method::GET, TICKETS, "").await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
    assert_eq!(changes(&app, BIN).await, [deleted]);
}

#[tokio::test]
async fn disconnecting_keeps_what_was_undone_at_the_same_moment() {
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let fs = AkashFs::open(kernel.clone()).unwrap();
    let before = Settings {
        name: Some("Before".into()),
        // Takes long enough to read and write for the other window to get between.
        theme: "a".repeat(1 << 20),
        provider: Some(ProviderId::Claude),
        ..Settings::default()
    };
    let bytes = serde_json::to_vec(&before).unwrap();
    fs.set_record("settings", "person", &bytes).unwrap();
    let after = Settings {
        name: Some("After".into()),
        ..before
    };
    fs.by(Actor::Person).save_settings(&after).unwrap();
    drop(fs);

    let app = service_on(kernel).await;
    let undo = async {
        sleep(Duration::from_millis(5)).await;
        undo(&app, 1).await
    };
    let disconnect = call(&app, Method::DELETE, "/api/providers/claude", "");
    let (undone, disconnected) = tokio::join!(undo, disconnect);
    assert!(matches!(undone, UndoOutcome::Done { .. }));
    assert_eq!(disconnected.status, StatusCode::OK);
    let settings = settings(&app).await;
    assert_eq!(settings.name.as_deref(), Some("Before"));
    assert_eq!(settings.provider, None);
}
