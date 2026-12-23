use akash_cards::{Fault, check_plan, check_view, variant};
use akash_proto::{Card, CardKind, DrillTarget, Provenance, VIEW_VERSION, ViewPlan, ViewSpec};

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
        check_plan(&plan)?;
        let mut view = ViewSpec {
            version: VIEW_VERSION,
            id,
            request: self.request.clone(),
            title: plan.title,
            summary: plan.summary,
            layout: plan.layout,
            cards: vec![],
            followups: plan.followups,
            provenance,
            created_ms: self.day.now,
        };
        for (i, card) in plan.cards.into_iter().enumerate() {
            let style = variant(card.kind, card.variant.as_deref(), card.items.len())
                .expect("check_plan resolved this variant and count");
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
                drill: card.drill,
            });
        }
        check_view(&view)?;
        Ok(view)
    }
}

impl Agent {
    /// Re-read every item in a pinned view. Don't keep old counts or generated
    /// claims about items that have since changed or disappeared.
    pub fn refresh(&self, mut view: ViewSpec) -> Result<Option<ViewSpec>> {
        if check_view(&view).is_err() {
            return Ok(None);
        }
        let mut changed = false;
        let mut cards = vec![];
        for mut card in view.cards {
            let mut current = vec![];
            for prior in &card.items {
                if let Some(item) = self.fs.get(&prior.id)?
                    && item.kind() == prior.kind()
                {
                    current.push(item);
                }
            }
            if current != card.items {
                changed = true;
                card.note = None;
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
            cards.retain(|card| card.kind != CardKind::Answer);
        }
        view.cards = cards;
        Ok(check_view(&view).is_ok().then_some(view))
    }
}
