//! The way back from what happens in a terminal.

use std::fs;

use tokio::time::sleep;

use super::*;

struct River {
    tmp: tempfile::TempDir,
    workspace: Workspace,
    project_id: ProjectId,
}

impl River {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let at = |name: &str| tmp.path().join(name);
        fs::create_dir(at("river")).unwrap();
        let kernel = LinuxKernel::new(at("data"), at("keys"), "127.0.0.1:0").unwrap();
        let kernel = kernel.with_project(at("river")).unwrap();
        let workspace = Workspace::new(Arc::new(kernel)).unwrap();
        Self {
            project_id: workspace.catalog().projects[0].project_id.clone(),
            workspace,
            tmp,
        }
    }

    fn change(&self, text: &str) {
        fs::write(self.tmp.path().join("river").join("file"), text).unwrap();
    }

    /// Why it was saved, the first one first.
    async fn saved(&self) -> Vec<String> {
        let project_id = self.project_id.clone();
        let list = self.workspace.list_checkpoints(ProjectRef { project_id });
        let list = list.await.unwrap();
        list.into_iter().rev().map(|saved| saved.note).collect()
    }

    async fn open(&self, name: &str, without_checkpoint: bool) -> Result<Peer> {
        let (pty, peer) = transport(SessionId(name.into()));
        let request = TerminalOpen {
            project_id: self.project_id.clone(),
            size: SIZE,
            without_checkpoint,
        };
        let id = peer.id.clone();
        let open = self.workspace.open_with(request, id, async { Ok(pty) });
        open.await.map(|_| peer)
    }

    async fn close(&self, peer: Peer) {
        let session_id = peer.id;
        let closed = self.workspace.close(TerminalClose { session_id }).await;
        closed.unwrap();
        // The time stands still while something is saved.
        sleep(Duration::from_secs(1)).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_project_is_saved_before_while_and_after_a_terminal_is_used() {
    let river = River::new();
    river.change("one");
    let (pty, first) = transport(SessionId("first".into()));
    let request = TerminalOpen {
        project_id: river.project_id.clone(),
        size: SIZE,
        without_checkpoint: false,
    };
    let connect = async {
        assert_eq!(river.saved().await, ["Before a terminal opened"]);
        Ok(pty)
    };
    let open = river
        .workspace
        .open_with(request, first.id.clone(), connect);
    open.await.unwrap();

    // The first one already looks after the project.
    river.change("two");
    let second = river.open("second", false).await.unwrap();
    sleep(SAVE_EVERY * 3).await;
    assert_eq!(river.saved().await.len(), 1);

    first.output.send(b"$ ".to_vec()).await.unwrap();
    sleep(SAVE_EVERY + Duration::from_secs(1)).await;
    assert_eq!(river.saved().await[1..], ["While a terminal was open"]);
    river.close(first).await;
    assert_eq!(river.saved().await.len(), 2);

    river.change("three");
    river.close(second).await;
    assert_eq!(river.saved().await[2..], ["After a terminal closed"]);
}

#[tokio::test(start_paused = true)]
async fn without_a_way_back_a_terminal_only_opens_when_asked_to() {
    let river = River::new();
    let mut listener = river.workspace.follow_checkpoints();
    let place = &river.workspace.catalog().projects[0].place;
    let in_the_way = river.tmp.path().join("data");
    let in_the_way = in_the_way.join(format!("checkpoints-{}.akv", place.0));
    fs::create_dir(&in_the_way).unwrap();

    let refused = river.open("refused", false).await;
    assert!(matches!(refused, Err(Error::NoWayBack(_))));
    assert!(river.workspace.catalog().terminals.is_empty());
    let (_, trouble) = listener.next_event().await.unwrap();
    let why = "The earlier versions of this project can't be reached.";
    assert_eq!(
        (&trouble[0].project_id, &*trouble[0].message),
        (&river.project_id, why)
    );

    let _open = river.open("open", true).await.unwrap();
    assert_eq!(river.workspace.catalog().terminals.len(), 1);
    fs::remove_dir(&in_the_way).unwrap();
    sleep(SAVE_EVERY + Duration::from_secs(1)).await;
    assert_eq!(river.saved().await, ["While a terminal was open"]);
    assert_eq!(listener.next_event().await.unwrap(), (vec![], vec![]));
}

#[tokio::test(start_paused = true)]
async fn whoever_stops_waiting_can_open_it_at_once() {
    let river = River::new();
    let turns = river.workspace.keeper.turns.clone();
    let others = turns.acquire_many_owned(2).await;
    let waiting = river.open("waiting", false);
    assert!(timeout(SAVE_EVERY, waiting).await.is_err());
    assert!(river.workspace.terminals.pause(&river.project_id).is_ok());

    let _open = river.open("open", true).await.unwrap();
    assert!(river.saved().await.is_empty());
    drop(others);
    sleep(Duration::from_secs(1)).await;
    assert_eq!(river.saved().await, ["While a terminal was open"]);
}
