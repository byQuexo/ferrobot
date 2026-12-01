//! ferrobot's own tools as an MCP server (Streamable HTTP). [`router`] resolves the bearer
//! runner token to a [`Caller`] that tools act as, so an agent can only act as itself.

mod auth;
mod tools;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use ferrobot_core::question::RiskAssessment;
use ferrobot_core::{AgentId, AvatarCharacter, MailMessage};
use ferrobot_store::{Store, StoredEvent};

pub use auth::{Caller, router};
pub use tools::FerrobotTools;

/// Upper bound for one message body (bytes).
pub const MAX_MESSAGE_BYTES: usize = 32 * 1024;

/// Upper bound for a memory key (bytes).
pub const MAX_MEMORY_KEY_BYTES: usize = 128;

/// A boxed future, as returned by [`MailboxNotifier::request_agent`].
pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// An agent's request to create another agent (`create_agent` tool).
#[derive(Debug, Clone)]
pub struct AgentRequest {
    pub name: String,
    pub description: String,
    pub instructions: String,
    pub character: Option<AvatarCharacter>,
    /// At most the requester's own; `None`: the same as its own.
    pub tools: Option<Vec<ferrobot_core::ToolGroup>>,
    /// Names of the requester's connectors to give it; `None`: all of them.
    pub connectors: Option<Vec<String>>,
    /// How hard its model thinks; `None`: the provider's default.
    pub thinking: Option<ferrobot_core::ThinkingLevel>,
}

/// An agent's request for a CLI in its computer (`propose_cli` tool).
#[derive(Debug, Clone)]
pub struct CliRequest {
    pub cli: ferrobot_core::Cli,
    /// Why the agent wants it, shown on the card.
    pub reason: String,
}

/// An agent's request to add a connector (`add_connector` tool).
#[derive(Debug, Clone)]
pub struct ConnectorRequest {
    pub name: String,
    pub url: String,
    /// A local server instead of `url`: its program and arguments.
    pub command: Option<Vec<String>>,
    pub token_env: Option<String>,
    pub auth: ferrobot_core::ConnectorAuth,
    /// For `oauth`: the scopes to ask for at sign-in; empty: everything the server offers.
    pub scopes: Vec<String>,
    /// Why the agent wants it, shown on the card.
    pub reason: String,
}

/// An agent's request for a routine of its own (`create_routine` tool).
#[derive(Debug, Clone)]
pub struct RoutineRequest {
    pub name: String,
    /// 5-field cron expression or alias, in the daemon's time zone.
    pub schedule: String,
    pub prompt: String,
    /// The requester's routine this replaces (`update_routine`); `None`: a new one.
    pub replaces: Option<i64>,
}

/// An agent's slash command for the operator (`add_command` tool), or a change to one
/// (`update_command`).
#[derive(Debug, Clone)]
pub struct CommandRequest {
    pub name: String,
    pub description: String,
    pub prompt: String,
    pub as_task: bool,
    /// The command this changes, by name; `None`: a new one.
    pub replaces: Option<String>,
}

/// One of the operator's slash commands, as agents see it (`list_commands` tool).
#[derive(Debug, Clone)]
pub struct CommandSummary {
    pub name: String,
    pub description: String,
    pub prompt: String,
    pub as_task: bool,
    /// The agent that offered it; `None`: the operator's own.
    pub added_by: Option<AgentId>,
}

/// How a [`RoutineRequest`] ended for now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoutineRequestOutcome {
    /// Auto mode: the routine exists.
    Created { id: i64, when: String },
    /// The operator decides on a card; the outcome arrives as a message.
    Pending { question_id: i64 },
}

/// An agent's request to change the tools of an agent it created (`set_agent_tools` tool).
#[derive(Debug, Clone)]
pub struct AgentToolsRequest {
    pub agent: AgentId,
    /// Replaces the target's tool groups; `None` keeps them.
    pub tools: Option<Vec<ferrobot_core::ToolGroup>>,
    /// Names of the requester's connectors that replace the target's; `None` keeps them.
    pub connectors: Option<Vec<String>>,
}

/// How an [`AgentToolsRequest`] ended for now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentToolsOutcome {
    /// Narrower, or Auto mode: the change is made.
    Applied,
    /// Wider: the operator decides on a card; the outcome arrives as a message.
    Pending { question_id: i64 },
}

/// A file an agent shared with the operator (`share_file` tool).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedFile {
    /// Id of the `file` event in the agent's chat.
    pub id: i64,
    pub name: String,
    pub size: u64,
}

/// One step on an agent's desktop (`desktop` tool); coordinates are screen pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesktopAction {
    Screenshot,
    /// `button`: 1 left, 2 middle, 3 right.
    Click {
        x: u32,
        y: u32,
        button: u8,
        double: bool,
    },
    Move {
        x: u32,
        y: u32,
    },
    Type {
        text: String,
    },
    /// xdotool key names and chords, e.g. `ctrl+l`, `Return`.
    Key {
        keys: Vec<String>,
    },
    /// `button`: 4 up, 5 down, 6 left, 7 right.
    Scroll {
        x: u32,
        y: u32,
        button: u8,
        amount: u32,
    },
}

/// How a [`AgentRequest`] ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentRequestOutcome {
    /// The operator approved; the agent exists and is starting.
    Created { id: AgentId, name: String },
    /// The operator declined, or did not answer in time.
    Declined { reason: String },
}

/// Hooks the daemon uses to react to tool calls.
pub trait MailboxNotifier: Send + Sync + 'static {
    /// A tool enqueued a message, so the daemon can dispatch it (and wake
    /// the recipient unless `message.priority == Some(false)`).
    fn message_enqueued(&self, message: &MailMessage);
    /// A tool deleted one of the agent's routines.
    fn routines_changed(&self, agent: AgentId) {
        let _ = agent;
    }
    /// A tool changed the agent's memory.
    fn memory_changed(&self, agent: AgentId) {
        let _ = agent;
    }
    /// A tool changed the global memory.
    fn global_memory_changed(&self) {}
    /// Tools of the connectors `agent` may use, named `<connector>__<tool>`.
    fn connector_tools(&self, agent: AgentId) -> BoxFuture<Vec<rmcp::model::Tool>> {
        let _ = agent;
        Box::pin(async { Vec::new() })
    }
    /// Copies a file from the agent's computer into storage and shows it in
    /// its chat. `Err` carries a message for the agent.
    fn share_file(
        &self,
        agent: AgentId,
        path: String,
        replace: bool,
    ) -> BoxFuture<Result<SharedFile, String>> {
        let _ = (agent, path, replace);
        Box::pin(async { Err("sharing files is not supported here".to_owned()) })
    }
    /// Copies a file from `from`'s computer into each of `to`'s `uploads/`; their paths there.
    fn send_file(
        &self,
        from: AgentId,
        to: Vec<AgentId>,
        path: String,
    ) -> BoxFuture<Result<Vec<String>, String>> {
        let _ = (from, to, path);
        Box::pin(async { Err("sending files is not supported here".to_owned()) })
    }
    /// Calls a connector tool as `agent`. `Err` carries a message for the agent.
    fn call_connector_tool(
        &self,
        agent: AgentId,
        name: String,
        arguments: Option<rmcp::model::JsonObject>,
    ) -> BoxFuture<Result<rmcp::model::CallToolResult, String>> {
        let _ = (agent, arguments);
        Box::pin(async move { Err(format!("unknown tool {name}")) })
    }
    /// A tool recorded a chat event (e.g. a question card) for the UI.
    fn event_recorded(&self, event: &StoredEvent) {
        let _ = event;
    }
    /// The turn `agent` is running, if any.
    fn current_turn(&self, agent: AgentId) -> Option<String> {
        let _ = agent;
        None
    }
    /// Asks the operator to approve a new agent and creates it if they do; resolves on the
    /// answer or the timeout. `Err` carries a message for the agent.
    fn request_agent(
        &self,
        requester: AgentId,
        request: AgentRequest,
    ) -> BoxFuture<Result<AgentRequestOutcome, String>> {
        let _ = (requester, request);
        Box::pin(async { Err("creating agents is not supported here".to_owned()) })
    }
    /// Shows the operator a card to add a connector, with a hidden token field when it takes
    /// one; returns the card's event id at once. `Err` carries a message for the agent.
    fn request_connector(
        &self,
        requester: AgentId,
        request: ConnectorRequest,
    ) -> BoxFuture<Result<i64, String>> {
        let _ = (requester, request);
        Box::pin(async { Err("adding connectors is not supported here".to_owned()) })
    }
    /// Shows the operator a card to add a CLI for `requester`; returns the card's event id at once.
    /// Auto mode never skips it. `Err` carries a message for the agent.
    fn request_cli(
        &self,
        requester: AgentId,
        request: CliRequest,
    ) -> BoxFuture<Result<i64, String>> {
        let _ = (requester, request);
        Box::pin(async { Err("adding CLIs is not supported here".to_owned()) })
    }
    /// Creates a routine for `requester`, or shows the operator a card for it unless Auto mode
    /// is on. `Err` carries a message for the agent.
    fn request_routine(
        &self,
        requester: AgentId,
        request: RoutineRequest,
    ) -> BoxFuture<Result<RoutineRequestOutcome, String>> {
        let _ = (requester, request);
        Box::pin(async { Err("routines are not supported here".to_owned()) })
    }
    /// Shows the operator a card for `requester`'s slash command, always, Auto mode or not.
    /// `Ok` carries the card's id; `Err` a message for the agent.
    fn request_command(
        &self,
        requester: AgentId,
        request: CommandRequest,
    ) -> BoxFuture<Result<i64, String>> {
        let _ = (requester, request);
        Box::pin(async { Err("commands are not supported here".to_owned()) })
    }
    /// The operator's slash commands.
    fn commands(&self) -> BoxFuture<Result<Vec<CommandSummary>, String>> {
        Box::pin(async { Err("commands are not supported here".to_owned()) })
    }
    /// Deletes slash command `name` if `requester` offered it; `Err` carries a message for the
    /// agent.
    fn delete_command(&self, requester: AgentId, name: String) -> BoxFuture<Result<(), String>> {
        let _ = (requester, name);
        Box::pin(async { Err("commands are not supported here".to_owned()) })
    }
    /// Changes the tools of an agent `requester` created: at once when that narrows them,
    /// else after the operator approves a card unless Auto mode is on. `Err` carries a message
    /// for the agent.
    fn set_agent_tools(
        &self,
        requester: AgentId,
        request: AgentToolsRequest,
    ) -> BoxFuture<Result<AgentToolsOutcome, String>> {
        let _ = (requester, request);
        Box::pin(async { Err("changing tools is not supported here".to_owned()) })
    }
    /// `agent` hangs up the voice call when its turn ends. `Ok(true)`: it was the host, so the
    /// call ends for everyone. `Err` carries a message for the agent.
    fn hang_up(&self, agent: AgentId) -> BoxFuture<Result<bool, String>> {
        let _ = agent;
        Box::pin(async { Err("voice calls are not supported here".to_owned()) })
    }
    /// Whether `agent` is in the operator's voice call.
    fn in_call(&self, agent: AgentId) -> BoxFuture<bool> {
        let _ = agent;
        Box::pin(async { false })
    }
    /// Whether a Discord channel is bridged to `agent` with the bridge on; only then is
    /// `send_to_discord` listed for it.
    fn has_discord(&self, agent: AgentId) -> BoxFuture<bool> {
        let _ = agent;
        Box::pin(async { false })
    }
    /// Whether `agent` has a task with a goal from its operator; only then is `finish_task`
    /// listed for it.
    fn has_goal(&self, agent: AgentId) -> BoxFuture<bool> {
        let _ = agent;
        Box::pin(async { false })
    }
    /// `agent` says its task is done, in one line. `Err` carries a message for the agent.
    fn finish_goal(&self, agent: AgentId, summary: String) -> BoxFuture<Result<(), String>> {
        let _ = (agent, summary);
        Box::pin(async { Err("there are no tasks here".to_owned()) })
    }
    /// `lead` decides card `card`, a risky step of an agent working on its task, after rating
    /// it. `Ok` and `Err` carry a message for the lead.
    fn decide_for_task(
        &self,
        lead: AgentId,
        card: i64,
        approve: bool,
        assessment: RiskAssessment,
    ) -> BoxFuture<Result<String, String>> {
        let _ = (lead, card, approve, assessment);
        Box::pin(async { Err("there are no tasks here".to_owned()) })
    }
    /// Posts `text` from `agent` to its bridged Discord channel (`channel`: which one, when it
    /// has several). `Ok` carries the channel id; `Err` a message for the agent.
    fn send_to_discord(
        &self,
        agent: AgentId,
        text: String,
        channel: Option<String>,
    ) -> BoxFuture<Result<String, String>> {
        let _ = (agent, text, channel);
        Box::pin(async { Err("Discord is not supported here".to_owned()) })
    }
    /// Runs `action` on `agent`'s desktop; a screenshot comes back as an image. `Err` carries a
    /// message for the agent.
    /// `public`: what the step sends out and where; it waits for the operator's card.
    fn desktop(
        &self,
        agent: AgentId,
        action: DesktopAction,
        public: Option<String>,
    ) -> BoxFuture<Result<rmcp::model::CallToolResult, String>> {
        let _ = (agent, action, public);
        Box::pin(async { Err("there is no desktop here".to_owned()) })
    }
    /// Shows the operator a card with `agent`'s live screen, asking them to do `what` there
    /// themselves; the card's id. Their answer reaches the agent as a message.
    fn hand_over(&self, agent: AgentId, what: String) -> BoxFuture<Result<i64, String>> {
        let _ = (agent, what);
        Box::pin(async { Err("there is no desktop here".to_owned()) })
    }
    /// Whether voice is on and has a key; only then is `call_agents` listed.
    fn has_voice(&self) -> BoxFuture<bool> {
        Box::pin(async { false })
    }
    /// `host` calls `guests` without the operator; `Ok` carries the call's room id, `Err` a
    /// message for the agent.
    fn call_agents(
        &self,
        host: AgentId,
        guests: Vec<AgentId>,
        topic: String,
    ) -> BoxFuture<Result<i64, String>> {
        let _ = (host, guests, topic);
        Box::pin(async { Err("calls are not supported here".to_owned()) })
    }
    /// Brings `guest` into the operator's voice call that `host` is in
    /// and sends it `topic`. `Err` carries a message for the agent.
    fn invite_to_call(
        &self,
        host: AgentId,
        guest: AgentId,
        topic: String,
    ) -> BoxFuture<Result<(), String>> {
        let _ = (host, guest, topic);
        Box::pin(async { Err("voice calls are not supported here".to_owned()) })
    }
}

/// Shared state for the MCP endpoint.
#[derive(Clone)]
pub struct McpState {
    pub store: Store,
    pub notifier: Arc<dyn MailboxNotifier>,
}

impl std::fmt::Debug for McpState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpState").finish_non_exhaustive()
    }
}
