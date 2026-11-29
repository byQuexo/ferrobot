//! Keeps agents' computers off this computer and its local network unless the operator allows it
//! (the `host_access` setting): the backend sets the rules from outside the computer when its
//! runner says hello, which every start of the computer leads to, and on every change.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use ferrobot_core::{Agent, AgentId};
use ferrobot_sandbox::SandboxState;

use crate::AppState;
use crate::error::ApiError;

/// One rule change at a time per computer.
static LOCKS: Mutex<BTreeMap<AgentId, Arc<tokio::sync::Mutex<()>>>> = Mutex::new(BTreeMap::new());

const BLOCKED: &str = "Network: your computer reaches the internet and ferrobot, but is blocked \
from your operator's computer and their local network (their setting, on by default). If a task \
needs a service there, tell them they can allow it in Settings, Agents.";
const ALLOWED: &str = "Network: your operator lets your computer reach services on their \
computer (at host.docker.internal) and their local network (Settings, Agents). Ask before \
changing anything there.";

/// Unreadable settings keep the computers off.
async fn host_access(state: &AppState) -> bool {
    crate::api::settings::load(state)
        .await
        .is_ok_and(|s| s.host_access)
}

/// What the agent is told about its computer's network; `None` where the backend cannot isolate.
pub(crate) async fn note(state: &AppState) -> Option<&'static str> {
    if !state.backend.isolates() {
        return None;
    }
    Some(if host_access(state).await {
        ALLOWED
    } else {
        BLOCKED
    })
}

/// Sets the rules of the agent's computer to the setting. `Err` tells the operator why not.
pub(crate) async fn apply(state: &AppState, agent: &Agent) -> Result<(), String> {
    let Some(handle) = crate::lifecycle::handle_of(agent) else {
        return Ok(());
    };
    if !state.backend.isolates() {
        return Ok(());
    }
    let on = !host_access(state).await;
    let url = reqwest::Url::parse(&state.settings.sandbox_daemon_url).map_err(|e| e.to_string())?;
    let host = url.host_str().ok_or("the daemon's address has no host")?;
    let port = url
        .port_or_known_default()
        .ok_or("the daemon's address has no port")?;
    // The daemon's own image runs the rules: a computer restored from a snapshot may have none.
    let image = crate::clis::image(state).await.map_err(|e| e.to_string())?;
    let lock = crate::lock(&LOCKS).entry(agent.id).or_default().clone();
    let _one = lock.lock().await;
    match state
        .backend
        .isolate(&handle, on, (host, port), image.as_deref())
        .await
    {
        Ok(()) => Ok(()),
        // Still blocked, the computer only reaches less than allowed.
        Err(e) if !on => {
            tracing::warn!(agent = %agent.name, error = %e, "cannot lift the network rules");
            Ok(())
        }
        Err(e) => Err(format!(
            "its computer could not be kept off this computer ({e}). Rebuild the runner image, \
             or allow access in Settings, Agents."
        )),
    }
}

/// Applies a changed setting to every computer that runs or sleeps warm (a stopped one gets it
/// when it starts) and tells every agent.
pub(crate) async fn changed(state: &AppState) -> Result<(), ApiError> {
    let mut failed = Vec::new();
    for agent in state.store.list_agents().await? {
        let Some(handle) = crate::lifecycle::handle_of(&agent) else {
            continue;
        };
        let live = matches!(
            state.backend.state(&handle).await,
            Ok(SandboxState::Running | SandboxState::Paused)
        );
        if live && let Err(e) = apply(state, &agent).await {
            failed.push(format!("{}: {e}", agent.name));
        }
    }
    crate::agents::reconfigure_all(state).await;
    if failed.is_empty() {
        Ok(())
    } else {
        Err(ApiError::Upstream(format!(
            "saved, but {}",
            failed.join("; ")
        )))
    }
}
