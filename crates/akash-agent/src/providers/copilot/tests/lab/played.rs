//! An agent like the real one, except that its model is played and nobody has signed in.

use std::sync::Mutex;

use akash_proto::RunAgent;
use akash_run::{Agents, Brief};
use copilot_sdk::{
    CapiSessionOptions, MessageOptions, NamedProviderConfig, ProviderModelConfig,
    SessionPolicyOptions,
};

use super::{super::*, model::Model, say, short};
use crate::providers::{copilot::work, worker::Halt};

/// The program is slow to start where the processor is only imitated.
const PATIENCE: Duration = Duration::from_secs(180);

/// How the CLI can be told to use a model of ours.
#[derive(Debug, Clone, Copy)]
pub struct Way {
    key: bool,
    allowed: bool,
    github: bool,
}

/// From what its documentation says to what should always do.
const WAYS: [Way; 4] = [
    Way {
        key: false,
        allowed: true,
        github: false,
    },
    Way {
        key: true,
        allowed: true,
        github: false,
    },
    Way {
        key: true,
        allowed: false,
        github: false,
    },
    Way {
        key: true,
        allowed: false,
        github: true,
    },
];

impl Way {
    fn apply(self, config: CreateSessionOptions, address: &str) -> CreateSessionOptions {
        let real = model(ProviderId::Copilot);
        let name = format!("played/{real}");
        let mut server = NamedProviderConfig::new("played", address)
            .with_provider_type("openai")
            .with_wire_api("completions");
        if self.key {
            // Nobody has given it out, and nobody checks it.
            server = server.with_api_key(format!("made-up-{}", next()));
        }
        let played = ProviderModelConfig::new(real, "played")
            .with_model_id(real)
            .with_wire_model(real)
            .with_max_context_window_tokens(200_000)
            .with_max_prompt_tokens(150_000)
            .with_max_output_tokens(16_000);
        let config = config
            .with_model(&*name)
            .with_policy(|_| match self.allowed {
                true => SessionPolicyOptions::new().with_allowed_models([&*name]),
                false => SessionPolicyOptions::new(),
            })
            .with_inference(|i| i.with_providers(vec![server]).with_models(vec![played]));
        match self.github {
            true => config,
            false => {
                config.with_github(|g| g.with_capi(CapiSessionOptions::new().with_enabled(false)))
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum How {
    /// Look for a way that works, and at the tools it shows.
    Try,
    /// Exactly like a run.
    Run,
    /// Nobody watches what the CLI does. Only its own rules hold.
    Unwatched,
}

pub struct Played {
    pub kernel: SharedKernel,
    pub model: Model,
    pub address: String,
    pub how: Mutex<How>,
    pub way: Mutex<Option<Way>>,
}

/// The run asks for its agent by the provider.
pub struct Only(pub Arc<Played>);

impl Agents for Only {
    fn find(&self, _: ProviderId) -> Result<Arc<dyn akash_run::Agent>, String> {
        Ok(self.0.clone())
    }
}

#[async_trait::async_trait]
impl akash_run::Agent for Played {
    fn by(&self) -> RunAgent {
        RunAgent::Model {
            provider: ProviderId::Copilot,
            model: "played in the lab".into(),
        }
    }

    async fn work(&self, brief: Brief, desk: Desk) -> Result<(), String> {
        let how = *self.how.lock().unwrap();
        if let How::Try = how {
            self.look_for_a_way(&desk).await;
            return Ok(());
        }
        let way = self.way.lock().unwrap().ok_or("No way works")?;
        let (config, news) = work::equipped(&desk).map_err(|problem| problem.to_string())?;
        let config = way.apply(config, &self.address);
        let home = PrivateScratch::new(self.kernel.as_ref()).unwrap();
        let (run, opening) = (Some(desk.clone()), brief.opening());
        let talk = move |session: Arc<Session>| async move {
            listen(&session);
            match how {
                How::Unwatched => unwatched(&session, news, opening).await,
                _ => work::talk(session, desk, news, opening).await,
            }
        };
        let done = hold(self.kernel.as_ref(), Some(home), config, run, talk).await;
        done.map_err(|halt| match halt {
            Halt::Problem(problem) => format!("{problem:?}: {problem}"),
            Halt::Because(why) => why,
            other => format!("{other:?}"),
        })
    }
}

impl Played {
    /// Shows what the CLI answers itself, not what we make of it.
    async fn look_for_a_way(&self, desk: &Desk) {
        for way in WAYS {
            say(format!("{way:?}"));
            let home = PrivateScratch::new(self.kernel.as_ref()).unwrap();
            let runtime = match Runtime::start(Some(home), self.kernel.workloads()).await {
                Ok(runtime) => runtime,
                Err(problem) => {
                    say(format!("It doesn't start: {problem:?}"));
                    continue;
                }
            };
            say(format!("It runs: {:?}", runtime.client.get_status().await));
            let id = uuid::Builder::from_random_bytes(random(self.kernel.as_ref()).unwrap());
            let id = id.into_uuid().to_string();
            let (config, _news) = work::equipped(desk).unwrap();
            let config = way.apply(config, &self.address).with_session_id(&*id);
            let session = runtime.client.create_session(config);
            let works = match timeout(PATIENCE, session).await {
                Ok(Ok(session)) => first_words(&session).await && !self.model.heard().is_empty(),
                other => {
                    say(format!("No conversation: {:?}", other.map(|o| o.map(drop))));
                    false
                }
            };
            say(format!("It ends: {:?}", runtime.end(&id).await));
            if works {
                *self.way.lock().unwrap() = Some(way);
                return;
            }
        }
    }
}

async fn first_words(session: &Session) -> bool {
    listen(session);
    let tools = session.rpc();
    let tools = tools.tools();
    for step in ["At first", "Once validated"] {
        match tools.get_current_metadata().await {
            Ok(listed) => {
                let listed = serde_json::to_value(&listed).unwrap_or_default();
                let all = listed["tools"].as_array().cloned().unwrap_or_default();
                say(format!("{step} it lists {} tools:", all.len()));
                for mut tool in all {
                    tool["description"] = Value::Null;
                    tool["input_schema"] = Value::Null;
                    say(format!("  {tool}"));
                }
            }
            Err(error) => say(format!("{step} it lists no tools: {error:?}")),
        }
        if step == "At first" {
            let done = tools.initialize_and_validate().await;
            say(format!("Validated: {:?}", done.map(drop)));
        }
    }
    let hello = MessageOptions::new("Say hello.").with_wait_timeout(PATIENCE);
    match session.send_and_wait(hello).await {
        Ok(reply) => {
            say(format!(
                "It answers: {}",
                short(&json!(reply.map(|r| r.data)))
            ));
            true
        }
        Err(error) => {
            say(format!("It doesn't answer: {error:?}"));
            false
        }
    }
}

async fn unwatched(
    session: &Session,
    mut news: mpsc::UnboundedReceiver<work::News>,
    opening: String,
) -> Result<(), Halt> {
    let message = MessageOptions::new(opening).with_wait_timeout(Duration::from_secs(120));
    let mut turn = std::pin::pin!(session.send_and_wait(message));
    loop {
        tokio::select! {
            done = &mut turn => {
                say(format!("The turn ends: {:?}", done.map(|_| ())));
                break;
            }
            Some(news) = news.recv() => match news {
                work::News::Began(go) => drop(go.send(())),
                work::News::Beyond(halt) => say(format!("We would have stopped it: {halt:?}")),
                _ => {}
            },
        }
    }
    let _ = timeout(END_TIMEOUT, session.abort()).await;
    Ok(())
}

/// Prints what happens, apart from single words.
fn listen(session: &Session) {
    let mut events = session.subscribe();
    tokio::spawn(async move {
        while let Ok(event) = events.recv().await {
            if !event.event_type.ends_with("_delta") {
                say(format!("  . {} {}", event.event_type, short(&event.data)));
            }
        }
    });
}
