use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

use crate::{
    AskMemory, Beside, Coming, DrillTarget, Item, ItemId, Live, LiveCatalog, MemoryAnswer, Offer,
    PlaceId, Sentence, ViewSpec,
};

/// `POST /api/enter`. Delivered by the launcher in the window's URL fragment.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowTicket {
    pub ticket: String,
}

/// Returned only by the ticket exchange. Send on API calls until the service restarts.
#[derive(Serialize, Deserialize)]
pub struct WindowProof {
    pub proof: String,
}

pub const WINDOW_HEADER: &str = "x-akash-window";

/// `GET /api/boot?utc_offset_min=-480`
///
/// The offset is the person's local time zone. The first boot plants the sample
/// world around their local day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Boot {
    pub settings: Settings,
    pub providers: Vec<ProviderStatus>,
    pub canvas: Vec<Placement>,
    #[serde(default)]
    pub live: LiveCatalog,
    pub now_ms: i64,
    pub vessel: String,
}

/// `PUT /api/settings`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub onboarded: bool,
    pub name: Option<String>,
    pub appearance: Appearance,
    /// Palette theme id, defined by the design system.
    pub theme: String,
    pub motion: MotionPreference,
    /// In CSS pixels, within [`Settings::TEXT_SIZES`].
    pub text_size: u8,
    /// For code, differences and terminals, within [`Settings::CODE_SIZES`].
    pub code_size: u8,
    /// Long lines of code continue below instead of running on.
    pub wrap_lines: bool,
    /// The provider answering requests. `None` means the local composer.
    pub provider: Option<ProviderId>,
    /// The one-time "You're using your ChatGPT plan" message has been dismissed.
    pub chatgpt_plan_seen: bool,
}

impl Settings {
    /// Beyond these the window would no longer be usable.
    pub const TEXT_SIZES: RangeInclusive<u8> = 12..=22;
    pub const CODE_SIZES: RangeInclusive<u8> = 10..=24;

    pub fn usable(&self) -> bool {
        Self::TEXT_SIZES.contains(&self.text_size) && Self::CODE_SIZES.contains(&self.code_size)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            onboarded: false,
            name: None,
            appearance: Appearance::Auto,
            theme: "akasha".into(),
            motion: MotionPreference::Auto,
            text_size: 15,
            code_size: 15,
            wrap_lines: true,
            provider: None,
            chatgpt_plan_seen: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionPreference {
    /// Follow the system's reduced-motion setting.
    #[default]
    Auto,
    Full,
    Calm,
}

/// Something pinned to the canvas. `GET /api/canvas`, `PUT|DELETE /api/canvas/{id}`.
///
/// Unpinned views live only in the surface and are never sent here. On boot the
/// service refreshes each card's items, so a pinned view shows current data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub z: i32,
    /// `view` stays at the top level so existing stored pins still load.
    #[serde(flatten)]
    pub content: PlacementContent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum PlacementContent {
    View { view: ViewSpec },
    Live { height: f64, live: Live },
}

/// `POST /api/glance`: the launcher's as-you-type answer. Never calls a model.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GlanceRequest {
    /// Echoed back so the launcher can drop answers to older keystrokes.
    pub seq: u32,
    pub query: String,
    /// Minutes to add to UTC for local time, so "today" means their today.
    #[serde(default)]
    pub utc_offset_min: i32,
    /// The place they are in, for "here" and for what needs a project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<PlaceId>,
    /// Code, differences or a terminal have their attention, so "bigger" means those.
    #[serde(default)]
    pub in_code: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Glance {
    pub seq: u32,
    /// What the words ask to be done, the likeliest first and never more than three. Empty
    /// for a question. After an instruction there are no `hits` that only share a word with it.
    #[serde(default)]
    pub offers: Vec<Offer>,
    /// The one thing most worth knowing, drawn largest: "Kenji needs a headcount by
    /// tomorrow evening". Not a restatement of the question, and not a bare count when
    /// one item clearly matters more than the rest.
    pub headline: Option<String>,
    /// What frames it: "The most urgent of three emails waiting for a reply".
    pub detail: Option<String>,
    pub hits: Vec<Hit>,
    /// Requests worth asking next.
    pub suggestions: Vec<String>,
    pub took_us: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    pub item: Item,
    /// 0 to 1.
    pub score: f32,
    /// Why it matched, in a few words.
    pub why: Option<String>,
}

/// `POST /api/ask`: answers with newline-delimited [`AgentEvent`]s.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AskRequest {
    pub ask: Ask,
    #[serde(default)]
    pub utc_offset_min: i32,
    /// Skip the connected provider for this one request.
    #[serde(default)]
    pub compose_locally: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beside: Option<Beside>,
    /// Only supplied by the direct window, never inferred from request text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<AskMemory>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Ask {
    Request { request: String },
    Drill { target: DrillTarget },
}

/// Every stream has exactly one `View` or, when there is nothing to show, one `Notice`. It
/// ends with exactly one `Done`.
///
/// The view comes at once and never changes. If it says that words are `coming`, any number
/// of `Said` follow, and then a `Notice` if they stopped too early. The view and everything
/// that was said stay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    /// Sent at once, then whenever the agent moves on.
    Thinking {
        stage: Stage,
    },
    View {
        view: ViewSpec,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        coming: Option<Coming>,
    },
    Said {
        model: String,
        sentence: Sentence,
    },
    Notice {
        notice: Notice,
    },
    Done {
        timing: Timing,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        memory: Option<MemoryAnswer>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Listening,
    Gathering,
    Composing,
    Checking,
}

/// The calm, designed state shown when there is no view to draw.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Notice {
    pub reason: NoticeReason,
    pub title: String,
    pub detail: String,
    /// Offer to answer the same request with the local composer.
    pub can_compose_locally: bool,
    /// The one thing worth doing next, if it does something new. Only the service sets it, and
    /// only an [`Ask`](crate::Deed::Ask) or a [`Find`](crate::Deed::Find) is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<Box<Offer>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeReason {
    /// A local answer, clarification or receipt. Never part of a pinned view.
    Memory,
    /// The agent's description failed validation.
    InvalidView,
    NothingFound,
    ProviderUnreachable,
    ProviderRejected,
    /// Too many requests, or a plan's allowance is used up. Trying later can work.
    UsageLimit,
    Internal,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Timing {
    /// Until the view was on its way.
    #[serde(default)]
    pub view_ms: f64,
    /// Until the first sentence of a model was, if there was one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words_ms: Option<f64>,
    pub gather_ms: f64,
    pub compose_ms: f64,
    pub check_ms: f64,
    pub total_ms: f64,
}

/// `GET /api/item/{id}`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemDetail {
    pub item: Item,
    pub related: Vec<Hit>,
}

/// `POST /api/item/{id}/act`: answers with [`Acted`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ItemAction {
    SetDone { done: bool },
    SetRead { read: bool },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Acted {
    /// As it is now.
    pub item: Item,
    /// What `POST /api/history/{seq}/undo` takes back. Doing the opposite instead would be
    /// another change, made now. `None` when nothing changed, or when it isn't kept.
    pub change: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProviderId {
    Claude,
    Gpt,
    Copilot,
}

impl ProviderId {
    /// Whether its model can work on a project already: read it for an answer, or change a
    /// copy of it.
    pub fn works_on_projects(self) -> bool {
        self == Self::Copilot
    }
}

/// `GET /api/providers`. Never contains a credential.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderStatus {
    pub id: ProviderId,
    pub label: String,
    pub maker: String,
    pub methods: Vec<ConnectMethod>,
    pub state: ProviderState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectMethod {
    ApiKey,
    /// The provider's own sign-in page. Some show a short code to type, others return
    /// to `GET /auth/callback`, which leads on to `/#connected` or `/#connection-failed`.
    SignIn,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ProviderState {
    Disconnected,
    /// Waiting for the person to finish on the provider's page, opened from `url`.
    AwaitingSignIn {
        url: String,
        /// Shown for the person to type there. `None` when the page comes back by itself.
        code: Option<String>,
        expires_ms: i64,
    },
    Connected {
        model: String,
        account: Option<String>,
        /// How this connection was made. `Gpt` with `SignIn` means requests use the
        /// person's ChatGPT plan. With `ApiKey` they never do.
        method: ConnectMethod,
    },
    Failed {
        message: String,
    },
}

/// `POST /api/providers/{id}/connect`: answers with [`ProviderStatus`].
/// `DELETE /api/providers/{id}` disconnects and erases the stored credential.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
pub enum Connect {
    ApiKey { key: String },
    SignIn,
}

impl std::fmt::Debug for Connect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::ApiKey { .. } => "ApiKey { key: <hidden> }",
            Self::SignIn => "SignIn",
        })
    }
}

/// Body of every non-2xx answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiError {
    pub message: String,
}

/// Convenience for a glance hit list and drill-downs.
impl From<&ItemId> for DrillTarget {
    fn from(id: &ItemId) -> Self {
        Self::Item { id: id.clone() }
    }
}
