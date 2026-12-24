//! One check at a time, even when two sign-in pages are open.

use std::time::Duration;

use akash_proto::{Connect, ProviderId, ProviderState, ProviderStatus, Setting};
use leptos::{prelude::*, task::spawn_local};

use super::{
    super::{NO_CONNECTIONS, sample_or_loading, sample_or_loading_now, saving::Saving},
    model, name,
};
use crate::{
    live,
    world::{agents, state::World},
};

#[derive(Clone, Copy)]
pub(super) struct Flow {
    pub world: World,
    pub busy: RwSignal<Option<(ProviderId, &'static str)>>,
    pub problem: RwSignal<Option<(ProviderId, String)>>,
    pub paused: RwSignal<Option<String>>,
    // Signing out clears the setting. Keep only a way back, in this window.
    pub signed_out: RwSignal<Option<ProviderId>>,
    turn: StoredValue<u32>,
    // Only the latest connection requested here can change who answers.
    choosing: StoredValue<Option<(ProviderId, Option<ProviderId>)>>,
}

impl Flow {
    pub fn of(world: World) -> Self {
        world.lasting(|| {
            use_context().unwrap_or_else(|| {
                let flow = Self {
                    world,
                    busy: RwSignal::new(None),
                    problem: RwSignal::new(None),
                    paused: RwSignal::new(None),
                    signed_out: RwSignal::new(None),
                    turn: StoredValue::new(0),
                    choosing: StoredValue::new(None),
                };
                provide_context(flow);
                flow.follow();
                flow
            })
        })
    }

    pub fn select(self, provider: ProviderId) {
        self.choosing.set_value(None);
        Saving::of(self.world).wish(Setting::Provider(Some(provider)));
    }

    pub fn leave(self, provider: ProviderId) {
        if self
            .choosing
            .get_value()
            .is_some_and(|(id, _)| id == provider)
        {
            self.choosing.set_value(None);
        }
    }

    fn active(self) -> Option<ProviderId> {
        self.world.shell.settings.with_untracked(|s| s.provider)
    }

    fn current(self, turn: u32) -> bool {
        self.turn.get_value() == turn && !sample_or_loading_now(self.world)
    }

    pub fn change(self, id: ProviderId, how: Option<Connect>) {
        if sample_or_loading_now(self.world) {
            return self.world.trouble(NO_CONNECTIONS);
        }
        if self.busy.get_untracked().is_some() {
            return self
                .world
                .trouble("Wait for the other connection to finish.");
        }
        let connecting = how.is_some();
        let doing = match (&how, id) {
            (Some(Connect::SignIn), ProviderId::Copilot) => {
                "Starting Copilot. The first time can take 30 seconds."
            }
            (Some(Connect::SignIn), _) => "Getting the sign-in page...",
            (Some(Connect::ApiKey { .. }), _) => "Checking the key...",
            (None, _) => "Removing the connection...",
        };
        self.turn.update_value(|turn| *turn = turn.wrapping_add(1));
        let turn = self.turn.get_value();
        self.busy.set(Some((id, doing)));
        self.problem.set(None);
        self.paused.set(None);
        if connecting {
            self.choosing.set_value(Some((id, self.active())));
        } else {
            self.leave(id);
        }
        spawn_local(async move {
            if !self.current(turn) {
                return;
            }
            let result = match how {
                Some(how) => live::connect(id, how).await,
                None => live::disconnect(id).await,
            };
            if !self.current(turn) {
                return;
            }
            let result = result.and_then(|status| {
                if status.id != id {
                    Err("The reply was for a different provider.".to_owned())
                } else if !connecting && status.state != ProviderState::Disconnected {
                    Err("The provider didn't confirm disconnection.".to_owned())
                } else {
                    Ok(status)
                }
            });
            match result {
                Ok(status) => self.accept(status),
                Err(message) => {
                    self.leave(id);
                    // Revocation can fail after the local connection was removed.
                    if !connecting {
                        let all = live::providers().await.unwrap_or_default();
                        if !self.current(turn) {
                            return;
                        }
                        if let Some(status) = all.into_iter().find(|p| p.id == id) {
                            self.accept(status);
                        }
                    }
                    self.problem.set(Some((id, message.clone())));
                    self.world.trouble(message);
                }
            }
            self.busy.set(None);
        });
    }

    fn accept(self, status: ProviderStatus) {
        let id = status.id;
        let chosen = self.choosing.get_value() == Some((id, self.active()));
        let providers = self.world.shell.providers;
        let connected = providers.with_untracked(|all| model(all, id).is_some());
        if connected && status.state == ProviderState::Disconnected {
            agents::undo_elsewhere(
                self.world,
                format!("Open Settings and connect {} again.", name(id)),
            );
            if self.active() != Some(id) {
                self.world
                    .say(format!("{} is disconnected.", name(id)), None);
            }
        } else if !connected && matches!(status.state, ProviderState::Connected { .. }) {
            agents::undo_elsewhere(
                self.world,
                format!("Open Settings and disconnect {}.", name(id)),
            );
        }
        match status.state {
            ProviderState::AwaitingSignIn { .. } => {}
            ProviderState::Connected { .. } if chosen => self.select(id),
            ProviderState::Disconnected if self.active() == Some(id) => {
                self.leave(id);
                Saving::of(self.world).wish(Setting::Provider(None));
                self.signed_out.set(Some(id));
            }
            _ => self.leave(id),
        }
        providers.update(|all| {
            if let Some(previous) = all.iter_mut().find(|p| p.id == id) {
                *previous = status;
            } else {
                all.push(status);
            }
        });
    }

    fn follow(self) {
        Effect::new(move |_| {
            if self.world.shell.settings.with(|s| s.provider.is_some()) {
                self.signed_out.set(None);
            }
        });
        Effect::new(move |_| {
            if sample_or_loading(self.world) {
                self.turn.update_value(|turn| *turn = turn.wrapping_add(1));
                self.choosing.set_value(None);
                self.busy.set(None);
                return;
            }
            if self.busy.with(Option::is_some) || self.paused.with(Option::is_some) {
                return;
            }
            let pending = self.world.shell.providers.with(|all| {
                all.iter()
                    .filter(|p| matches!(p.state, ProviderState::AwaitingSignIn { .. }))
                    .map(|p| p.id)
                    .collect::<Vec<_>>()
            });
            if pending.is_empty() {
                return;
            }
            let turn = self.turn.get_value();
            let check = move || {
                spawn_local(async move {
                    if !self.current(turn) {
                        return;
                    }
                    let reply = live::providers().await;
                    // Never put a code back after cancellation or a fresh attempt.
                    if !self.current(turn) {
                        return;
                    }
                    match reply {
                        Ok(statuses) => {
                            for id in pending {
                                let Some(status) = statuses.iter().find(|p| p.id == id) else {
                                    self.paused
                                        .set(Some("This provider is no longer available.".into()));
                                    return;
                                };
                                self.accept(status.clone());
                            }
                        }
                        Err(error) => self.paused.set(Some(error)),
                    }
                });
            };
            match set_timeout_with_handle(check, Duration::from_millis(2500)) {
                Ok(timer) => on_cleanup(move || timer.clear()),
                Err(_) => self
                    .paused
                    .set(Some("Couldn't schedule a sign-in check.".into())),
            }
        });
    }
}
