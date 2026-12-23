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

use leptos::prelude::*;

fn main() {
    console_error_panic_hook::set_once();
    match window().location().hash().as_deref() {
        Ok("#lab/web") => leptos::mount::mount_to_body(web::Lab),
        Ok(hash) if hash.starts_with("#lab") => leptos::mount::mount_to_body(lab::Lab),
        _ => leptos::mount::mount_to_body(app::App),
    }
}
