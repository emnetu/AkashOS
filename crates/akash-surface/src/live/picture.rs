//! Pictures. The service shows them only to a window it let in, and an `<img>` can't say that
//! it belongs to one. So a picture is fetched like everything else and shown from memory.

use std::{cell::RefCell, collections::VecDeque, sync::Arc};

use akash_proto::PictureOf;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::Url;

use super::{http, preview};

/// How many stay at hand after nobody shows them any more, so that going back to an answer or
/// to what agents made shows its pictures at once.
const MOST: usize = 120;

/// An address that only this window knows. It ends with the last one who shows the picture.
#[derive(Debug, PartialEq)]
pub struct Address(String);

impl Drop for Address {
    fn drop(&mut self) {
        let _ = Url::revoke_object_url(&self.0);
    }
}

/// How far a picture is.
#[derive(Debug, Clone, PartialEq)]
pub enum Picture {
    Coming,
    There(Arc<Address>),
    Lost,
}

impl Picture {
    /// What an `<img>` takes as its source.
    pub fn source(&self) -> Option<String> {
        match self {
            Self::There(address) => Some(address.0.clone()),
            Self::Coming | Self::Lost => None,
        }
    }
}

/// What the service is asked for.
#[derive(Clone, PartialEq)]
enum Asked {
    Path(String),
    Made(PictureOf),
}

type Kept = VecDeque<(Asked, ArcRwSignal<Picture>)>;

thread_local! {
    static KEPT: RefCell<Kept> = const { RefCell::new(VecDeque::new()) };
}

/// The picture at a path of the service. Everybody who shows the same one shares it.
pub fn picture(path: &str) -> ArcReadSignal<Picture> {
    shared(Asked::Path(path.to_owned()))
}

/// The picture of something an agent made.
pub fn made(of: PictureOf) -> ArcReadSignal<Picture> {
    shared(Asked::Made(of))
}

fn shared(asked: Asked) -> ArcReadSignal<Picture> {
    let known = KEPT.with_borrow_mut(|kept| {
        let at = kept.iter().position(|(one, _)| *one == asked)?;
        let known = kept.remove(at)?;
        let picture = known.1.read_only();
        kept.push_back(known);
        Some(picture)
    });
    if let Some(known) = known {
        return known;
    }
    let picture = ArcRwSignal::new(Picture::Coming);
    let shown = picture.read_only();
    KEPT.with_borrow_mut(|kept| {
        if kept.len() == MOST {
            kept.pop_front();
        }
        kept.push_back((asked.clone(), picture.clone()));
    });
    spawn_local(async move {
        if let Some(address) = fetched(&asked).await {
            picture.set(Picture::There(Arc::new(address)));
        } else {
            // Whoever wants it next tries again.
            KEPT.with_borrow_mut(|kept| kept.retain(|(one, _)| *one != asked));
            picture.set(Picture::Lost);
        }
    });
    shown
}

async fn fetched(asked: &Asked) -> Option<Address> {
    if preview() {
        return None;
    }
    let blob = match asked {
        Asked::Path(path) => http::image(path).await,
        Asked::Made(of) => http::image_of("/api/run/picture", of).await,
    };
    Url::create_object_url_with_blob(&blob.ok()?)
        .ok()
        .map(Address)
}
