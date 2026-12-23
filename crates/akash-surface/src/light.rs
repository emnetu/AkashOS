//! Appearance, theme, and where the light is coming from.

use akash_proto::Appearance;
use leptos::prelude::*;

use crate::shell::{Shell, media_query};

/// Palette ids and what to call them. The colours are in `design/palette/build.py`.
#[allow(dead_code)]
pub const THEMES: [(&str, &str); 5] = [
    ("akasha", "Akasha"),
    ("tidal", "Tidal"),
    ("persimmon", "Persimmon"),
    ("lichen", "Lichen"),
    ("selenium", "Selenium"),
];

const DAY_MS: i64 = 86_400_000;

/// The theme and mode on the wall. Changes once their colours can be read.
#[derive(Clone, Copy)]
pub struct Dye(pub RwSignal<(String, bool)>);

impl Dye {
    pub fn expect() -> Self {
        expect_context()
    }
}

/// Keeps the root element in step with the settings and the hour.
pub fn follow(shell: Shell) {
    let system_dark = media_query("(prefers-color-scheme: dark)");
    let dark = Memo::new(move |_| match shell.settings.with(|s| s.appearance) {
        Appearance::Auto => system_dark.get(),
        Appearance::Light => false,
        Appearance::Dark => true,
    });

    let dye = Dye(RwSignal::new((String::new(), false)));
    provide_context(dye);
    let chosen = Memo::new(move |_| (shell.settings.with(|s| s.theme.clone()), dark.get()));
    Effect::new(move |_| {
        let (theme, dark) = chosen.get();
        let _ = root().set_attribute("data-mode", if dark { "dark" } else { "light" });
        let _ = root().set_attribute("data-theme", &theme);
        dye.0.set((theme, dark));
    });
    Effect::new(move |_| {
        let _ = root().set_attribute(
            "data-calm",
            if shell.motion.calm.get() {
                "true"
            } else {
                "false"
            },
        );
    });
    Effect::new(move |_| {
        let lean = lean(shell.now_ms.get(), shell.offset_min);
        let _ = root().style().set_property("--lean", &format!("{lean:.3}"));
    });
}

/// Which side the light falls from: -1 at sunrise on the left, 1 at sunset on the right.
/// After dark it stays where a lamp would be.
fn lean(now_ms: i64, offset_min: i32) -> f64 {
    let local = (now_ms + i64::from(offset_min) * 60_000).rem_euclid(DAY_MS);
    let hour = local as f64 / 3_600_000.0;
    if (6.0..20.0).contains(&hour) {
        (hour - 13.0) / 7.0
    } else {
        -0.55
    }
}

fn root() -> web_sys::HtmlElement {
    use wasm_bindgen::JsCast;
    document()
        .document_element()
        .expect("a document has a root element")
        .unchecked_into()
}

#[cfg(test)]
mod tests {
    use super::lean;

    const HOUR: i64 = 3_600_000;

    #[test]
    fn light_crosses_from_left_to_right() {
        assert!(lean(7 * HOUR, 0) < -0.8);
        assert_eq!(lean(13 * HOUR, 0), 0.0);
        assert!(lean(19 * HOUR, 0) > 0.8);
    }

    #[test]
    fn light_uses_local_time() {
        assert_eq!(lean(21 * HOUR, -480), 0.0);
    }
}
