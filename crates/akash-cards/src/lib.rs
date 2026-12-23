//! The card library and the rules every generated view must pass.
//!
//! Runs in two places: in the service, on what an agent wrote, and again in the
//! surface, on what arrived. Must stay free of I/O so it compiles to WebAssembly.

use akash_proto::{CardKind, ItemKind, ViewPlan, ViewSpec};

pub struct CardDef {
    pub kind: CardKind,
    pub name: &'static str,
    /// What the card is good at showing, in words an agent can search.
    pub purpose: &'static str,
    pub tags: &'static [&'static str],
    pub accepts: Accepts,
    pub variants: &'static [Variant],
    /// What opening the card, or a row in it, leads to.
    pub drill: &'static str,
}

pub struct Accepts {
    pub kinds: &'static [ItemKind],
    pub min: usize,
    pub max: usize,
}

pub struct Variant {
    pub id: &'static str,
    pub purpose: &'static str,
    pub accepts: Accepts,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    /// Where the problem is, such as `cards[2].variant`.
    pub at: String,
    pub problem: String,
}

pub fn library() -> &'static [CardDef] {
    &[]
}

/// Fuzzy search over tags, names and purposes, best first.
pub fn search(_request: &str) -> Vec<(&'static CardDef, f32)> {
    Vec::new()
}

/// Checks what an agent wrote, before any item is read.
pub fn check_plan(_plan: &ViewPlan) -> Result<(), Vec<Fault>> {
    Ok(())
}

/// Checks a finished view, including that each item suits its card.
pub fn check_view(_view: &ViewSpec) -> Result<(), Vec<Fault>> {
    Ok(())
}
