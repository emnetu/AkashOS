use akash_cards::{
    Fault, MAX_REQUEST, MAX_TITLE, check_plan_about, check_view, cleaned, plain_text_about,
    typed_text, valid_item, variant,
};
use akash_proto::{
    Card, CardKind, DrillTarget, Item, Provenance, VIEW_VERSION, ViewPlan, ViewSpec,
};

use crate::{Agent, Result, gather::Selection};

impl Selection {
    /// A plan can only refer to the bounded snapshot selected for this request.
    /// Never look up an arbitrary id supplied by a model.
    pub fn resolve(
        &self,
        plan: ViewPlan,
        id: String,
        provenance: Provenance,
    ) -> std::result::Result<ViewSpec, Vec<Fault>> {
        let known: Vec<&Item> = self.hits.iter().map(|hit| &hit.item).collect();
        check_plan_about(&plan, &known)?;
        let mut view = ViewSpec {
            version: VIEW_VERSION,
            id,
            request: self.request.clone(),
            title: plan.title,
            summary: plan.summary,
            layout: plan.layout,
            cards: vec![],
            evidence: None,
            followups: plan.followups,
            words: None,
            provenance,
            created_ms: self.day.now,
        };
        for (i, card) in plan.cards.into_iter().enumerate() {
            let style = variant(card.kind, card.variant.as_deref(), card.items.len())
                .expect("check_plan_about resolved this variant and count");
            let mut items = vec![];
            for (j, key) in card.items.iter().enumerate() {
                let Some(hit) = self.hits.iter().find(|h| h.item.id == *key) else {
                    return Err(vec![Fault {
                        at: format!("cards[{i}].items[{j}]"),
                        problem: "Use only item ids in the request.".into(),
                    }]);
                };
                items.push(hit.item.clone());
            }
            view.cards.push(Card {
                id: format!("c{i}"),
                kind: card.kind,
                variant: style.id.into(),
                emphasis: card.emphasis,
                title: card.title,
                note: card.note,
                items,
                window_days: card.window_days,
                window_ended_days_ago: card.window_ended_days_ago,
                window_against: card.window_against,
                drill: card.drill,
            });
        }
        check_view(&view)?;
        Ok(view)
    }
}

impl Agent {
    /// Re-read every item in a pinned view. Don't keep old counts or generated
    /// claims about items that have since changed or disappeared. One item that can no
    /// longer be drawn is left out, and the card says so.
    pub fn refresh(&self, mut view: ViewSpec) -> Result<Option<ViewSpec>> {
        let mut changed = false;
        let mut cards = vec![];
        for mut card in view.cards {
            let mut current = vec![];
            let mut unfit = 0;
            for prior in &card.items {
                if let Some(item) = self.fs.get(&prior.id)?
                    && item.kind() == prior.kind()
                {
                    let item = cleaned(item);
                    if valid_item(&item) {
                        current.push(item);
                    } else {
                        unfit += 1;
                    }
                }
            }
            if current != card.items {
                changed = true;
                card.note = match unfit {
                    0 => None,
                    1 => Some("One more can't be shown.".into()),
                    n => Some(format!("{n} more can't be shown.")),
                };
                card.items = current;
                if card.items.is_empty() {
                    continue;
                }
                if variant(card.kind, Some(&card.variant), card.items.len()).is_none() {
                    let Some(style) = variant(card.kind, None, card.items.len()) else {
                        continue;
                    };
                    card.variant = style.id.into();
                }
                if let Some(DrillTarget::Item { id } | DrillTarget::Related { id }) = &card.drill
                    && !card.items.iter().any(|item| &item.id == id)
                {
                    card.drill = Some((&card.items[0].id).into());
                }
            }
            cards.push(card);
        }
        if changed {
            view.summary = None;
            view.words = None;
            cards.retain(|card| card.kind != CardKind::Answer);
        } else if let Some(words) = &view.words {
            // A sentence can also cite a match that wasn't drawn on any card.
            let shown = cards.iter().flat_map(|card| &card.items);
            for named in words.sentences.iter().flat_map(|sentence| &sentence.about) {
                let updated_ms = match shown.clone().find(|item| item.id == named.id) {
                    Some(item) => Some(item.updated_ms),
                    None => self.fs.get(&named.id)?.map(|item| item.updated_ms),
                };
                if updated_ms != Some(named.updated_ms) {
                    view.words = None;
                    break;
                }
            }
        }
        view.cards = cards;
        reworded(&mut view);
        Ok(check_view(&view).is_ok().then_some(view))
    }
}

/// Drops what was written beside the cards where it would not pass today, instead of taking
/// the whole view from the person who pinned it.
fn reworded(view: &mut ViewSpec) {
    let shown: Vec<Item> = view.cards.iter().flat_map(|c| c.items.clone()).collect();
    let plain = |text: &str, max: usize| plain_text_about(text, max, &shown);
    if !plain(&view.title, MAX_TITLE) {
        let named = shown.iter().map(|item| &item.title);
        let named = named.into_iter().find(|title| plain(title, MAX_TITLE));
        view.title = named.map_or_else(|| "Pinned".into(), Clone::clone);
    }
    if !typed_text(&view.request, MAX_REQUEST) {
        view.request.clone_from(&view.title);
    }
    view.summary = view.summary.take().filter(|text| plain(text, 280));
    view.followups.retain(|text| plain(text, 120));
    view.cards.retain_mut(|card| {
        let plain = |text: &str, max: usize| plain_text_about(text, max, &card.items);
        card.title = card.title.take().filter(|text| plain(text, MAX_TITLE));
        card.note = card.note.take().filter(|text| plain(text, 280));
        if matches!(&card.drill, Some(DrillTarget::Ask { request }) if !plain(request, MAX_REQUEST))
        {
            card.drill = None;
        }
        card.kind != CardKind::Answer || card.note.is_some()
    });
}
