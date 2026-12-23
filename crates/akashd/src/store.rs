//! The person's settings and what they pinned, kept as private records.

use akash_fs::Result;
use akash_proto::{Placement, PlacementContent, ProviderId, Settings};
use axum::http::StatusCode;
use serde::de::DeserializeOwned;

use crate::{
    Services,
    reply::{Fault, Reply},
};

const SETTINGS: &str = "settings";
const PERSON: &str = "person";
const CANVAS: &str = "canvas";

impl Services {
    pub fn settings(&self) -> Result<Settings> {
        Ok(self
            .fs
            .record(SETTINGS, PERSON)?
            .and_then(|bytes| readable(SETTINGS, &bytes))
            .unwrap_or_default())
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        self.fs
            .set_record(SETTINGS, PERSON, &serde_json::to_vec(settings)?)
    }

    /// Requests stop going to a provider the person disconnected.
    pub fn forget_provider(&self, id: ProviderId) -> Result<()> {
        let _alone = self.alone();
        let mut settings = self.settings()?;
        if settings.provider == Some(id) {
            settings.provider = None;
            self.save_settings(&settings)?;
        }
        Ok(())
    }

    /// What is pinned, back to front, showing its items as they are now. A view that
    /// can't be shown today is left out but stays stored: reading never unpins.
    pub fn canvas(&self) -> Result<Vec<Placement>> {
        let mut canvas: Vec<Placement> = self
            .fs
            .records(CANVAS)?
            .iter()
            .filter_map(|(_, bytes)| readable(CANVAS, bytes))
            .collect();
        canvas.retain_mut(|placement: &mut Placement| {
            let PlacementContent::View { view } = &mut placement.content else {
                return true;
            };
            match self.agent.refresh(view.clone()) {
                Ok(Some(refreshed)) => {
                    *view = refreshed;
                    true
                }
                Ok(None) => false,
                Err(_) => {
                    tracing::warn!("a pinned view could not be refreshed, showing it as saved");
                    true
                }
            }
        });
        canvas.sort_by(|a, b| (a.z, &a.id).cmp(&(b.z, &b.id)));
        Ok(canvas)
    }

    pub fn pin(&self, placement: &Placement) -> Reply<()> {
        // Said now, because a view that can't be shown would silently be missing later, and
        // would take the place of the one pinned here before.
        let valid = match &placement.content {
            PlacementContent::View { view } => {
                !matches!(self.agent.refresh(view.clone()), Ok(None))
            }
            PlacementContent::Live { height, .. } => *height > 0.0 && placement.width > 0.0,
        };
        if !valid {
            return Err(Fault::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "This view can't be pinned.",
            ));
        }
        let bytes = serde_json::to_vec(placement).map_err(akash_fs::FsError::from)?;
        Ok(self.fs.set_record(CANVAS, &placement.id, &bytes)?)
    }

    pub fn unpin(&self, id: &str) -> Result<()> {
        self.fs.remove_record(CANVAS, id).map(drop)
    }
}

/// One damaged record must not keep the rest from the person.
pub fn readable<T: DeserializeOwned>(space: &str, bytes: &[u8]) -> Option<T> {
    serde_json::from_slice(bytes)
        .inspect_err(|_| tracing::warn!(space, "skipped a record that could not be read"))
        .ok()
}
