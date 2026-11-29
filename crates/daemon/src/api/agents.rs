//! Agent registry and profiles.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use ferrobot_core::{AgentName, AvatarCharacter, ThinkingLevel, ToolGroup};
use ferrobot_store::{AgentPatch, Avatar};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use super::{ApiResult, check_len, parse_id};
use crate::agents::{self, AgentSpec, check_character, check_description, check_tags};
use crate::error::{ApiError, ErrorBody};
use crate::views::{self, AgentView};
use crate::{AppState, lifecycle};

const MAX_AVATAR_BYTES: usize = 512 * 1024;
const AVATAR_TYPES: &[&str] = &["image/png", "image/jpeg", "image/webp", "image/gif"];

/// Lists all agents.
#[utoipa::path(get, path = "/v1/agents", tag = "agents",
    responses((status = 200, body = Vec<AgentView>)))]
pub(crate) async fn list_agents(State(state): State<AppState>) -> ApiResult<Vec<AgentView>> {
    Ok(Json(views::all_agents(&state).await?))
}

#[derive(Debug, Deserialize, ToSchema)]
pub(crate) struct CreateAgent {
    /// 1-32 chars, `a-z0-9-`, starts with a letter. Unique; can be changed later
    /// with `PATCH` (other agents address it by id, or by its current name).
    #[schema(example = "alice")]
    name: String,
    /// One line shown in agent lists (max 280 bytes).
    #[serde(default)]
    description: String,
    /// System instructions (role) for the agent's model.
    #[serde(default)]
    instructions: String,
    /// Character avatar look; omitted or `null`: derived from the id.
    #[serde(default)]
    character: Option<AvatarCharacter>,
    /// Model provider (`GET /v1/providers`); omitted: the daemon's
    /// `ANTHROPIC_API_KEY`.
    #[serde(default)]
    provider_id: Option<uuid::Uuid>,
    /// Model id; omitted: the provider's default model.
    #[serde(default)]
    model: Option<String>,
    /// How hard its model thinks, passed on as the API's effort level (which levels a model
    /// takes depends on the model); omitted: the provider's default. Not for Gemini CLI.
    #[serde(default)]
    thinking: Option<ThinkingLevel>,
    /// Tool groups the agent may use; omitted: all. Connectors are assigned with
    /// `PUT /v1/agents/{id}/connectors`.
    #[serde(default)]
    tools: Option<Vec<ToolGroup>>,
    /// Labels for the operator: at most 5, each 1-20 characters after trimming, no duplicates.
    #[serde(default)]
    tags: Vec<String>,
}

/// Distinguishes an omitted field (`None`) from an explicit `null` (`Some(None)`).
#[allow(
    clippy::option_option,
    reason = "omitted vs. explicit null in a PATCH body"
)]
pub(crate) fn explicit<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// Registers an agent and provisions its sandbox.
#[utoipa::path(post, path = "/v1/agents", tag = "agents", request_body = CreateAgent,
    responses(
        (status = 201, body = AgentView),
        (status = 400, description = "Invalid name or texts", body = ErrorBody),
        (status = 409, description = "Name already taken, or the agent limit (`FERROBOT_MAX_AGENTS`) is reached", body = ErrorBody),
        (status = 502, description = "Sandbox backend error", body = ErrorBody)))]
pub(crate) async fn create_agent(
    State(state): State<AppState>,
    Json(req): Json<CreateAgent>,
) -> Result<(StatusCode, Json<AgentView>), ApiError> {
    let agent = agents::create(
        &state,
        AgentSpec {
            name: req.name,
            description: req.description,
            instructions: req.instructions,
            character: req.character,
            provider_id: req.provider_id,
            model: req.model,
            thinking: req.thinking,
            tools: req.tools,
            connectors: None,
            tags: req.tags,
        },
        None,
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(views::agent_view(&state, agent.id).await?),
    ))
}

/// Fetches one agent.
#[utoipa::path(get, path = "/v1/agents/{id}", tag = "agents",
    params(("id" = String, Path, description = "Agent id (UUID)")),
    responses((status = 200, body = AgentView),
        (status = 404, description = "Unknown agent", body = ErrorBody)))]
pub(crate) async fn get_agent(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<AgentView> {
    Ok(Json(views::agent_view(&state, parse_id(&id)?).await?))
}

/// Partial profile update. Omitted fields stay unchanged.
#[derive(Debug, Deserialize, ToSchema)]
#[allow(
    clippy::option_option,
    reason = "omitted vs. explicit null in a PATCH body"
)]
pub(crate) struct UpdateAgent {
    /// New name (same rules as on create). The agent keeps its id, sandbox,
    /// disk, memory and history.
    #[schema(example = "ada")]
    name: Option<String>,
    description: Option<String>,
    /// New system instructions; a connected runner applies them from its next turn.
    instructions: Option<String>,
    /// New character avatar look; `null` goes back to the one derived from the id.
    #[serde(default, deserialize_with = "explicit")]
    #[schema(value_type = Option<AvatarCharacter>)]
    character: Option<Option<AvatarCharacter>>,
    /// New model provider; `null` goes back to the daemon's default. Changing
    /// provider or model restarts the agent's computer (its disk is kept).
    #[serde(default, deserialize_with = "explicit")]
    #[schema(value_type = Option<uuid::Uuid>)]
    provider_id: Option<Option<uuid::Uuid>>,
    /// New model id; `null` goes back to the provider's default model.
    #[serde(default, deserialize_with = "explicit")]
    #[schema(value_type = Option<String>)]
    model: Option<Option<String>>,
    /// How hard its model thinks; `null` goes back to the provider's default. Applies from the
    /// next model call.
    #[serde(default, deserialize_with = "explicit")]
    #[schema(value_type = Option<ThinkingLevel>)]
    thinking: Option<Option<ThinkingLevel>>,
    /// Pin to the top of the agent list (or unpin).
    pinned: Option<bool>,
    /// Tool groups the agent may use (any; the subset rule binds only agents creating
    /// agents). A connected runner applies them from its next turn.
    tools: Option<Vec<ToolGroup>>,
    /// Replaces the tags (same rules as on create); `[]` removes them.
    tags: Option<Vec<String>>,
}

/// Edits an agent's profile.
#[utoipa::path(patch, path = "/v1/agents/{id}", tag = "agents",
    params(("id" = String, Path, description = "Agent id (UUID)")),
    request_body = UpdateAgent,
    responses((status = 200, body = AgentView),
        (status = 400, body = ErrorBody),
        (status = 404, description = "Unknown agent", body = ErrorBody),
        (status = 409, description = "Name already taken", body = ErrorBody)))]
pub(crate) async fn update_agent(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateAgent>,
) -> ApiResult<AgentView> {
    let id = parse_id(&id)?;
    let name = req.name.map(|n| AgentName::parse(n.trim())).transpose()?;
    let description = req.description.map(|d| d.trim().to_owned());
    if let Some(d) = &description {
        check_description(d)?;
    }
    if let Some(i) = &req.instructions {
        check_len("instructions", i)?;
    }
    check_character(req.character.flatten().as_ref())?;
    let tags = req.tags.map(check_tags).transpose()?;
    if let Some(tools) = &req.tools {
        crate::desktop::check_tools(&state, id, tools).await?;
    }
    let reconfigure = name.is_some() || req.instructions.is_some() || req.tools.is_some();
    let old_name = match &name {
        Some(_) => Some(state.store.get_agent(id).await?.name),
        None => None,
    };
    let renamed = old_name.zip(name.clone()).filter(|(old, new)| old != new);
    let model_change = req.provider_id.is_some() || req.model.is_some();
    let (provider_id, model) = if model_change {
        let current = state.store.get_agent(id).await?;
        let provider_id = req.provider_id.unwrap_or(current.provider_id);
        crate::desktop::check_provider(&state, id, provider_id).await?;
        let model = req.model.clone().unwrap_or(current.model);
        let model = agents::check_model(&state, provider_id, model.as_deref()).await?;
        (Some(provider_id), Some(model))
    } else {
        (None, None)
    };
    if req.thinking.is_some() || provider_id.is_some() {
        let current = state.store.get_agent(id).await?;
        let thinking = req.thinking.unwrap_or(current.thinking);
        let provider = provider_id.unwrap_or(current.provider_id);
        agents::check_thinking(&state, provider, thinking).await?;
    }
    state
        .store
        .update_agent_profile(
            id,
            AgentPatch {
                name,
                description,
                instructions: req.instructions,
                character: req.character,
                provider_id,
                model,
                thinking: req.thinking,
                pinned: req.pinned,
                tools: req.tools,
                tags,
            },
        )
        .await?;
    if let Some((from, to)) = renamed {
        // Teammates still know the old name; their next turns are told (`runner_ws`).
        let payload = serde_json::json!({ "from": from.as_str(), "to": to.as_str() });
        state.record(id, None, "renamed", payload).await;
    }
    if model_change {
        lifecycle::recreate(&state, id).await?;
        crate::credentials::clear(&state, id).await;
    } else if reconfigure {
        agents::reconfigure(&state, id).await?;
    }
    state.publish_agent(id).await;
    Ok(Json(views::agent_view(&state, id).await?))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct DeleteQuery {
    /// Keep the agent's persistent disk (home volume) and snapshot images.
    /// By default they are deleted with the agent.
    #[serde(default)]
    keep_data: bool,
}

/// Deletes an agent with its sandbox, disk and snapshots (unless `keep_data`).
#[utoipa::path(delete, path = "/v1/agents/{id}", tag = "agents",
    params(("id" = String, Path, description = "Agent id (UUID)"), DeleteQuery),
    responses((status = 204, description = "Deleted"),
        (status = 404, description = "Unknown agent", body = ErrorBody),
        (status = 502, description = "Sandbox backend error", body = ErrorBody)))]
pub(crate) async fn delete_agent(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<DeleteQuery>,
) -> Result<StatusCode, ApiError> {
    let id = parse_id(&id)?;
    lifecycle::delete(&state, id, !q.keep_data).await?;
    state.connectors.evict_agent(id).await;
    if !q.keep_data {
        crate::files::forget_agent(&state, id).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// A deleted agent's last name, so mentions of it can still be read.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct FormerAgent {
    pub id: String,
    pub name: String,
}

/// Deleted agents' last names, for mentions of them in old messages.
#[utoipa::path(get, path = "/v1/agents/former", tag = "agents",
    responses((status = 200, body = [FormerAgent])))]
pub(crate) async fn former_agents(State(state): State<AppState>) -> ApiResult<Vec<FormerAgent>> {
    let names = state.store.former_agent_names().await?;
    Ok(Json(
        names
            .into_iter()
            .map(|(id, name)| FormerAgent {
                id: id.to_string(),
                name,
            })
            .collect(),
    ))
}

/// The agent's avatar image.
#[utoipa::path(get, path = "/v1/agents/{id}/avatar", tag = "agents",
    params(("id" = String, Path, description = "Agent id (UUID)")),
    responses(
        (status = 200, description = "The image", content_type = "image/*", body = Vec<u8>),
        (status = 404, description = "Unknown agent or no avatar", body = ErrorBody)))]
pub(crate) async fn get_avatar(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let avatar = state
        .store
        .get_avatar(parse_id(&id)?)
        .await?
        .ok_or_else(|| ApiError::NotFound("no avatar".into()))?;
    Ok((
        [
            (header::CONTENT_TYPE, avatar.mime),
            (header::CACHE_CONTROL, "private, max-age=31536000".into()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
        ],
        avatar.bytes,
    )
        .into_response())
}

/// Sniffs the image type from magic bytes (the declared type must match).
fn sniff_image(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else {
        None
    }
}

/// Uploads (replaces) the avatar. Body: the raw image.
#[utoipa::path(put, path = "/v1/agents/{id}/avatar", tag = "agents",
    params(("id" = String, Path, description = "Agent id (UUID)")),
    request_body(content = Vec<u8>, content_type = "image/*",
        description = "PNG, JPEG, WebP or GIF, at most 512 KiB"),
    responses((status = 200, body = AgentView),
        (status = 400, description = "Not a supported image", body = ErrorBody),
        (status = 404, description = "Unknown agent", body = ErrorBody)))]
pub(crate) async fn put_avatar(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<AgentView> {
    let id = parse_id(&id)?;
    if body.len() > MAX_AVATAR_BYTES {
        return Err(ApiError::BadRequest("avatar exceeds 512 KiB".into()));
    }
    let declared = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let sniffed = sniff_image(&body)
        .ok_or_else(|| ApiError::BadRequest("avatar must be PNG, JPEG, WebP or GIF".into()))?;
    if !AVATAR_TYPES.contains(&declared) || declared != sniffed {
        return Err(ApiError::BadRequest(format!(
            "content type {declared:?} does not match the image ({sniffed})"
        )));
    }
    state
        .store
        .set_avatar(
            id,
            Some(Avatar {
                mime: sniffed.to_owned(),
                bytes: body.to_vec(),
            }),
        )
        .await?;
    state.publish_agent(id).await;
    Ok(Json(views::agent_view(&state, id).await?))
}

/// Removes the avatar (clients fall back to the character avatar).
#[utoipa::path(delete, path = "/v1/agents/{id}/avatar", tag = "agents",
    params(("id" = String, Path, description = "Agent id (UUID)")),
    responses((status = 200, body = AgentView),
        (status = 404, description = "Unknown agent", body = ErrorBody)))]
pub(crate) async fn delete_avatar(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<AgentView> {
    let id = parse_id(&id)?;
    state.store.set_avatar(id, None).await?;
    state.publish_agent(id).await;
    Ok(Json(views::agent_view(&state, id).await?))
}

#[cfg(test)]
mod tests {
    use super::sniff_image;

    #[test]
    fn sniffs_supported_formats() {
        assert_eq!(sniff_image(b"\x89PNG\r\n\x1a\nrest"), Some("image/png"));
        assert_eq!(sniff_image(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
        assert_eq!(sniff_image(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(sniff_image(b"GIF89a.."), Some("image/gif"));
        assert_eq!(sniff_image(b"<svg>"), None);
    }
}
