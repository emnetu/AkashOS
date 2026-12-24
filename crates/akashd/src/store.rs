//! The person's settings and what they pinned.

use akash_fs::Result;
use akash_proto::{Actor, Placement, PlacementContent, ProviderId, Settings};
use axum::http::StatusCode;
use serde::de::DeserializeOwned;

use crate::{
    Services, answers,
    reply::{Fault, Reply},
};

impl Services {
    pub fn settings(&self) -> Result<Settings> {
        self.fs.settings()
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        self.fs.by(Actor::Person).save_settings(settings)?;
        self.agent.warm(settings.provider);
        Ok(())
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
        let mut canvas = self.fs.pins()?;
        canvas.retain_mut(|placement| self.refresh(placement));
        canvas.sort_by(|a, b| (a.z, &a.id).cmp(&(b.z, &b.id)));
        Ok(canvas)
    }

    /// Gives a pinned view its items as they are now. `false` if it can't be shown today.
    pub fn refresh(&self, placement: &mut Placement) -> bool {
        let PlacementContent::View { view } = &mut placement.content else {
            return true;
        };
        if view.evidence.is_some() {
            return answers::renew(self, view);
        }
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
    }

    pub fn pin(&self, placement: &Placement) -> Reply<()> {
        // Said now, because a view that can't be shown would silently be missing later, and
        // would take the place of the one pinned here before.
        let valid = match &placement.content {
            PlacementContent::View { view } if view.evidence.is_some() => {
                akash_cards::check_view(view).is_ok()
            }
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
        Ok(self.fs.by(Actor::Person).pin(placement)?)
    }

    pub fn unpin(&self, id: &str) -> Result<()> {
        self.fs.by(Actor::Person).unpin(id)
    }
}

/// One damaged record must not keep the rest from the person.
pub fn readable<T: DeserializeOwned>(space: &str, bytes: &[u8]) -> Option<T> {
    serde_json::from_slice(bytes)
        .inspect_err(|_| tracing::warn!(space, "skipped a record that could not be read"))
        .ok()
}
