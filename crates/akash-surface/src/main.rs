use akash_proto::Boot;
use gloo_net::http::Request;
use leptos::prelude::*;

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(Surface);
}

#[component]
fn Surface() -> impl IntoView {
    let boot = LocalResource::new(async || {
        Request::get("/api/boot")
            .send()
            .await
            .ok()?
            .json::<Boot>()
            .await
            .ok()
    });
    view! {
        <main data-ready=move || boot.get().flatten().is_some().to_string()></main>
    }
}
