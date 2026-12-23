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

use leptos::prelude::*;

fn main() {
    console_error_panic_hook::set_once();
    let lab = window()
        .location()
        .hash()
        .is_ok_and(|hash| hash.starts_with("#lab"));
    if lab {
        leptos::mount::mount_to_body(lab::Lab);
    } else {
        leptos::mount::mount_to_body(app::App);
    }
}
