//! Tells when an element changes its size.

use akash_space::Size;
use leptos::{html, prelude::*};
use wasm_bindgen::{JsCast, prelude::Closure};
use web_sys::{HtmlElement, ResizeObserver};

/// Calls `changed` with the size of `node` in its own pixels, whatever the zoom: once
/// when it is there, and after every change.
pub fn size(node: NodeRef<html::Div>, changed: impl Fn(Size) + 'static) {
    let watch = StoredValue::new_local(None);
    let changed = StoredValue::new_local(changed);
    Effect::new(move |_| {
        let Some(node) = node.get() else { return };
        let node: HtmlElement = node.into();
        let watched = node.clone();
        let resized = Closure::<dyn FnMut()>::new(move || {
            let size = Size {
                w: f64::from(watched.offset_width()),
                h: f64::from(watched.offset_height()),
            };
            changed.with_value(|changed| changed(size));
        });
        match ResizeObserver::new(resized.as_ref().unchecked_ref()) {
            Ok(observer) => {
                observer.observe(&node);
                watch.set_value(Some((observer, resized)));
            }
            Err(_) => leptos::logging::warn!("This browser can't tell when something grows"),
        }
    });
    on_cleanup(move || {
        if let Some((observer, _)) = watch.try_update_value(Option::take).flatten() {
            observer.disconnect();
        }
    });
}
