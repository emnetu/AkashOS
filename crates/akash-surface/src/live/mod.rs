//! Everything that talks to the service.

use akash_proto::{Ask, Item, ItemAction, ItemId, Placement};

use crate::{motion::Rect, shell::Shell};

pub fn boot(_shell: Shell) {}

/// Sends a request and presents whatever comes back. Starts its own task.
pub fn ask(_shell: Shell, _ask: Ask, _from: Option<Rect>) {}

/// Asks again without the connected provider.
pub fn retry_local(_shell: Shell, _ask: Ask) {}

pub async fn save(_placement: &Placement) -> Result<(), String> {
    Ok(())
}

pub async fn forget(_id: &str) -> Result<(), String> {
    Ok(())
}

pub async fn act(_id: ItemId, _action: ItemAction) -> Result<Item, String> {
    Err("Not connected yet".into())
}
