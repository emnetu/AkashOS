mod app;
mod canvas;
mod field;
mod lab;
mod launcher;
mod light;
mod live;
mod motion;
mod onboarding;
mod shell;
mod swarm;
mod web;
// Parts of it wait for the stream, for the answers and for the areas.
#[allow(dead_code)]
mod world;

use leptos::prelude::*;

fn main() {
    console_error_panic_hook::set_once();
    match window().location().hash().as_deref() {
        Ok("#lab/web") => leptos::mount::mount_to_body(web::Lab),
        Ok(hash) if hash.starts_with("#lab") => leptos::mount::mount_to_body(lab::Lab),
        Ok(hash) if hash.starts_with("#next") => {
            let sample = hash.starts_with("#next/fixture");
            leptos::mount::mount_to_body(move || view! { <world::Next sample /> });
        }
        _ => leptos::mount::mount_to_body(app::App),
    }
    world::reload_when_chosen();
}
