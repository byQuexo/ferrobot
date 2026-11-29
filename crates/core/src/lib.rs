//! Core domain types shared by every ferrobot crate: ids, agents, mail and the
//! daemon <-> runner wire protocol. No I/O and no async runtime, on purpose.

pub mod agent;
pub mod cli;
pub mod connector;
pub mod error;
pub mod mail;
pub mod mention;
pub mod protocol;
pub mod provider;
pub mod question;
pub mod tools;

pub use agent::{
    Agent, AgentId, AgentName, AgentStatus, AvatarCharacter, CharacterBody, CharacterEyes,
};
pub use cli::{Account, Cli, CliSignIn, Install};
pub use connector::{Connector, ConnectorAuth};
pub use error::CoreError;
pub use mail::{MailMessage, MailStatus, Sender, is_reaction};
pub use provider::{Provider, ProviderKind, ThinkingLevel, UpstreamAuth};
pub use tools::ToolGroup;

/// Human-readable project name (also set in the workspace `Cargo.toml` and README).
pub const PROJECT_NAME: &str = "ferrobot";

/// Version of the daemon <-> runner protocol. Bumped on breaking changes.
pub const PROTOCOL_VERSION: u32 = 2;
