//! A connection opens beside the work. Its progress belongs to the window.

mod flow;
mod sign_in;

use akash_proto::{Deed, Offer, ProviderId, ProviderState, ProviderStatus, Setting};
use leptos::prelude::*;

use super::{Body, NO_CONNECTIONS, sample_or_loading};
use crate::{
    live,
    world::{
        areas::{self, Words},
        deeds::Offers,
        state::{New, World},
    },
};
use flow::Flow;
use sign_in::{Methods, Waiting};

pub const ORDER: [ProviderId; 3] = [ProviderId::Copilot, ProviderId::Claude, ProviderId::Gpt];
const WITHOUT_AI: &str = "Without an AI, AkashOS answers from what's on this computer.";

fn name(id: ProviderId) -> String {
    Setting::Provider(Some(id)).value()
}

pub(super) fn model(providers: &[ProviderStatus], id: ProviderId) -> Option<&str> {
    let provider = providers.iter().find(|provider| provider.id == id)?;
    match &provider.state {
        ProviderState::Connected { model, .. } => Some(model),
        _ => None,
    }
}

/// The model that can take a request now, independently of who is chosen in Settings.
pub fn connected(world: World, id: ProviderId) -> Option<String> {
    if world.sample || live::preview() || sample_or_loading(world) {
        return None;
    }
    world
        .shell
        .providers
        .with(|all| model(all, id).map(str::to_owned))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Composer {
    Local,
    Missing(ProviderId),
    Model(ProviderId),
}

/// A connection alone never chooses a model. The same choice is shown and sent.
pub fn composer(world: World) -> Composer {
    if world.sample || live::preview() || sample_or_loading(world) {
        return Composer::Local;
    }
    match world.shell.settings.with(|settings| settings.provider) {
        Some(id) if connected(world, id).is_some() => Composer::Model(id),
        Some(id) => Composer::Missing(id),
        None => Flow::of(world)
            .signed_out
            .get()
            .filter(|&id| connected(world, id).is_none())
            .map_or(Composer::Local, Composer::Missing),
    }
}

pub(super) fn way(provider: ProviderId) -> Offer {
    Offer {
        label: format!("Connect {}", name(provider)),
        effect: "Choose how to sign in.".into(),
        way_back: true,
        deed: Deed::Connect { provider },
    }
}

fn disconnect(provider: ProviderId) -> Offer {
    Offer {
        label: format!("Disconnect {}", name(provider)),
        effect: "AkashOS forgets this sign-in.".into(),
        way_back: false,
        deed: Deed::Disconnect { provider },
    }
}

pub(super) fn offers(words: &Words, providers: &[ProviderStatus]) -> Vec<Offer> {
    if words.is_empty() {
        return Vec::new();
    }
    ORDER
        .into_iter()
        .filter_map(|provider| {
            let way = way(provider);
            if words.fit(&way.label) || words.fit(&format!("Sign in to {}", name(provider))) {
                return Some(way);
            }
            let offer = disconnect(provider);
            (words.fit(&offer.label) && model(providers, provider).is_some()).then_some(offer)
        })
        .collect()
}

pub(super) fn open(world: World, provider: ProviderId) {
    let title = name(provider);
    let id = format!("connect/{title}");
    let here = world.here().or_else(|| world.desk()).map(|p| p.key);
    let elsewhere = world.loose.with_untracked(|all| {
        all.iter()
            .find(|t| t.place != here && t.id.with_value(|other| other == &id))
            .copied()
    });
    if let Some(there) = elsewhere {
        world.close(there);
    }
    world.open(
        New {
            id,
            title,
            line: "Connection".into(),
            body: areas::Body::System(Body::Connect(provider)),
        },
        None,
    );
}

pub(super) fn is_changing(world: World) -> bool {
    !world.sample && !live::preview() && Flow::of(world).busy.with_untracked(Option::is_some)
}

/// Removing a connection already recorded its own way back before it cleared the choice.
pub(super) fn just_disconnected(world: World, previous: Option<ProviderId>) -> bool {
    previous.is_some() && Flow::of(world).signed_out.get_untracked() == previous
}

pub(super) fn remove(world: World, id: ProviderId) {
    if world.sample || live::preview() {
        world.trouble("Connections are off in this sample.");
    } else {
        Flow::of(world).change(id, None);
    }
}

pub(super) fn follow(world: World) {
    if !world.sample && !live::preview() {
        Flow::of(world);
    }
}

fn folder_command() -> Option<&'static str> {
    let search = window().location().search().ok()?;
    let options = web_sys::UrlSearchParams::new_with_str(&search).ok()?;
    match options.get("folders")?.as_str() {
        "sh" => Some("./akash FOLDER"),
        "cmd" => Some(r".\akash.cmd FOLDER"),
        _ => None,
    }
}

pub fn first_start(world: World) -> impl IntoView {
    let folder = folder_command();
    let samples = move |_| {
        if window().location().set_hash("next/fixture/3").is_err() {
            world.trouble("Couldn't open the sample projects.");
        }
    };
    view! {
        <Show when=move || !sample_or_loading(world)>
            <header class="w-all">
                <h1>"Welcome to AkashOS"</h1>
                {folder.map(|command| view! {
                    <p>"To open your own folder, run " <code>{command}</code>
                        " from the AkashOS folder. Replace FOLDER with the path to your project."</p>
                })}
                <p>"Try it with sample projects, or connect an AI you already use."</p>
                <button class="primary" style="margin-top:var(--space-4)" on:click=samples>
                    "Try the sample projects"
                </button>
                {ways(world)}
                <p>{WITHOUT_AI}</p>
                {folder.is_none().then(|| view! {
                    <small style="display:block;margin-top:var(--space-3)">
                        "Opening your own folder comes with the next version of the start script."
                    </small>
                })}
            </header>
        </Show>
    }
}

pub(super) fn ways(world: World) -> impl IntoView {
    let way = move |provider| {
        let label = move || {
            let verb = if connected(world, provider).is_some() {
                "Manage"
            } else if world.shell.providers.with(|all| {
                all.iter().any(|p| {
                    p.id == provider && matches!(p.state, ProviderState::AwaitingSignIn { .. })
                })
            }) {
                "Finish connecting"
            } else {
                "Connect"
            };
            format!("{verb} {}", name(provider))
        };
        view! {
            <button class="link" on:click=move |_| world.run(Deed::Connect { provider })>
                {label}
            </button>
        }
    };
    view! {
        <div class="line" style="flex-wrap:wrap;margin-top:var(--space-3)">
            {ORDER.map(way)}
        </div>
    }
}

pub(super) fn draw(world: World, id: ProviderId) -> AnyView {
    if live::preview() || world.sample {
        return view! {
            <p class="notice">"Connections are off in this sample. "
                <a class="link" href="#next">"Go back to AkashOS"</a>
            </p>
        }
        .into_any();
    }
    view! {
        <Show when=move || !sample_or_loading(world)
            fallback=|| view! { <p class="notice">{NO_CONNECTIONS}</p> }>
            {connection(world, id)}
        </Show>
    }
    .into_any()
}

fn connection(world: World, id: ProviderId) -> AnyView {
    let flow = Flow::of(world);
    // An unchanged poll must leave the selected code and the focused link alone.
    let current = Memo::new(move |_| {
        world
            .shell
            .providers
            .with(|all| all.iter().find(|p| p.id == id).cloned())
    });
    let busy = move || flow.busy.get().filter(|(who, _)| *who == id);
    let problem = move || flow.problem.get().filter(|(who, _)| *who == id);
    let details = move || match current.get() {
        Some(status) => show(flow, status),
        None => view! { <p role="alert">"This provider isn't available here."</p> }.into_any(),
    };
    view! {
        <section class="w-system-connect"
            style="display:grid;grid-template-columns:minmax(0,1fr);justify-items:start;gap:var(--space-3);padding:var(--space-4);overflow-wrap:anywhere">
            {move || busy().map(|(_, text)| view! { <p role="status">{text}</p> })}
            {move || problem().map(|(_, text)| view! { <p role="alert">{text}</p> })}
            {details}
        </section>
    }.into_any()
}

fn show(flow: Flow, status: ProviderStatus) -> AnyView {
    let id = status.id;
    let controls = match status.state {
        ProviderState::Connected { model, account, .. } => {
            let active = move || composer(flow.world) == Composer::Model(id);
            view! {
                <p role="status">"Connected to " {name(id)} " (" {model} ")."</p>
                {account.map(|account| view! { <small>{account}</small> })}
                {(id == ProviderId::Gpt).then(|| view! { <crate::onboarding::plan::InUse /> })}
                <Show when=active fallback=move || view! {
                    <button class="primary" data-first disabled=move || flow.busy.with(Option::is_some)
                        on:click=move |_| flow.select(id)>"Use " {name(id)} " for answers"</button>
                }>
                    <p>{name(id)} " answers your questions."</p>
                </Show>
                <Offers offers=vec![disconnect(id)] />
            }.into_any()
        }
        ProviderState::AwaitingSignIn {
            url,
            code,
            expires_ms,
        } => return view! { <Waiting flow id url code expires_ms /> }.into_any(),
        state => view! {
            {match state {
                ProviderState::Failed { message } => Some(view! { <p role="alert">{message}</p> }),
                _ => None,
            }}
            <Methods flow id methods=status.methods />
        }
        .into_any(),
    };
    view! {
        <p>
            "When you ask, " {status.maker} " gets your question plus names, titles, facts and short extracts from matching items. "
            "That request never includes email addresses or items that don't match."
        </p>
        {(id == ProviderId::Copilot).then(|| view! {
            <p>
                "A Copilot agent can read files in a copy of your project. "
                "What it reads in the copy goes to the provider."
            </p>
        })}
        <p>"Your provider may charge for requests. " {WITHOUT_AI}</p>
        {controls}
    }.into_any()
}

#[cfg(test)]
mod tests {
    use akash_proto::ConnectMethod;

    use super::*;

    #[test]
    fn only_a_completed_connection_to_this_provider_has_a_model() {
        let status = |id, state| ProviderStatus {
            id,
            label: name(id),
            maker: String::new(),
            methods: Vec::new(),
            state,
        };
        let ready = ProviderState::Connected {
            model: "Example".into(),
            account: None,
            method: ConnectMethod::SignIn,
        };
        let mut all = vec![status(ProviderId::Copilot, ready)];
        assert_eq!(model(&all, ProviderId::Copilot), Some("Example"));
        assert_eq!(model(&all, ProviderId::Claude), None);
        for state in [
            ProviderState::Disconnected,
            ProviderState::AwaitingSignIn {
                url: String::new(),
                code: None,
                expires_ms: 1,
            },
            ProviderState::Failed {
                message: "Sign-in expired.".into(),
            },
        ] {
            all.push(status(ProviderId::Claude, state));
            assert_eq!(model(&all, ProviderId::Claude), None);
            all.pop();
        }
    }
}
