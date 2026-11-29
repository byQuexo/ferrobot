//! Connectors: the daemon is the MCP client of each remote server and offers
//! its tools through ferrobot's own MCP server, so tokens never reach a sandbox.

use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use ferrobot_core::question::{ALWAYS, APPROVE, Approval, MAX_BODY, QuestionEvent};
use ferrobot_core::{AgentId, Connector};
use rmcp::model::{
    CallToolRequestParams, CallToolResult, ClientConfig, ElicitRequestParams, ElicitResult,
    ElicitationAction, ElicitationCapability, ElicitationSchema, ErrorData,
    FormElicitationCapability, JsonObject, PrimitiveSchemaDefinition, ProtocolVersion, Tool,
};
use rmcp::service::{
    ClientInitializeError, RequestContext, RoleClient, RunningService, ServiceError,
};
use rmcp::transport::auth::AuthError;
use rmcp::transport::streamable_http_client::{
    AuthRequiredError, InsufficientScopeError, StreamableHttpClientTransportConfig,
    StreamableHttpError,
};
use rmcp::transport::{DynamicTransportError, StreamableHttpClientTransport};
use rmcp::{ClientHandler, ServiceExt};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::AppState;

/// Claude lists tools on every turn, so a dead connector must not stall it.
const LIST_TIMEOUT: Duration = Duration::from_secs(5);
const CALL_TIMEOUT: Duration = Duration::from_secs(120);
/// Connecting includes the MCP handshake and maybe an OAuth refresh.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// A check connects and lists the tools; the UI waits for it after adding a connector.
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
/// Claude and `OpenAI` cap function names at 64 chars, including this prefix.
const MAX_TOOL_NAME: usize = 64;
const CLIENT_PREFIX: &str = "mcp__ferrobot__";

type Client = RunningService<RoleClient, Handler>;
type Session = Arc<Client>;

/// Who a session works for: a server's requests to confirm a step become that agent's cards.
#[derive(Clone)]
struct Asker {
    state: AppState,
    agent: AgentId,
    connector: Uuid,
    name: String,
    /// The server's tools of the session's calls still running, to name a confirmation's tool.
    running: Arc<std::sync::Mutex<Vec<String>>>,
    /// Cards open now and cards opened so far: a call waits for its operator past its timeout.
    asking: Arc<AtomicUsize>,
    asked: Arc<AtomicUsize>,
}

/// The daemon's side of a connector session. Without an asker (a connection check) every
/// confirmation is declined.
#[derive(Clone)]
pub(crate) struct Handler {
    info: ClientConfig,
    asker: Option<Asker>,
}

impl Handler {
    fn new(info: ClientConfig, asker: Option<Asker>) -> Self {
        let mut info = info;
        let mut elicitation = ElicitationCapability::new();
        elicitation.form = Some(FormElicitationCapability::new());
        info.capabilities.elicitation = Some(elicitation);
        Self { info, asker }
    }

    /// Cards open now, and how many were opened so far.
    fn cards(&self) -> (usize, usize) {
        self.asker.as_ref().map_or((0, 0), |a| {
            (
                a.asking.load(Ordering::SeqCst),
                a.asked.load(Ordering::SeqCst),
            )
        })
    }
}

impl ClientHandler for Handler {
    fn get_info(&self) -> ClientConfig {
        self.info.clone()
    }

    async fn create_elicitation(
        &self,
        request: ElicitRequestParams,
        _context: RequestContext<RoleClient>,
    ) -> Result<ElicitResult, ErrorData> {
        let decline = Ok(ElicitResult::new(ElicitationAction::Decline));
        let Some(asker) = &self.asker else {
            return decline;
        };
        // A link to open elsewhere or a field to type: nothing a card can do safely.
        let ElicitRequestParams::FormElicitationParams {
            message,
            requested_schema,
            ..
        } = request
        else {
            tracing::warn!(connector = %asker.name, "declined a server's request to open a link");
            return decline;
        };
        let Some(content) = confirmation(&requested_schema) else {
            tracing::warn!(connector = %asker.name, "declined a server's request for typed input");
            return decline;
        };
        if asker.confirm(&message).await {
            Ok(ElicitResult::new(ElicitationAction::Accept).with_content(content))
        } else {
            decline
        }
    }
}

/// What accepting a confirmation sends: yes for each yes/no field, a field's default otherwise.
/// `None` when it needs input only the operator could type.
fn confirmation(schema: &ElicitationSchema) -> Option<serde_json::Value> {
    let required = schema.required.as_deref().unwrap_or_default();
    let mut content = serde_json::Map::new();
    for (key, field) in &schema.properties {
        let value = match field {
            PrimitiveSchemaDefinition::Boolean(_) => Some(true.into()),
            other => serde_json::to_value(other)
                .ok()
                .and_then(|v| v.get("default").cloned()),
        };
        match value {
            Some(v) => {
                content.insert(key.clone(), v);
            }
            None if required.contains(key) => return None,
            None => {}
        }
    }
    Some(content.into())
}

impl Asker {
    /// The tool being called, when all of the session's running calls are of one tool.
    fn tool(&self) -> Option<String> {
        let running = crate::lock(&self.running);
        let first = running.first()?;
        running.iter().all(|t| t == first).then(|| first.clone())
    }

    /// Asks the operator on a card in the agent's chat, unless they always allow the tool. Auto
    /// mode never answers it: the server asks for a person.
    async fn confirm(&self, message: &str) -> bool {
        let state = &self.state;
        let tool = self.tool();
        if let Some(tool) = &tool
            && always_allowed(state, self.connector).await.contains(tool)
        {
            return true;
        }
        let Ok(agent) = state.store.get_agent(self.agent).await else {
            return false;
        };
        let what = tool.as_deref().map_or_else(
            || format!("a {} tool", self.name),
            |t| format!("{} {t}", self.name),
        );
        let mut card = QuestionEvent::approval(
            format!("{} asks you to confirm", self.name),
            format!("{} called {what}. Allow this step?", agent.name),
            Approval::ConnectorConfirm {
                agent: self.agent,
                connector: self.connector,
                name: self.name.clone(),
                tool: tool.clone(),
            },
        )
        .with_labels("Allow", "Decline");
        if let Some(t) = &tool {
            card = card.with_always(format!("Always allow {t}"));
        }
        card.card.body = Some(cut(message.trim(), MAX_BODY)).filter(|b| !b.is_empty());
        let card = card.in_turn(state.hub.current_turn(self.agent));
        self.asking.fetch_add(1, Ordering::SeqCst);
        self.asked.fetch_add(1, Ordering::SeqCst);
        let choice = async {
            let (qid, rx) = crate::agents::open_card(state, self.agent, &card)
                .await
                .ok()?;
            crate::agents::wait_choice(state, self.agent, qid, rx)
                .await
                .ok()
                .flatten()
        }
        .await;
        self.asking.fetch_sub(1, Ordering::SeqCst);
        let values = choice.unwrap_or_default();
        if let Some(t) = &tool
            && values.iter().any(|v| v == ALWAYS)
        {
            allow_always(state, self.connector, t).await;
        }
        values.iter().any(|v| v == APPROVE || v == ALWAYS)
    }
}

/// `text` cut to at most `max` bytes on a character boundary.
fn cut(text: &str, max: usize) -> String {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

/// The setting with the tools the operator always allows, by connector.
const ALWAYS_SETTING: &str = "connector_always";
/// Serializes changes to [`ALWAYS_SETTING`].
static ALWAYS_EDIT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Unreadable: none, so every confirmation asks.
async fn always_all(state: &AppState) -> BTreeMap<Uuid, Vec<String>> {
    match state.store.get_setting(ALWAYS_SETTING).await {
        Ok(Some(raw)) => serde_json::from_str(&raw).unwrap_or_default(),
        _ => BTreeMap::new(),
    }
}

/// The server's tools of `connector` whose confirmations the operator always allows.
pub async fn always_allowed(state: &AppState, connector: Uuid) -> Vec<String> {
    always_all(state)
        .await
        .remove(&connector)
        .unwrap_or_default()
}

/// Changes the tools of `connector` the operator always allows; none left forgets it.
async fn edit_always(
    state: &AppState,
    connector: Uuid,
    edit: impl FnOnce(&mut Vec<String>),
) -> Result<(), crate::error::ApiError> {
    let _guard = ALWAYS_EDIT.lock().await;
    let mut all = always_all(state).await;
    let mut tools = all.remove(&connector).unwrap_or_default();
    edit(&mut tools);
    if !tools.is_empty() {
        all.insert(connector, tools);
    }
    let raw =
        serde_json::to_string(&all).map_err(|e| crate::error::ApiError::Internal(e.to_string()))?;
    state.store.put_setting(ALWAYS_SETTING, raw).await?;
    Ok(())
}

/// Replaces the tools of `connector` the operator always allows; empty forgets them.
pub async fn set_always_allowed(
    state: &AppState,
    connector: Uuid,
    tools: Vec<String>,
) -> Result<(), crate::error::ApiError> {
    edit_always(state, connector, |t| *t = tools).await
}

async fn allow_always(state: &AppState, connector: Uuid, tool: &str) {
    let added = edit_always(state, connector, |tools| {
        if !tools.iter().any(|t| t == tool) {
            tools.push(tool.to_owned());
        }
    });
    if let Err(e) = added.await {
        tracing::warn!(error = %e, "cannot keep an always-allowed connector tool");
    }
}

/// Where a connector's token lives in the secret store.
pub fn secret_key(connector: Uuid) -> String {
    format!("connector:{connector}")
}

/// Open upstream sessions, one per agent and connector, so stateful servers
/// never share state between agents, and the last check of each connector.
#[derive(Default)]
pub struct Sessions {
    open: tokio::sync::Mutex<HashMap<(AgentId, Uuid), Session>>,
    checks: std::sync::Mutex<HashMap<Uuid, ConnectorCheck>>,
}

impl std::fmt::Debug for Sessions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sessions")
    }
}

impl Sessions {
    /// Drops every agent's session with `connector` and its last check (URL or token changed).
    pub async fn evict_connector(&self, connector: Uuid) {
        self.open.lock().await.retain(|(_, c), _| *c != connector);
        self.checks_lock().remove(&connector);
    }

    /// Drops all of `agent`'s sessions (its connectors changed).
    pub async fn evict_agent(&self, agent: AgentId) {
        self.open.lock().await.retain(|(a, _), _| *a != agent);
    }

    async fn evict(&self, agent: AgentId, connector: Uuid) {
        self.open.lock().await.remove(&(agent, connector));
    }

    fn checks_lock(&self) -> std::sync::MutexGuard<'_, HashMap<Uuid, ConnectorCheck>> {
        crate::lock(&self.checks)
    }

    /// The connector's last check since the daemon started or the connector changed.
    pub fn check(&self, connector: Uuid) -> Option<ConnectorCheck> {
        self.checks_lock().get(&connector).cloned()
    }
}

/// What a connection check found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    /// Connected and listed its tools.
    Ok,
    /// The server wants credentials and has none: sign in or add a token.
    NeedsSignIn,
    /// Unreachable, not an MCP server, or it rejected the stored token.
    Failed,
}

/// The outcome of connecting to a connector as the daemon and listing its tools.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct ConnectorCheck {
    pub status: CheckStatus,
    /// Tools agents can use (with `ok`), within the connector's `tools`.
    pub tools: Option<usize>,
    /// Every tool the server offers, by its own name (with `ok`), to choose `tools` from.
    #[serde(default)]
    pub names: Vec<String>,
    /// Why it failed (with `failed`), in ferrobot's words, never the server's.
    pub error: Option<String>,
    /// When the check started.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub at: OffsetDateTime,
}

/// Why connecting failed. `Failed` holds our own text: a server's text may echo the token.
#[derive(Debug, PartialEq, Eq)]
enum Failure {
    SignIn,
    Failed(String),
}

fn failed(text: &str) -> Failure {
    Failure::Failed(text.to_owned())
}

/// `reason` is `None` when the server asked for credentials.
fn failure(reason: Option<String>, token: bool) -> Failure {
    match reason {
        Some(text) => Failure::Failed(text),
        None if token => failed("the server rejected the token; replace it in Vault"),
        None => Failure::SignIn,
    }
}

fn auth_reason(e: &AuthError) -> Option<String> {
    match e {
        AuthError::AuthorizationRequired | AuthError::TokenRefreshRejected(_) => None,
        _ => Some("cannot use the OAuth sign-in".into()),
    }
}

fn http_reason(e: &StreamableHttpError<reqwest::Error>) -> Option<String> {
    let status = match e {
        StreamableHttpError::AuthRequired(_) | StreamableHttpError::InsufficientScope(_) => {
            return None;
        }
        StreamableHttpError::Auth(e) => return auth_reason(e),
        StreamableHttpError::Client(e) if e.is_timeout() => {
            return Some("the server did not answer in time".into());
        }
        StreamableHttpError::Client(e) => match e.status() {
            Some(status) => status.as_u16(),
            None => return Some("cannot reach the server".into()),
        },
        StreamableHttpError::Io(_) => return Some("cannot reach the server".into()),
        StreamableHttpError::HttpStatus(e) => e.status,
        // rmcp keeps any other status only in this text: "HTTP 401 Unauthorized: <body>".
        StreamableHttpError::UnexpectedServerResponse(text) => match text
            .strip_prefix("HTTP ")
            .and_then(|t| t.get(..3))
            .and_then(|t| t.parse::<u16>().ok())
        {
            Some(status) => status,
            None => return Some("not an MCP server".into()),
        },
        _ => return Some("not an MCP server".into()),
    };
    match status {
        401 | 403 => None,
        _ => Some(format!("the server answered HTTP {status}")),
    }
}

fn transport_reason(e: &DynamicTransportError) -> Option<String> {
    let mut next: Option<&(dyn Error + 'static)> = Some(e.error.as_ref());
    while let Some(e) = next {
        if e.is::<AuthRequiredError>() || e.is::<InsufficientScopeError>() {
            return None;
        }
        if let Some(e) = e.downcast_ref::<StreamableHttpError<reqwest::Error>>() {
            return http_reason(e);
        }
        if let Some(e) = e.downcast_ref::<AuthError>() {
            return auth_reason(e);
        }
        next = e.source();
    }
    Some("cannot reach the server".into())
}

fn init_reason(e: &ClientInitializeError) -> Option<String> {
    match e {
        ClientInitializeError::TransportError { error, .. } => transport_reason(error),
        ClientInitializeError::LegacyFallbackFailed { fallback, .. } => init_reason(fallback),
        ClientInitializeError::ConnectionClosed(_) => {
            Some("the server closed the connection".into())
        }
        _ => Some("not an MCP server".into()),
    }
}

fn list_reason(e: &ServiceError) -> Option<String> {
    match e {
        ServiceError::TransportSend(error) => transport_reason(error),
        ServiceError::McpError(_) => Some("the server could not list its tools".into()),
        ServiceError::Timeout { .. } => Some("the server did not answer in time".into()),
        _ => Some("the server closed the connection".into()),
    }
}

async fn stored_token(state: &AppState, c: &Connector) -> Result<Option<String>, Failure> {
    state
        .settings
        .secrets
        .get(&secret_key(c.id))
        .await
        .map_err(|_| failed("the secret store is unavailable"))
}

/// Variables a local server keeps from the daemon's environment; nothing else (no model key)
/// reaches it.
const LOCAL_ENV: [&str; 7] = ["PATH", "HOME", "USER", "LANG", "LC_ALL", "TMPDIR", "SHELL"];

/// Where `npx` and friends usually live: an app started from the Dock gets a bare `PATH`.
const LOCAL_PATHS: [&str; 3] = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"];

/// Starts a local server on this computer and talks MCP over its stdio, with a cleared environment
/// plus its token under `token_env`; it stops with its session (its stdin closes) or the daemon.
async fn connect_local(
    state: &AppState,
    c: &Connector,
    command: &[String],
    (token, asker): (Option<String>, Option<Asker>),
) -> Result<Client, Failure> {
    let (program, args) = command
        .split_first()
        .ok_or_else(|| failed("the local server has no command"))?;
    let dir = state.settings.data_dir.join("local-mcp").join(&c.name);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|_| failed("cannot make the local server's folder"))?;
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(args).env_clear().current_dir(&dir);
    for key in LOCAL_ENV {
        if let Ok(value) = std::env::var(key) {
            cmd.env(key, value);
        }
    }
    let path = std::env::var("PATH").unwrap_or_default();
    let extra = LOCAL_PATHS
        .iter()
        .filter(|p| !path.split(':').any(|have| have == **p));
    let path: Vec<&str> = path
        .split(':')
        .chain(extra.copied())
        .filter(|p| !p.is_empty())
        .collect();
    cmd.env("PATH", path.join(":"));
    if let (Some(env), Some(token)) = (&c.token_env, token) {
        cmd.env(env, token);
    }
    cmd.stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    let mut child = cmd.spawn().map_err(|e| {
        tracing::warn!(connector = %c.name, error = %e, "cannot start local server");
        failed("the local server's program could not be started")
    })?;
    let (Some(stdout), Some(stdin)) = (child.stdout.take(), child.stdin.take()) else {
        return Err(failed("the local server has no stdio"));
    };
    tokio::spawn(async move {
        let _ = child.wait().await;
    });
    Handler::new(ClientConfig::default(), asker)
        .serve((stdout, stdin))
        .await
        .map_err(|e| {
            tracing::warn!(connector = %c.name, error = %e, "local server did not start MCP");
            failure(init_reason(&e), false)
        })
}

/// A new session with `c` that sends `token`, else its OAuth sign-in if it has one.
async fn connect(
    state: &AppState,
    c: &Connector,
    token: Option<String>,
    asker: Option<Asker>,
) -> Result<Client, Failure> {
    if let Some(command) = &c.command {
        return connect_local(state, c, command, (token, asker)).await;
    }
    let mut config = StreamableHttpClientTransportConfig::with_uri(c.url.as_str());
    let unreachable = |e: &dyn std::fmt::Display| {
        tracing::warn!(connector = %c.name, error = %e, "cannot connect to connector");
    };
    let has_token = token.is_some();
    let oauth = match token {
        Some(token) => {
            config = config.auth_header(token);
            None
        }
        None => crate::oauth::client(state, c).await.map_err(|e| {
            unreachable(&e);
            failure(auth_reason(&e), false)
        })?,
    };
    // Google's MCP servers refuse rmcp's newest protocol instead of offering an older one.
    let handshake = Handler::new(
        ClientConfig::default().with_protocol_version(ProtocolVersion::V_2025_11_25),
        asker,
    );
    match oauth {
        Some(http) => {
            handshake
                .serve(StreamableHttpClientTransport::with_client(http, config))
                .await
        }
        None => {
            handshake
                .serve(StreamableHttpClientTransport::from_config(config))
                .await
        }
    }
    .map_err(|e| {
        unreachable(&e);
        failure(init_reason(&e), has_token)
    })
}

async fn session(state: &AppState, agent: AgentId, c: &Connector) -> Result<Session, String> {
    if let Some(s) = state.connectors.open.lock().await.get(&(agent, c.id))
        && !s.is_closed()
    {
        return Ok(s.clone());
    }
    let token = stored_token(state, c)
        .await
        .map_err(|_| "the secret store is unavailable".to_owned())?;
    let asker = Asker {
        state: state.clone(),
        agent,
        connector: c.id,
        name: c.name.clone(),
        running: Arc::default(),
        asking: Arc::default(),
        asked: Arc::default(),
    };
    let client = connect(state, c, token, Some(asker))
        .await
        .map_err(|e| match e {
            Failure::SignIn => signed_out(&c.name),
            Failure::Failed(why) => format!("cannot connect to connector {}: {why}", c.name),
        })?;
    let client = Arc::new(client);
    state
        .connectors
        .open
        .lock()
        .await
        .insert((agent, c.id), client.clone());
    Ok(client)
}

fn signed_out(name: &str) -> String {
    format!(
        "connector {name} needs a sign-in: ask your operator to sign in to it under Settings → \
         Connectors"
    )
}

/// Whether the request never left this computer, so sending it again cannot run a tool twice.
fn unsent(e: &ServiceError) -> bool {
    let ServiceError::TransportSend(e) = e else {
        return false;
    };
    let mut next: Option<&(dyn Error + 'static)> = Some(e.error.as_ref());
    while let Some(e) = next {
        let client = match e.downcast_ref::<StreamableHttpError<reqwest::Error>>() {
            Some(StreamableHttpError::Client(e)) => Some(e),
            _ => e.downcast_ref::<reqwest::Error>(),
        };
        if client.is_some_and(reqwest::Error::is_connect) {
            return true;
        }
        next = e.source();
    }
    false
}

/// Why `agent` cannot call `connector`'s `tool`, for the agent: no such connector, not given to
/// it, or the tool turned off.
async fn not_callable(state: &AppState, agent: AgentId, connector: &str, tool: &str) -> String {
    let all = state.store.list_connectors().await.unwrap_or_default();
    let Some(c) = all.iter().find(|c| c.name == connector) else {
        return format!("unknown tool {connector}__{tool}");
    };
    let mine = state
        .store
        .agent_connectors(agent)
        .await
        .is_ok_and(|mine| mine.iter().any(|m| m.id == c.id));
    if mine {
        format!(
            "your operator turned off {connector}'s tool {tool}; they can turn it on under \
             Settings → Connectors"
        )
    } else {
        format!(
            "connector {connector} is not given to you: ask your operator to turn it on for you \
             in Edit agent"
        )
    }
}

async fn own_app_signed_out(state: &AppState, c: &Connector) -> bool {
    let own_app = crate::oauth::client_config(state, c.id)
        .await
        .is_ok_and(|cfg| cfg.client_id.is_some());
    own_app && !crate::oauth::signed_in(state, c.id).await
}

/// Connects to `c` with its current token or sign-in (not as an agent), lists its tools and
/// keeps the outcome until the next check or change.
pub async fn check(state: &AppState, c: &Connector) -> ConnectorCheck {
    let at = OffsetDateTime::now_utc();
    let probe = async {
        let token = stored_token(state, c).await?;
        let has_token = token.is_some();
        // Some servers (Google's) list tools to anyone but need the sign-in for every call.
        if !has_token && own_app_signed_out(state, c).await {
            return Err(Failure::SignIn);
        }
        let client = connect(state, c, token, None).await?;
        let tools = client
            .list_all_tools()
            .await
            .map_err(|e| failure(list_reason(&e), has_token))?;
        Ok(tools
            .iter()
            .filter(|t| exposed_name(&c.name, &t.name).is_some())
            .map(|t| t.name.to_string())
            .collect::<Vec<_>>())
    };
    let outcome = tokio::time::timeout(CHECK_TIMEOUT, probe)
        .await
        .unwrap_or_else(|_| Err(failed("the server did not answer in time")));
    let (status, names, error) = match outcome {
        Ok(names) => (CheckStatus::Ok, Some(names), None),
        Err(Failure::SignIn) => (CheckStatus::NeedsSignIn, None, None),
        Err(Failure::Failed(e)) => (CheckStatus::Failed, None, Some(e)),
    };
    let check = ConnectorCheck {
        status,
        tools: names
            .as_ref()
            .map(|n| n.iter().filter(|t| in_scope(c, t)).count()),
        names: names.unwrap_or_default(),
        error,
        at,
    };
    let mut checks = state.connectors.checks_lock();
    // An older check that finishes late must not replace a newer one.
    if checks.get(&c.id).is_none_or(|newer| newer.at <= at) {
        checks.insert(c.id, check.clone());
    }
    check
}

/// Runs [`check`] in the background.
pub fn check_soon(state: &AppState, c: Connector) {
    let state = state.clone();
    tokio::spawn(async move { check(&state, &c).await });
}

/// At start-up: starts each local server once, so `npx` has fetched it before an agent needs it,
/// and its status is known.
pub async fn check_local(state: &AppState) {
    for c in state.store.list_connectors().await.unwrap_or_default() {
        if c.command.is_some() {
            check_soon(state, c);
        }
    }
}

/// `<connector>__<tool>`, or `None` if a driver could not use the name.
fn exposed_name(connector: &str, tool: &str) -> Option<String> {
    let plain = !tool.is_empty()
        && tool
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    let name = format!("{connector}__{tool}");
    (plain && CLIENT_PREFIX.len() + name.len() <= MAX_TOOL_NAME).then_some(name)
}

/// Whether the connector's scope lets agents use the server's tool `tool`.
fn in_scope(c: &Connector, tool: &str) -> bool {
    c.tools.as_ref().is_none_or(|t| t.iter().any(|n| n == tool))
}

async fn list(state: &AppState, agent: AgentId, c: &Connector) -> Result<Vec<Tool>, String> {
    let s = session(state, agent, c).await?;
    let tools = match s.list_all_tools().await {
        Ok(tools) => tools,
        Err(e) => {
            state.connectors.evict(agent, c.id).await;
            return Err(e.to_string());
        }
    };
    Ok(tools
        .into_iter()
        .filter(|t| in_scope(c, &t.name))
        .filter_map(|mut t| {
            let Some(name) = exposed_name(&c.name, &t.name) else {
                tracing::warn!(connector = %c.name, tool = %t.name, "tool name unusable, skipped");
                return None;
            };
            t.name = name.into();
            Some(t)
        })
        .collect())
}

/// The tools of every connector `agent` may use. Connectors that fail or
/// are slow are skipped, so the agent's own tools always work.
pub async fn tools(state: &AppState, agent: AgentId) -> Vec<Tool> {
    let connectors = match state.store.agent_connectors(agent).await {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(error = %e, "cannot read connectors");
            return Vec::new();
        }
    };
    let lists = futures_util::future::join_all(connectors.iter().map(|c| async move {
        match tokio::time::timeout(LIST_TIMEOUT, list(state, agent, c)).await {
            Ok(Ok(tools)) => tools,
            Ok(Err(e)) => {
                tracing::warn!(connector = %c.name, error = %e, "cannot list connector tools");
                Vec::new()
            }
            Err(_) => {
                state.connectors.evict(agent, c.id).await;
                tracing::warn!(connector = %c.name, "connector did not list its tools in time");
                Vec::new()
            }
        }
    }))
    .await;
    lists.into_iter().flatten().collect()
}

/// Calls `<connector>__<tool>` as `agent`. Never retried: tools have side
/// effects. `Err` is a message for the agent.
pub async fn call(
    state: &AppState,
    agent: AgentId,
    name: &str,
    arguments: Option<JsonObject>,
) -> Result<CallToolResult, String> {
    let (connector, tool) = name
        .split_once("__")
        .ok_or_else(|| format!("unknown tool {name}"))?;
    let connectors = state.store.agent_connectors(agent).await.map_err(|e| {
        tracing::error!(error = %e, "cannot read connectors");
        "internal storage error".to_owned()
    })?;
    // The assignment is checked here too: an agent can call names it was never shown.
    let Some(c) = connectors
        .iter()
        .find(|c| c.name == connector && in_scope(c, tool))
    else {
        return Err(not_callable(state, agent, connector, tool).await);
    };
    let mut params = CallToolRequestParams::new(tool.to_owned());
    if let Some(arguments) = arguments {
        params = params.with_arguments(arguments);
    }
    match call_once(state, agent, c, params.clone()).await? {
        Err(Some(e)) if unsent(&e) => {
            tracing::warn!(connector = %c.name, error = %e, "connector unreachable, trying again");
            call_once(state, agent, c, params).await?
        }
        outcome => outcome,
    }
    .map_err(|e| match e {
        None => format!("connector {} did not answer in time", c.name),
        Some(ServiceError::McpError(e)) => format!("{}: {}", c.name, e.message),
        Some(e) => {
            tracing::warn!(connector = %c.name, error = %e, "connector call failed");
            match list_reason(&e) {
                None => signed_out(&c.name),
                Some(why) => format!("connector {} failed ({why}); try again later", c.name),
            }
        }
    })
}

/// One call of `c`'s tool as `agent`, `Err(None)` when it timed out; a session that failed is
/// dropped, so a retry reconnects. Connecting fails with the agent's message.
async fn call_once(
    state: &AppState,
    agent: AgentId,
    c: &Connector,
    params: CallToolRequestParams,
) -> Result<Result<CallToolResult, Option<ServiceError>>, String> {
    let tool = params.name.to_string();
    let s = tokio::time::timeout(CONNECT_TIMEOUT, session(state, agent, c))
        .await
        .map_err(|_| format!("connector {} did not answer in time", c.name))??;
    let running = s.service().asker.as_ref().map(|a| a.running.clone());
    if let Some(r) = &running {
        crate::lock(r).push(tool.clone());
    }
    let call = s.call_tool(params);
    tokio::pin!(call);
    // A confirmation card waits for the operator; the timeout starts again once it is decided.
    let outcome = loop {
        let (_, asked) = s.service().cards();
        match tokio::time::timeout(CALL_TIMEOUT, &mut call).await {
            Err(_) if s.service().cards() != (0, asked) => {}
            outcome => break outcome,
        }
    };
    if let Some(r) = &running {
        let mut r = crate::lock(r);
        if let Some(i) = r.iter().position(|t| *t == tool) {
            r.remove(i);
        }
    }
    Ok(match outcome {
        Ok(Ok(result)) => Ok(result),
        Ok(Err(e @ ServiceError::McpError(_))) => Err(Some(e)),
        Ok(Err(e)) => {
            state.connectors.evict(agent, c.id).await;
            Err(Some(e))
        }
        Err(_) => {
            state.connectors.evict(agent, c.id).await;
            Err(None)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposed_names_fit_every_driver() {
        assert_eq!(
            exposed_name("github", "create_issue").as_deref(),
            Some("github__create_issue")
        );
        assert_eq!(exposed_name("gh", "a.b"), None);
        assert_eq!(exposed_name("gh", ""), None);
        let long = "x".repeat(64 - CLIENT_PREFIX.len() - "gh__".len());
        assert!(exposed_name("gh", &long).is_some());
        assert_eq!(exposed_name("gh", &format!("{long}x")), None);
    }

    #[tokio::test]
    async fn only_calls_that_never_left_are_sent_again() {
        use rmcp::transport::streamable_http_client::HttpStatusError;
        type Http = StreamableHttpError<reqwest::Error>;
        let send = |e: Http| {
            ServiceError::TransportSend(DynamicTransportError::from_parts(
                "streamable-http",
                std::any::TypeId::of::<()>(),
                Box::new(e),
            ))
        };
        let refused = reqwest::get("http://127.0.0.1:1").await.unwrap_err();
        assert!(unsent(&send(Http::Client(refused))));
        assert!(!unsent(&send(Http::HttpStatus(HttpStatusError::new(
            502, None
        )))));
        assert!(!unsent(&ServiceError::TransportClosed));
    }

    #[test]
    fn only_confirmations_become_cards() {
        let schema =
            |v: serde_json::Value| -> ElicitationSchema { serde_json::from_value(v).unwrap() };
        let empty = schema(serde_json::json!({"type": "object", "properties": {}}));
        assert_eq!(confirmation(&empty), Some(serde_json::json!({})));
        let yes_and_default = schema(serde_json::json!({"type": "object", "required": ["ok"],
            "properties": {"ok": {"type": "boolean", "default": false},
                "scope": {"type": "string", "enum": ["one", "all"], "default": "one"},
                "note": {"type": "string"}}}));
        assert_eq!(
            confirmation(&yes_and_default),
            Some(serde_json::json!({"ok": true, "scope": "one"}))
        );
        let typed = schema(
            serde_json::json!({"type": "object", "required": ["password"],
            "properties": {"password": {"type": "string"}}}),
        );
        assert_eq!(confirmation(&typed), None, "nothing to type on a card");
    }

    #[test]
    fn failures_are_told_in_our_words_and_auth_asks_for_a_sign_in() {
        use rmcp::model::ErrorData;
        use rmcp::transport::streamable_http_client::HttpStatusError;
        type Http = StreamableHttpError<reqwest::Error>;
        const ECHO: &str = "Bearer tok-zebra";
        let transport = |e: Http| ClientInitializeError::TransportError {
            error: DynamicTransportError::from_parts(
                "streamable-http",
                std::any::TypeId::of::<()>(),
                Box::new(e),
            ),
            context: "send initialize request".into(),
        };
        let cases = [
            (
                transport(Http::AuthRequired(AuthRequiredError::new(ECHO.into()))),
                false,
                Failure::SignIn,
            ),
            (
                transport(Http::UnexpectedServerResponse(
                    format!("HTTP 401 Unauthorized: {ECHO}").into(),
                )),
                false,
                Failure::SignIn,
            ),
            (
                transport(Http::UnexpectedServerResponse(
                    format!("HTTP 403 Forbidden: {ECHO}").into(),
                )),
                true,
                failed("the server rejected the token; replace it in Vault"),
            ),
            (
                transport(Http::Auth(AuthError::AuthorizationRequired)),
                false,
                Failure::SignIn,
            ),
            (
                transport(Http::UnexpectedServerResponse(
                    format!("HTTP 404 Not Found: {ECHO}").into(),
                )),
                true,
                failed("the server answered HTTP 404"),
            ),
            (
                transport(Http::HttpStatus(HttpStatusError::new(502, None))),
                false,
                failed("the server answered HTTP 502"),
            ),
            (
                transport(Http::UnexpectedServerResponse(ECHO.into())),
                false,
                failed("not an MCP server"),
            ),
            (
                transport(Http::Auth(AuthError::TokenRefreshFailed(ECHO.into()))),
                false,
                failed("cannot use the OAuth sign-in"),
            ),
            (
                ClientInitializeError::JsonRpcError(ErrorData::internal_error(ECHO, None)),
                true,
                failed("not an MCP server"),
            ),
            (
                ClientInitializeError::ConnectionClosed(ECHO.into()),
                false,
                failed("the server closed the connection"),
            ),
        ];
        for (error, token, want) in cases {
            assert_eq!(failure(init_reason(&error), token), want, "{error}");
        }
        let listed = ServiceError::McpError(ErrorData::internal_error(ECHO, None));
        assert_eq!(
            failure(list_reason(&listed), true),
            failed("the server could not list its tools")
        );
    }
}
