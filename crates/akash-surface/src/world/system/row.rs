//! One setting on the page: a sentence to read, or, once it is open, one to change.

use akash_proto::{Setting, SettingName, Settings};
use leptos::prelude::*;

use super::{
    connect,
    sentences::{self, choices, is_number, step},
    settings::Page,
};

pub fn draw(page: Page, name: SettingName) -> impl IntoView {
    let settings = page.world.shell.settings;
    let now = Memo::new(move |_| settings.with(|settings| settings.get(name)));
    let is_open = Memo::new(move |_| page.at.get() == name);
    let (before, after) = name.around();
    let value = move || match (is_open.get(), is_number(name)) {
        (false, _) => closed(now).into_any(),
        (true, true) => number(page, name, now).into_any(),
        (true, false) => all_choices(page, name, now).into_any(),
    };
    let go = move |_| {
        if !is_open.get_untracked() {
            page.go(name);
        }
    };
    view! {
        <div
            class="w-system-row"
            data-setting=name_of(name)
            aria-current=move || is_open.get().then_some("true")
            on:click=go
            on:keydown=move |event| page.press(name, &event)
        >
            <div class="w-system-sentence">
                {words(before)} {value} {words(after)}
                {move || {
                    is_open
                        .get()
                        .then(|| view! { <kbd class="w-system-key">"\u{2190} \u{2192}"</kbd> })
                }}
            </div>
            {move || is_open.get().then(|| beside(page, name, now))}
        </div>
    }
}

fn words(text: &'static str) -> Option<impl IntoView> {
    (!text.is_empty()).then(|| view! { <span>{text}</span> })
}

/// What a test or a script finds it by.
fn name_of(name: SettingName) -> &'static str {
    match name {
        SettingName::Appearance => "appearance",
        SettingName::Theme => "theme",
        SettingName::Motion => "motion",
        SettingName::Provider => "provider",
        SettingName::TextSize => "text_size",
        SettingName::CodeSize => "code_size",
        SettingName::WrapLines => "wrap_lines",
    }
}

/// Pressing it opens the sentence, like pressing anywhere else on it.
fn closed(now: Memo<Setting>) -> impl IntoView {
    view! {
        <button class="link" aria-label=move || now.with(|now| now.sentence(""))>
            {move || now.with(Setting::value)}
        </button>
    }
}

fn all_choices(page: Page, name: SettingName, now: Memo<Setting>) -> impl IntoView {
    let choice = move |to: Setting| {
        let value = to.value();
        let mine = to.clone();
        let is_chosen = Memo::new(move |_| now.with(|now| *now == mine));
        view! {
            <button
                role="radio"
                aria-checked=move || is_chosen.get().to_string()
                tabindex=move || if is_chosen.get() { "0" } else { "-1" }
                data-first=move || is_chosen.get()
                on:click=move |_| page.change(to.clone())
            >
                {value}
            </button>
        }
    };
    view! {
        <div
            class="select w-system-choices"
            role="radiogroup"
            aria-label=move || now.with(|now| now.sentence(""))
        >
            {choices(name).into_iter().map(choice).collect_view()}
        </div>
    }
}

fn number(page: Page, name: SettingName, now: Memo<Setting>) -> impl IntoView {
    let by = move |by: isize, label: &'static str, sign: &'static str| {
        let to = move || now.with(|now| step(now, by));
        view! {
            <button
                class="secondary"
                tabindex="-1"
                aria-label=label
                aria-disabled=move || (to() == now.get()).to_string()
                on:click=move |_| page.change(untrack(to))
            >
                {sign}
            </button>
        }
    };
    let ends = choices(name);
    let end = |choice: Option<&Setting>| choice.map(Setting::value);
    let value = move || match page.digit.get() {
        Some(digit) => format!("{digit}\u{2026}"),
        None => now.with(Setting::value),
    };
    view! {
        <span class="w-system-number">
            {by(-1, "Smaller", "\u{2212}")}
            <output
                role="spinbutton"
                tabindex="0"
                data-first
                aria-label=name.around().0.trim_end_matches(" is")
                aria-valuemin=end(ends.first())
                aria-valuemax=end(ends.last())
                aria-valuenow=move || now.with(Setting::value)
            >
                {value}
            </output> {by(1, "Larger", "+")}
        </span>
    }
}

/// What else there is to say about it: that it isn't saved, that it can't do what it says,
/// and what it was when AkashOS came.
fn beside(page: Page, name: SettingName, now: Memo<Setting>) -> impl IntoView {
    let first = Settings::default().get(name);
    let unsaved = move || {
        page.saving.is_unsaved(name).then(|| {
            view! {
                <p class="w-system-beside">
                    "Not saved yet. "
                    <button class="link" on:click=move |_| page.change_and_go(now.get_untracked())>
                        "Try again"
                    </button>
                </p>
            }
        })
    };
    let silent = move || {
        let Setting::Provider(id) = now.get() else {
            return None;
        };
        let why = page
            .world
            .shell
            .providers
            .with(|providers| sentences::silent(id, providers))?;
        Some(view! { <p class="w-system-beside">{why}</p> })
    };
    let came_as = move || {
        let settings = page.world.shell.settings;
        let changed = settings.with(|settings| sentences::is_changed(name, settings));
        let first = first.clone();
        (changed && name.recorded().is_some()).then(|| {
            let value = first.value();
            let text = match is_number(name) {
                true => view! {
                    <button class="link" on:click=move |_| page.change_and_go(first.clone())>
                        {format!("Back to {value}, as AkashOS came")}
                    </button>
                }
                .into_any(),
                false => format!("AkashOS came as \u{201c}{value}\u{201d}.").into_any(),
            };
            view! { <p class="w-system-beside">{text}</p> }
        })
    };
    view! {
        {unsaved}
        {silent}
        {(name == SettingName::Provider).then(|| connect::ways(page.world))}
        {came_as}
    }
}
