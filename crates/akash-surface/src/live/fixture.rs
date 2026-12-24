//! A small, in-memory performance of the sample world. `?fixture=welcome`
//! includes the first run; `?fixture` starts on the empty wall.

use std::cell::RefCell;

use akash_proto::*;
use gloo_net::http::Request;
use leptos::prelude::window;
use wasm_bindgen_futures::JsFuture;
use web_sys::{AbortSignal, UrlSearchParams};

use super::stream::{Answer, Heard, Stream};
use crate::lab::NOW;

const REPLIES: &str = "What needs a reply?";
const TODAY: &str = "What's on today?";
const DECK: &str = "Find my Tokyo deck";

thread_local! {
    static WORLD: RefCell<Option<World>> = RefCell::new(
        window().location().search().ok()
            .and_then(|s| UrlSearchParams::new_with_str(&s).ok())
            .and_then(|p| p.get("fixture"))
            .map(|mode| World::new(mode == "welcome"))
    );
}

pub(super) fn with<T>(f: impl FnOnce(&mut World) -> T) -> Option<T> {
    WORLD.with_borrow_mut(|world| world.as_mut().map(f))
}

pub(super) async fn boot() -> Result<Boot, String> {
    let items: Vec<Item> = super::http::json(Request::get("/lab/world.json").build()).await?;
    if items.is_empty() {
        return Err("The preview studio is empty. Rebuild the sample world.".into());
    }
    with(|world| world.boot(items)).ok_or_else(|| "The preview is unavailable.".into())
}

pub(super) async fn ask(
    request: &AskRequest,
    signal: &AbortSignal,
    heard: &mut impl FnMut(Heard),
) -> Result<Answer, String> {
    let mut stream = Stream::default();
    for (next, ms) in [
        (Stage::Listening, 52),
        (Stage::Gathering, 148),
        (Stage::Composing, 190),
        (Stage::Checking, 45),
    ] {
        stream.event(AgentEvent::Thinking { stage: next }, heard)?;
        let tick = js_sys::Promise::new(&mut |resolve, reject| {
            if let Err(error) =
                window().set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms)
            {
                let _ = reject.call1(&wasm_bindgen::JsValue::UNDEFINED, &error);
            }
        });
        JsFuture::from(tick)
            .await
            .map_err(|_| "Preview playback stopped.")?;
        if signal.aborted() {
            return Err("Preview cancelled.".into());
        }
    }
    let event = with(|world| world.answer(&request.ask)).ok_or("The preview is unavailable.")?;
    stream.event(event, heard)?;
    stream.event(
        AgentEvent::Done {
            memory: None,
            timing: Timing {
                gather_ms: 148.0,
                compose_ms: 190.0,
                check_ms: 45.0,
                total_ms: 435.0,
                ..Timing::default()
            },
        },
        heard,
    )?;
    stream.finish(Ok(()), heard)
}

pub(super) struct World {
    pub settings: Settings,
    pins: Vec<Placement>,
    items: Vec<Item>,
    serial: u32,
}

impl World {
    fn new(welcome: bool) -> Self {
        Self {
            settings: Settings {
                onboarded: !welcome,
                ..Settings::default()
            },
            pins: Vec::new(),
            items: Vec::new(),
            serial: 0,
        }
    }

    fn boot(&mut self, items: Vec<Item>) -> Boot {
        self.items = items;
        for item in &mut self.items {
            item.sample = true;
        }
        Boot {
            settings: self.settings.clone(),
            providers: [
                (ProviderId::Claude, "Claude", vec![ConnectMethod::ApiKey]),
                (
                    ProviderId::Gpt,
                    "ChatGPT",
                    vec![ConnectMethod::SignIn, ConnectMethod::ApiKey],
                ),
                (
                    ProviderId::Copilot,
                    "GitHub Copilot",
                    vec![ConnectMethod::SignIn],
                ),
            ]
            .into_iter()
            .map(|(id, label, methods)| ProviderStatus {
                id,
                label: label.into(),
                maker: "Preview only".into(),
                methods,
                state: ProviderState::Disconnected,
            })
            .collect(),
            canvas: self.pins.clone(),
            live: Default::default(),
            now_ms: NOW,
            vessel: "Preview".into(),
        }
    }

    pub fn save(&mut self, placement: &Placement) -> Result<(), String> {
        if let PlacementContent::View { view } = &placement.content {
            akash_cards::check_view(view).map_err(|_| "This sketch can't be pinned.")?;
        }
        self.pins.retain(|p| p.id != placement.id);
        self.pins.push(placement.clone());
        Ok(())
    }

    pub fn forget(&mut self, id: &str) -> Result<(), String> {
        let index = self
            .pins
            .iter()
            .position(|p| p.id == id)
            .ok_or("This pin is no longer here.")?;
        self.pins.remove(index);
        Ok(())
    }

    pub fn act(&mut self, id: &ItemId, action: ItemAction) -> Result<Acted, String> {
        let item = self
            .items
            .iter_mut()
            .find(|i| &i.id == id)
            .ok_or("The item is no longer here.")?;
        match (&mut item.body, action) {
            (ItemBody::Todo(task), ItemAction::SetDone { done }) => task.done = done,
            (ItemBody::Email(mail), ItemAction::SetRead { read }) => mail.unread = !read,
            _ => return Err("This action doesn't apply to that item.".into()),
        }
        Ok(Acted {
            item: item.clone(),
            change: None,
        })
    }

    fn select(&self, request: &str) -> (&'static str, Vec<Item>) {
        let query = request.to_lowercase();
        let has = |parts: &[&str]| parts.iter().any(|s| query.contains(s));
        let pick = |ids: &[&str]| {
            ids.iter()
                .filter_map(|&id| self.items.iter().find(|i| i.id.as_str() == id).cloned())
                .collect()
        };
        if has(&["repl", "respond", "answer", "important", "need"]) {
            let items = self
                .items
                .iter()
                .filter(|i| matches!(&i.body, ItemBody::Email(m) if m.needs_reply))
                .cloned()
                .collect();
            ("Three emails need a reply", items)
        } else if has(&["theo", "hinge", "brass"]) {
            (
                "The late hinges",
                pick(&[
                    "email-brass-delay",
                    "email-freight-quote",
                    "email-hinge-samples",
                ]),
            )
        } else if has(&["mail", "inbox", "message"]) {
            let items = self
                .items
                .iter()
                .filter(
                    |i| matches!(&i.body, ItemBody::Email(m) if m.importance == Importance::High),
                )
                .cloned()
                .collect();
            ("Four messages that matter", items)
        } else if has(&["deck", "slides", "presentation"]) {
            ("Moth, Tokyo launch", pick(&["file-tokyo-deck"]))
        } else if has(&["photo", "image", "picture"]) {
            (
                "Moth, final shots",
                self.items
                    .iter()
                    .filter(|i| i.id.as_str().starts_with("media-moth-"))
                    .cloned()
                    .collect(),
            )
        } else if has(&["talk", "speech"]) {
            ("Opening words", pick(&["note-launch-talk"]))
        } else if has(&[
            "today", "day", "tokyo", "moth", "launch", "brief", "schedule", "task", "todo",
        ]) {
            (
                "Noor at ten, Theo at half past two",
                pick(&[
                    "event-noor-checkin",
                    "event-theo-call",
                    "todo-headcount",
                    "todo-press-images",
                    "todo-call-dad",
                ]),
            )
        } else {
            let items = self.items.iter().filter(|i| {
                i.title.to_lowercase().contains(&query) ||
                    matches!(&i.body, ItemBody::Email(m) if m.from.name.to_lowercase().contains(&query))
            }).take(8).cloned().collect();
            ("In the studio", items)
        }
    }

    pub fn glance(&self, request: &GlanceRequest) -> Glance {
        let (title, items) = self.select(request.query.trim());
        let (headline, detail) = match items.first() {
            Some(Item {
                body: ItemBody::Email(mail),
                ..
            }) => (
                Some(mail.gist.clone()),
                (items.len() > 1).then(|| title.into()),
            ),
            Some(Item {
                body: ItemBody::File(file),
                ..
            }) => (Some(items[0].title.clone()), Some(file.summary.clone())),
            Some(item) if items.len() == 1 => (Some(item.title.clone()), None),
            Some(_) => (Some(title.into()), None),
            None => (None, None),
        };
        Glance {
            seq: request.seq,
            offers: vec![],
            headline,
            detail,
            hits: items
                .into_iter()
                .map(|item| Hit {
                    item,
                    score: 1.0,
                    why: None,
                })
                .collect(),
            suggestions: [REPLIES, TODAY, DECK].map(String::from).to_vec(),
            took_us: 0,
        }
    }

    fn answer(&mut self, ask: &Ask) -> AgentEvent {
        let (request, title, items) = match ask {
            Ask::Request { request }
            | Ask::Drill {
                target: DrillTarget::Ask { request },
            } => {
                let (title, items) = self.select(request);
                (request.clone(), title.to_owned(), items)
            }
            Ask::Drill {
                target: DrillTarget::Item { id },
            } => {
                let Some(item) = self.items.iter().find(|i| &i.id == id) else {
                    return nothing();
                };
                (item.title.clone(), item.title.clone(), vec![item.clone()])
            }
            Ask::Drill {
                target: DrillTarget::Related { id },
            } => {
                let Some(item) = self.items.iter().find(|i| &i.id == id) else {
                    return nothing();
                };
                let linked = self
                    .items
                    .iter()
                    .filter(|other| {
                        item.links.iter().any(|link| link.to == other.id)
                            || other.links.iter().any(|link| &link.to == id)
                    })
                    .cloned()
                    .collect();
                (item.title.clone(), "Alongside it".into(), linked)
            }
        };
        if items.is_empty() {
            return nothing();
        }
        self.serial += 1;
        let mut cards = Vec::new();
        for (kind, card, single, many) in [
            (ItemKind::Note, CardKind::Note, "page", "stack"),
            (ItemKind::Email, CardKind::Email, "letter", "digest"),
            (ItemKind::Event, CardKind::Agenda, "event", "timeline"),
            (ItemKind::Todo, CardKind::Todo, "task", "checklist"),
            (ItemKind::File, CardKind::File, "preview", "list"),
            (ItemKind::Media, CardKind::Media, "lightbox", "grid"),
            (ItemKind::Metric, CardKind::Metric, "stat", "strip"),
        ] {
            let group: Vec<_> = items.iter().filter(|i| i.kind() == kind).cloned().collect();
            if group.is_empty() {
                continue;
            }
            cards.push(Card {
                id: format!("sample-{}-{}", self.serial, cards.len()),
                kind: card,
                variant: match (kind, group.len()) {
                    (_, 1) => single,
                    (ItemKind::Email, 9..) => "inbox",
                    _ => many,
                }
                .into(),
                emphasis: if cards.is_empty() {
                    Emphasis::Hero
                } else {
                    Emphasis::Regular
                },
                title: None,
                note: None,
                items: group,
                window_days: None,
                window_ended_days_ago: None,
                window_against: None,
                drill: None,
            });
        }
        AgentEvent::View {
            view: ViewSpec {
                version: VIEW_VERSION,
                id: format!("fixture-{}", self.serial),
                request,
                title,
                summary: None,
                layout: if cards.len() > 1 {
                    Layout::Split
                } else {
                    Layout::Focus
                },
                cards,
                evidence: None,
                followups: vec![TODAY.into(), DECK.into()],
                words: None,
                provenance: Provenance::Local,
                created_ms: NOW,
            },
            coming: None,
        }
    }
}

fn nothing() -> AgentEvent {
    AgentEvent::Notice {
        notice: Notice {
            reason: NoticeReason::NothingFound,
            title: "Not in this preview".into(),
            detail: "Try asking about replies, today's plans or the Tokyo deck.".into(),
            can_compose_locally: false,
            next: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn studio() -> World {
        let mut world = World::new(false);
        world.boot(serde_json::from_str(include_str!("../../assets/lab/world.json")).unwrap());
        world
    }

    #[test]
    fn the_preview_leads_with_the_deadline_and_frames_it_with_the_count() {
        let world = studio();
        let answer = world.glance(&GlanceRequest {
            query: REPLIES.into(),
            seq: 1,
            ..GlanceRequest::default()
        });
        let ItemBody::Email(first) = &answer.hits[0].item.body else {
            panic!("expected a letter")
        };
        assert_eq!(answer.headline.as_ref(), Some(&first.gist));
        assert!(answer.detail.as_ref().is_some_and(|s| s.contains("Three")));
    }

    #[test]
    fn sample_requests_and_drills_are_valid_local_views() {
        let mut world = studio();
        let asks = [REPLIES, TODAY, DECK].map(|q| Ask::Request { request: q.into() });
        for ask in asks.into_iter().chain([
            Ask::Drill {
                target: DrillTarget::Item {
                    id: "email-venue-headcount".into(),
                },
            },
            Ask::Drill {
                target: DrillTarget::Related {
                    id: "email-venue-headcount".into(),
                },
            },
            Ask::Drill {
                target: DrillTarget::Related {
                    id: "email-brass-delay".into(),
                },
            },
        ]) {
            let AgentEvent::View { view, .. } = world.answer(&ask) else {
                panic!("missing preview")
            };
            assert_eq!(view.provenance, Provenance::Local);
            akash_cards::check_view(&view).unwrap();
        }
    }
}
