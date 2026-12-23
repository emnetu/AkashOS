//! An agent on a Copilot sign-in, with the tools of its run and no others.
//!
//! The Copilot CLI runs next to the service, and its own tools reach everything the service
//! can reach. So it isn't trusted with a list: it has to show what the model would get
//! before it hears the task, and a run ends at the first sign of anything else.

use std::{collections::HashSet, pin::pin, sync::Arc, time::Duration};

use akash_kernel::Kernel;
use akash_run::{Brief, Desk, INSTRUCTIONS, REMINDER, tools};
use copilot_sdk::{
    CreateSessionOptions, DeferMode, Error, LargeToolOutputConfig, MessageOptions,
    PermissionRequestData, PermissionRequestKind, RequestId, SessionEvent, SessionId, Tool,
    ToolInvocation, ToolResult, ToolResultExpanded, ToolSet,
    handler::{PermissionHandler, PermissionResult},
    session::Session,
    tool::ToolHandler,
};
use serde_json::Value;
use tokio::{
    sync::{mpsc, oneshot},
    time::{sleep, timeout},
};

use super::{END_TIMEOUT, Identity, Problem, config, converse, failure};
use crate::providers::worker::Halt;

/// How long the model may stay silent. Writing a long file shows as signs of life.
const SILENCE: Duration = Duration::from_secs(300);

/// What the handlers tell the conversation. They run in tasks of the SDK.
pub(super) enum News {
    /// A call. It waits until all that the model said before it was heard.
    Began(oneshot::Sender<()>),
    Ended,
    /// The run is over. Nothing the model says or does counts from here on.
    Over,
    /// The CLI did what a run must not do.
    Beyond(Halt),
}

const RULED: &str = "A rule of your organization wants a person to approve what Copilot does. \
                     AkashOS can't ask for that yet, so it was stopped.";

pub(in crate::providers) async fn work(
    kernel: &dyn Kernel,
    account: &Identity,
    brief: &Brief,
    desk: Desk,
) -> Result<(), Halt> {
    let (config, news) = equipped(&desk)?;
    let (run, opening) = (Some(desk.clone()), brief.opening());
    let talk = |session| talk(session, desk, news, opening);
    converse(kernel, account, config, run, talk).await
}

pub(super) async fn talk(
    session: Arc<Session>,
    desk: Desk,
    news: mpsc::UnboundedReceiver<News>,
    opening: String,
) -> Result<(), Halt> {
    let mut talk = Talk {
        session: &session,
        desk,
        ours: ours(),
        news,
        open: 0,
    };
    let done = talk.hold(opening).await;
    // No call that is still waiting gets through.
    drop(talk);
    // The model could still be at work, and what it writes is deleted next.
    let _ = timeout(END_TIMEOUT, session.abort()).await;
    done
}

fn ours() -> HashSet<&'static str> {
    tools().iter().map(|tool| tool.name).collect()
}

/// The settings of a conversation that can use the tools of one run, and what its handlers
/// will have to say.
pub(super) fn equipped(
    desk: &Desk,
) -> Result<(CreateSessionOptions, mpsc::UnboundedReceiver<News>), Problem> {
    let (news, heard) = mpsc::unbounded_channel();
    let hands = Arc::new(Hands {
        desk: desk.clone(),
        news: news.clone(),
    });
    let gate = Gate { ours: ours(), news };
    let mut allowed = ToolSet::new();
    let mut definitions = Vec::new();
    for tool in tools() {
        allowed = allowed.add_custom(tool.name).map_err(failure)?;
        let definition = Tool::new(tool.name)
            .with_description(tool.description)
            .with_parameters(tool.input)
            .with_defer(DeferMode::Never)
            .with_handler(hands.clone());
        definitions.push(definition);
    }
    let config = config(INSTRUCTIONS)
        .with_inference(|i| i.with_reasoning_effort("medium"))
        .with_events(|e| e.with_streaming(true))
        .with_tools(|t| {
            t.with_definitions(definitions)
                .with_available_tools(allowed.into_vec())
                // Otherwise the CLI writes them to a shared folder.
                .with_large_output(LargeToolOutputConfig::new().with_enabled(false))
        })
        .with_agents(|a| a.with_included_builtin_agents(Vec::<String>::new()))
        .with_permissions(|p| p.with_on_request(Arc::new(gate)));
    Ok((config, heard))
}

struct Talk<'a> {
    session: &'a Session,
    desk: Desk,
    ours: HashSet<&'static str>,
    news: mpsc::UnboundedReceiver<News>,
    /// Calls that wait for their answer, a question to the person among them.
    open: usize,
}

impl Talk<'_> {
    async fn hold(&mut self, opening: String) -> Result<(), Halt> {
        self.check_tools().await?;
        for message in [opening, REMINDER.into()] {
            if self.turn(message).await? {
                break;
            }
        }
        Ok(())
    }

    /// Only what the CLI says itself shows that our settings had their effect.
    async fn check_tools(&self) -> Result<(), Halt> {
        let unknown = |error| match failure(error) {
            Problem::Rejected => Halt::Because(
                "Copilot didn't say which tools it brings, so it never heard the task.".into(),
            ),
            problem => problem.into(),
        };
        let listing = self.session.rpc().tools();
        listing.initialize_and_validate().await.map_err(unknown)?;
        let listed = listing.get_current_metadata().await.map_err(unknown)?;
        let listed = listed.tools.unwrap_or_default();
        let foreign = listed
            .iter()
            .filter(|tool| tool.mcp_server_name.is_some() || !self.ours.contains(&*tool.name))
            .map(|tool| &*tool.name);
        if let Some(names) = named(foreign) {
            return Err(Halt::Because(format!(
                "Copilot brought tools that AkashOS didn't give it: {names}. It never heard the \
                 task."
            )));
        }
        if listed.len() != self.ours.len() {
            return Err(Halt::Because(
                "Copilot didn't show all the tools AkashOS gave it, so it never heard the task."
                    .into(),
            ));
        }
        Ok(())
    }

    /// Whether the run is over. Otherwise the model stopped by itself.
    async fn turn(&mut self, message: String) -> Result<bool, Halt> {
        let mut events = self.session.subscribe();
        let message = MessageOptions::new(message).with_wait_timeout(Duration::MAX);
        let mut turn = pin!(self.session.send_and_wait(message));
        let mut spoke = false;
        loop {
            tokio::select! {
                biased;
                event = events.recv() => {
                    let event = event.map_err(|_| Problem::Offline)?;
                    self.hear(&event, &mut spoke).await?;
                }
                Some(news) = self.news.recv() => match news {
                    News::Began(go) => {
                        self.open += 1;
                        let _ = go.send(());
                    }
                    News::Ended => self.open -= 1,
                    News::Over => return Ok(true),
                    News::Beyond(halt) => return Err(halt),
                },
                done = &mut turn => {
                    done.map_err(failure)?;
                    return Ok(false);
                }
                () = sleep(SILENCE), if self.open == 0 => return Err(Problem::Timeout.into()),
            }
        }
    }

    async fn hear(&self, event: &SessionEvent, spoke: &mut bool) -> Result<(), Halt> {
        let text = |field| event.data[field as &str].as_str().unwrap_or_default();
        if event.agent_id.as_ref().is_some_and(|id| !id.is_empty()) {
            return Err(beyond("another agent"));
        }
        match event.event_type.as_str() {
            "assistant.message_delta" => {
                *spoke = true;
                self.desk.saying(text("deltaContent"));
            }
            "assistant.message" => {
                self.desk.heard();
                let whole = text("content");
                if !std::mem::take(spoke) {
                    self.desk.saying(whole);
                }
                if !whole.is_empty() {
                    self.desk.said().await;
                }
            }
            "tool.execution_start" => {
                self.desk.heard();
                let name = text("toolName");
                let server = event.data.get("mcpServerName");
                if server.is_some_and(|s| !s.is_null()) || !self.ours.contains(name) {
                    return Err(beyond(name));
                }
            }
            "subagent.started" => return Err(beyond("another agent")),
            _ => {}
        }
        Ok(())
    }
}

fn beyond(what: &str) -> Halt {
    let what = named([what].into_iter()).unwrap_or_default();
    Halt::Because(format!(
        "Copilot went for something AkashOS didn't give it: {what}. It was stopped."
    ))
}

/// Up to three names, as far as they are fit to be shown.
fn named<'a>(names: impl Iterator<Item = &'a str>) -> Option<String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_- ".contains(c);
    let names: Vec<&str> = names.collect();
    let mut shown: Vec<&str> = names
        .iter()
        .take(3)
        .map(
            |name| match !name.is_empty() && name.len() <= 40 && name.chars().all(plain) {
                true => name,
                false => "one without a proper name",
            },
        )
        .collect();
    let more = format!("{} more", names.len().saturating_sub(3));
    if names.len() > 3 {
        shown.push(&more);
    }
    (!names.is_empty()).then(|| shown.join(", "))
}

struct Hands {
    desk: Desk,
    news: mpsc::UnboundedSender<News>,
}

/// Counts a call as open, also when the SDK drops it before it has an answer.
struct Open<'a>(&'a mpsc::UnboundedSender<News>);

impl Drop for Open<'_> {
    fn drop(&mut self) {
        let _ = self.0.send(News::Ended);
    }
}

#[async_trait::async_trait]
impl ToolHandler for Hands {
    async fn call(&self, call: ToolInvocation) -> Result<ToolResult, Error> {
        let (go, may) = oneshot::channel();
        let _ = self.news.send(News::Began(go));
        let _open = Open(&self.news);
        let (text, refused) = match may.await {
            Ok(()) => {
                let answer = self.desk.call(&call.tool_name, call.arguments).await;
                if answer.over {
                    let _ = self.news.send(News::Over);
                }
                (answer.text, answer.refused)
            }
            Err(_) => ("This run is over.".into(), true),
        };
        let kind = if refused { "failure" } else { "success" };
        let result = ToolResultExpanded::new(text, kind);
        Ok(ToolResult::Expanded(
            result.with_skip_large_output_processing(true),
        ))
    }
}

/// Lets the CLI use our tools, which only reach the copy of their run, and nothing else.
struct Gate {
    ours: HashSet<&'static str>,
    news: mpsc::UnboundedSender<News>,
}

#[async_trait::async_trait]
impl PermissionHandler for Gate {
    async fn handle(
        &self,
        _: SessionId,
        _: RequestId,
        asked: PermissionRequestData,
    ) -> PermissionResult {
        let request = Value::from(&asked);
        let tool = request["toolName"].as_str();
        let ours = asked.kind == Some(PermissionRequestKind::CustomTool)
            && tool.is_some_and(|name| self.ours.contains(name));
        let halt = match ours {
            true if asked.host_auto_approval_allowed() => return PermissionResult::approve_once(),
            true => Halt::Because(RULED.into()),
            false => beyond(tool.or(request["kind"].as_str()).unwrap_or_default()),
        };
        let _ = self.news.send(News::Beyond(halt));
        PermissionResult::reject(None)
    }
}
