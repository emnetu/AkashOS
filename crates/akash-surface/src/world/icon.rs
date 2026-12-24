//! The signs of the design. They have no words of their own, so they never stand alone.

use leptos::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    All,
    Back,
    Check,
    Clock,
    Compose,
    Cross,
    File,
    Flag,
    Folder,
    Mail,
    Pause,
    Pin,
    Play,
    Pull,
    Return,
    Right,
    Ring,
    Rotate,
    Search,
    Team,
    Terminal,
    Tune,
    World,
}

#[component]
pub fn Sign(icon: Icon) -> impl IntoView {
    let drawn = match icon {
        Icon::All => {
            r#"<rect x="2" y="3" width="8" height="8" rx="2.5"/><rect x="14" y="3" width="7.5" height="5.5" rx="2.25"/><rect x="2" y="15" width="8" height="6" rx="2.3"/><rect x="14" y="12.5" width="7.5" height="8.5" rx="2.5"/>"#
        }
        Icon::Back => r#"<path d="M20 12H4l6.5-6.5M4 12l6.5 6.5"/>"#,
        Icon::Check => r#"<path d="m4 12 5 5 11-11" stroke-width="2"/>"#,
        Icon::Clock => r#"<circle cx="12" cy="12" r="9.4"/><path d="M12 6v6l4 2"/>"#,
        Icon::Compose => r#"<path d="m4 16 12-12c2.5-2.5 6.5 1.5 4 4L8 20l-5 1Zm10-10 4 4"/>"#,
        Icon::Cross => r#"<path d="M6 6l12 12M18 6 6 18"/>"#,
        Icon::File => {
            r#"<path d="M5 4q0-1.5 1.5-1.5H14l5 5v12q0 2-2 2H7q-2 0-2-2Zm9-1v5h5M9 12h6m-6 4h4"/>"#
        }
        Icon::Flag => {
            r#"<path d="M5 21V4"/><path fill="currentColor" d="M5 4c5.8-4 10 3.5 15.7-.2l-1.4 9.4C13.5 16.7 10 10.1 5 13.7Z"/>"#
        }
        Icon::Folder => {
            r#"<path d="M2 7q0-2.5 2.5-2.5H9l3 3h7.5Q22 7.5 22 10v7q0 2.5-2.5 2.5h-15Q2 19.5 2 17Z"/><path d="M2 11h20"/>"#
        }
        Icon::Mail => {
            r#"<rect x="2" y="4.5" width="20" height="15" rx="3.5"/><path d="m3 6 8 6.3q1 .8 2 0L21 6"/>"#
        }
        Icon::Pause => r#"<path d="M7 4v16M17 4v16" stroke-width="3.2"/>"#,
        Icon::Pin => r#"<path d="m8 8 6.5-4.5L14 2l8 8-1.5-.5L16 16l.4 3L5 7.6ZM10.5 13.5 3 21"/>"#,
        Icon::Play => {
            r#"<path fill="currentColor" stroke-width="1" d="M6.5 4.6q0-1.9 1.7-.9L20 11q1.4 1 0 2L8.2 20.3q-1.7 1-1.7-.9Z"/>"#
        }
        Icon::Pull => {
            r#"<circle cx="5" cy="5" r="2.5"/><circle cx="5" cy="18.5" r="2.5"/><circle cx="19" cy="18.5" r="2.5"/><path d="M5 7.5V16m14 0V9q0-4-4-4h-4m3-3-3 3 3 3"/>"#
        }
        Icon::Return => r#"<path d="M21 5v6q0 4-4 4H4m5.5-5.5L4 15l5.5 5.5"/>"#,
        Icon::Right => r#"<path d="m9 5 7 7-7 7"/>"#,
        Icon::Ring => r#"<path d="M20.2 9.2A8.7 8.7 0 1 1 14.8 3.8"/>"#,
        Icon::Rotate => r#"<path d="M3 5v6h6m-6 0a9 9 0 1 1 2 7"/>"#,
        Icon::Search => r#"<circle cx="10" cy="10" r="7.25"/><path d="m15.5 15.5 6 6"/>"#,
        Icon::Team => {
            r#"<circle cx="12" cy="6" r="3"/><circle cx="5" cy="17.5" r="3"/><circle cx="19" cy="17.5" r="3"/><path d="m10.4 8.7-3.8 6.1m10.8 0-3.8-6.1M8 17.5h8"/>"#
        }
        Icon::Terminal => r#"<path d="m3 5 7 7-7 7m10 0h8"/>"#,
        Icon::Tune => {
            r#"<circle cx="8" cy="7" r="3"/><circle cx="16" cy="17" r="3"/><path d="M2 7h3m6 0h11M2 17h11m6 0h3"/>"#
        }
        Icon::World => {
            r#"<circle cx="12" cy="12" r="9.5"/><ellipse cx="12" cy="12" rx="4.5" ry="9.5"/><path d="M3 12h18"/>"#
        }
    };
    view! { <svg viewBox="0 0 24 24" aria-hidden="true" inner_html=drawn></svg> }
}
