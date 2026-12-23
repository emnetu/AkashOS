//! What comes of a question that a memory answers. It is no view, so nothing of it can be
//! kept in the world.

use akash_proto::Notice;
use leptos::prelude::*;

use super::{
    Body,
    said::size,
    waiting::{Asked, Nothing},
};
use crate::canvas::cards::format::typeset;

/// How the service marks what nobody has confirmed yet.
const GUESS: &str = "My guess: ";

/// The fact is the answer, in the words of whoever wanted it remembered. `from` leads to the
/// memories it was in. Without it AkashOS asks back, or says why it can't tell.
#[component]
pub fn Recalled(body: Body, notice: Notice, from: Option<AnyView>) -> impl IntoView {
    let Some(from) = from else {
        let notice = Notice {
            title: typeset(&notice.detail),
            detail: String::new(),
            ..notice
        };
        return view! { <Nothing body notice /> }.into_any();
    };
    let (own, theirs) = apart(&notice.detail);
    view! {
        <section class="w-answer-view">
            <header class="w-answer-head" data-testid="notice" data-reason="memory">
                <Asked body />
                <h1 data-size=size(theirs)>
                    {own.to_owned()} <q dir="auto">{theirs.to_owned()}</q>
                </h1>
            </header>
            <footer class="w-answer-foot line">{from}</footer>
        </section>
    }
    .into_any()
}

/// What AkashOS says about a memory, and what the memory says.
fn apart(says: &str) -> (&str, &str) {
    match says.strip_prefix(GUESS) {
        Some(theirs) => (GUESS, theirs),
        None => ("", says),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_persons_own_words_are_quoted() {
        let fact = "my trains leave from platform 4";
        assert_eq!(apart(fact), ("", fact));
        assert_eq!(apart(&format!("{GUESS}{fact}")), (GUESS, fact));
    }
}
