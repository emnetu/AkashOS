//! On a desktop the CLI keeps our conversations beside the person's own.
//! Record exactly what we may delete, even if the program never comes back.

use std::sync::Arc;

use akash_fs::AkashFs;
use akash_kernel::{Kernel, SharedKernel};
use copilot_sdk::{Client, CreateSessionOptions, ErrorKind, SessionErrorKind, session::Session};
use serde_json::json;
use tokio::time::timeout;

use super::{Call, END_TIMEOUT, Problem, Runtime, START_TIMEOUT, failure, fresh_home, random};
use crate::Agent;

pub(super) const CONVERSATIONS: &str = "copilot-conversations";

pub(super) struct Name {
    id: String,
    recorded: Option<Arc<AkashFs>>,
    creating: bool,
}

impl Runtime {
    pub(super) fn note(&self, kernel: &dyn Kernel, fs: &Arc<AkashFs>) -> Call<Name> {
        let id = uuid::Builder::from_random_bytes(random(kernel)?)
            .into_uuid()
            .to_string();
        let recorded = if self.home.is_none() {
            fs.set_record(CONVERSATIONS, &id, b"")
                .map_err(|_| Problem::Unrecorded)?;
            Some(fs.clone())
        } else {
            None
        };
        Ok(Name {
            id,
            recorded,
            creating: false,
        })
    }
}

impl Name {
    pub(super) async fn create(
        &mut self,
        client: &Client,
        options: CreateSessionOptions,
    ) -> Call<Session> {
        self.creating = true;
        let result = client
            .create_session(options.with_session_id(self.id.as_str()))
            .await;
        self.creating = false;
        result.map_err(failure)
    }

    pub(super) async fn detach_and_delete(self, client: &Client) -> Call<()> {
        // Delete it even if the CLI won't let go of it first.
        let params = json!({"sessionId": self.id});
        let _ = timeout(END_TIMEOUT, client.call("session.detach", Some(params))).await;
        self.delete(client).await
    }

    async fn delete(self, client: &Client) -> Call<()> {
        // SDK 2.0.16's public delete_session also returns Ok for {"success":false}.
        let params = json!({"sessionId": self.id});
        let delete = client.call("session.delete", Some(params));
        match timeout(END_TIMEOUT, delete).await {
            Ok(Ok(reply)) if reply["success"] == true => {}
            // A timed-out creation could still arrive after "not found".
            Ok(Err(error))
                if !self.creating
                    && matches!(
                        error.kind(),
                        ErrorKind::Session(SessionErrorKind::NotFound(_))
                    ) => {}
            _ => return Err(Problem::Undeleted),
        }
        if let Some(fs) = self.recorded {
            forget(&fs, &self.id);
        }
        Ok(())
    }
}

fn forget(fs: &AkashFs, id: &str) {
    if fs.remove_record(CONVERSATIONS, id).is_err() {
        tracing::warn!("Could not remove a Copilot cleanup record");
    }
}

impl Agent {
    /// Call once before accepting requests. Never sweep a conversation started later.
    pub fn clean_up(&self) {
        let Ok(records) = self.fs.records(CONVERSATIONS) else {
            tracing::warn!("Could not read the list of Copilot conversations to delete");
            return;
        };
        if records.is_empty() {
            return;
        }
        let task = recover(self.kernel.clone(), self.fs.clone(), records);
        if self.providers.questions.spawn(task).is_err() {
            tracing::warn!("Copilot cleanup was interrupted by shutdown");
        }
    }
}

async fn recover(kernel: SharedKernel, fs: Arc<AkashFs>, mut records: Vec<(String, Vec<u8>)>) {
    records.retain(|(id, value)| {
        // The CLI also accepts a prefix. Only send the exact form we wrote.
        let valid =
            value.is_empty() && uuid::Uuid::try_parse(id).is_ok_and(|u| u.to_string() == *id);
        if !valid {
            tracing::warn!("Discarding a damaged Copilot cleanup record");
            forget(&fs, id);
        }
        valid
    });
    if records.is_empty() {
        return;
    }
    // A store brought into a container cannot tell us what happened on the desktop.
    let Ok(None) = fresh_home(kernel.as_ref()) else {
        tracing::warn!("Only the desktop Copilot program can delete these conversations");
        return;
    };
    let start = Runtime::start(None, kernel.workloads());
    let Ok(Ok(runtime)) = timeout(START_TIMEOUT, start).await else {
        tracing::warn!("Could not start Copilot to delete earlier conversations");
        return;
    };
    for (id, _) in records {
        let name = Name {
            id,
            recorded: Some(fs.clone()),
            creating: false,
        };
        if name.delete(&runtime.client).await.is_err() {
            tracing::warn!("Copilot did not confirm deletion; will retry on the next start");
        }
    }
}
