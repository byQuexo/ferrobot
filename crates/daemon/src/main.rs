//! `ferrobotd`: the ferrobot daemon binary.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::{Parser, ValueEnum};
use ferrobot_daemon::secrets::SecretStore;
use ferrobot_daemon::{
    AppState, Settings, agent_router, lifecycle, scheduler, storage, supervisor, ui_router,
};
use ferrobot_sandbox::{
    DockerBackend, DockerConfig, FirecrackerBackend, FirecrackerConfig, LocalProcessBackend,
    LocalProcessConfig, SandboxBackend,
};
use ferrobot_store::Store;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Backend {
    /// One container per agent (Docker or Podman socket).
    Docker,
    /// Runner as a host child process. No isolation, development only.
    Local,
    /// One Firecracker microVM per agent. Linux with KVM only.
    Firecracker,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Driver {
    /// Deterministic fake model, no API key needed.
    Mock,
    /// Real models: each agent's provider, or Claude with the daemon's
    /// `ANTHROPIC_API_KEY` for agents without one.
    Claude,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum SecretStoreKind {
    /// The OS keychain (macOS Keychain, Windows Credential Manager, Secret Service).
    Keyring,
    /// `<data dir>/secrets.json` in plaintext (mode 0600). Headless CI only.
    File,
}

impl Driver {
    fn as_str(self) -> &'static str {
        match self {
            Self::Mock => "mock",
            Self::Claude => "claude",
        }
    }
}

/// ferrobot daemon: one computer per agent.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli {
    /// Directory for the database and local sandboxes.
    #[arg(long, env = "FERROBOT_DATA_DIR", default_value = ".ferrobot")]
    data_dir: PathBuf,
    /// UI API address (operator token required). Keep it on loopback.
    #[arg(long, env = "FERROBOT_LISTEN", default_value = "127.0.0.1:7878")]
    listen: SocketAddr,
    /// Agent API address (runner WebSocket, MCP, model proxy; token-authenticated).
    /// With Docker it must be reachable from containers, e.g. 0.0.0.0:7879.
    #[arg(long, env = "FERROBOT_AGENT_LISTEN", default_value = "127.0.0.1:7879")]
    agent_listen: SocketAddr,
    /// Agent API URL as seen from inside a sandbox (derived if omitted).
    #[arg(long, env = "FERROBOT_SANDBOX_DAEMON_URL")]
    sandbox_daemon_url: Option<String>,
    #[arg(long, env = "FERROBOT_BACKEND", value_enum, default_value_t = Backend::Docker)]
    backend: Backend,
    #[arg(long, env = "FERROBOT_DRIVER", value_enum, default_value_t = Driver::Mock)]
    driver: Driver,
    /// Model for agents that set none and whose provider has no default.
    #[arg(long, env = "FERROBOT_MODEL")]
    model: Option<String>,
    /// Runner image for the Docker backend.
    #[arg(
        long,
        env = "FERROBOT_RUNNER_IMAGE",
        default_value = "ferrobot-runner:dev"
    )]
    runner_image: String,
    /// Object storage for snapshot archives: `s3://bucket/prefix` (credentials
    /// and endpoint from `AWS_*`, e.g. Cloudflare R2 via `AWS_ENDPOINT`) or
    /// `file:///dir`. Default: the data directory.
    #[arg(long, env = "FERROBOT_STORAGE_URL")]
    storage_url: Option<String>,
    /// The `firecracker` binary for the Firecracker backend.
    #[arg(long, env = "FERROBOT_FC_BIN", default_value = "firecracker")]
    fc_bin: PathBuf,
    /// Uncompressed guest kernel (`vmlinux`) for the Firecracker backend.
    #[arg(long, env = "FERROBOT_FC_KERNEL")]
    fc_kernel: Option<PathBuf>,
    /// Guest root filesystem (ext4) from `scripts/firecracker/build-rootfs.sh`.
    #[arg(long, env = "FERROBOT_FC_ROOTFS")]
    fc_rootfs: Option<PathBuf>,
    /// The host's IP on the Firecracker bridge: the guests' gateway, where
    /// they reach the agent API.
    #[arg(long, env = "FERROBOT_FC_HOST_IP", default_value_t = FirecrackerConfig::default().host_ip)]
    fc_host_ip: Ipv4Addr,
    /// Host bridge the microVMs' TAP devices join.
    #[arg(long, env = "FERROBOT_FC_BRIDGE", default_value_t = FirecrackerConfig::default().bridge)]
    fc_bridge: String,
    /// Runner entry point for the local backend.
    #[arg(
        long,
        env = "FERROBOT_RUNNER_ENTRY",
        default_value = "runner/dist/index.js"
    )]
    runner_entry: PathBuf,
    /// Seconds before a turn is interrupted and its message retried.
    #[arg(long, env = "FERROBOT_TURN_TIMEOUT", default_value_t = 600)]
    turn_timeout: u64,
    /// Seconds without activity before an agent's sandbox is paused (warm
    /// sleep: memory kept, quick wake; 0 disables). Backends that cannot
    /// pause keep it running until `--idle-timeout`.
    #[arg(long, env = "FERROBOT_WARM_AFTER", default_value_t = 300)]
    warm_after: u64,
    /// Seconds without activity before a sleeping agent's sandbox is moved
    /// to object storage (`--storage-url`; Docker only, 0 disables). A wake
    /// restores it.
    #[arg(long, env = "FERROBOT_ARCHIVE_AFTER", default_value_t = 0)]
    archive_after: u64,
    /// Seconds without activity before an agent's sandbox is stopped (cold
    /// sleep, 0 disables). Messages and routines wake it again.
    #[arg(long, env = "FERROBOT_IDLE_TIMEOUT", default_value_t = 900)]
    idle_timeout: u64,
    /// Default IANA time zone for routines (default: the system's).
    #[arg(long, env = "FERROBOT_TIMEZONE")]
    timezone: Option<String>,
    /// Model proxy upstream for agents without a model provider.
    #[arg(
        long,
        env = "FERROBOT_ANTHROPIC_UPSTREAM",
        default_value = "https://api.anthropic.com"
    )]
    anthropic_upstream: String,
    /// Bearer token for the UI API. Default: generated on first start and
    /// stored in `<data dir>/api-token` (mode 0600).
    #[arg(long, env = "FERROBOT_API_TOKEN", hide_env_values = true)]
    api_token: Option<String>,
    /// Most agents this host keeps; applies to the API and to agents
    /// creating agents.
    #[arg(long, env = "FERROBOT_MAX_AGENTS", default_value_t = ferrobot_daemon::agents::DEFAULT_MAX_AGENTS)]
    max_agents: usize,
    /// Seconds an agent's `create_agent` request waits for the operator's
    /// approval before it counts as declined.
    #[arg(long, env = "FERROBOT_APPROVAL_TIMEOUT", default_value_t = 300)]
    approval_timeout: u64,
    /// The daemon host's `codex` binary, used to sign `codex` providers in
    /// with `ChatGPT` (the sign-in stays on the host, in the secret store).
    #[arg(long, env = "FERROBOT_CODEX_BIN", default_value = "codex")]
    codex_bin: String,
    /// The daemon host's own `claude` CLI, for agents on a Claude Code provider (signed in by the
    /// user with `claude auth login`; ferrobot never touches that login).
    #[arg(long, env = "FERROBOT_CLAUDE_BIN", default_value = "claude")]
    claude_bin: String,
    /// Where API keys, tokens and sign-ins are kept.
    #[arg(long, env = "FERROBOT_SECRET_STORE", value_enum, default_value_t = SecretStoreKind::Keyring)]
    secret_store: SecretStoreKind,
}

#[tokio::main]
#[allow(
    clippy::too_many_lines,
    reason = "startup wiring, one step after another"
)]
async fn main() -> Result<()> {
    let log = ferrobot_daemon::logs::LogRing::default();
    tracing_subscriber::registry()
        .with(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,ferrobot=debug")),
        )
        .with(tracing_subscriber::fmt::layer())
        .with(ferrobot_daemon::logs::layer(log.clone()))
        .init();
    let cli = Cli::parse();

    std::fs::create_dir_all(&cli.data_dir)
        .with_context(|| format!("creating {}", cli.data_dir.display()))?;
    let store = Store::open(cli.data_dir.join("ferrobot.db")).context("opening database")?;
    store.end_open_rooms().await.context("ending old calls")?;

    let secrets = secret_store(&cli);
    let backend = make_backend(&cli, &secrets).await?;
    let api_token = api_token(&cli)?;

    let anthropic_api_key = std::env::var("ANTHROPIC_API_KEY")
        .ok()
        .filter(|k| !k.is_empty());
    if matches!(cli.driver, Driver::Claude) && anthropic_api_key.is_none() {
        tracing::warn!(
            "no ANTHROPIC_API_KEY: agents without a model provider cannot reach a model"
        );
    }
    let sandbox_daemon_url = cli.sandbox_daemon_url.clone().unwrap_or_else(|| {
        let host = match cli.backend {
            Backend::Docker => "host.docker.internal".to_owned(),
            Backend::Local => "127.0.0.1".to_owned(),
            Backend::Firecracker => cli.fc_host_ip.to_string(),
        };
        format!("http://{host}:{}", cli.agent_listen.port())
    });

    let default_timezone = cli
        .timezone
        .clone()
        .unwrap_or_else(scheduler::system_timezone);
    scheduler::Schedule::parse("@daily", &default_timezone)
        .map_err(|e| anyhow::anyhow!("--timezone: {e}"))?;
    let mut settings = Settings::new(sandbox_daemon_url);
    settings.ui_url = browser_url(cli.listen);
    settings.storage =
        storage::open(cli.storage_url.as_deref(), &cli.data_dir).context("--storage-url")?;
    settings.storage_kind = storage::kind(cli.storage_url.as_deref());
    settings.data_dir = std::path::absolute(&cli.data_dir).unwrap_or(cli.data_dir.clone());
    settings.log = log;
    settings.driver = cli.driver.as_str().into();
    settings.anthropic_api_key = anthropic_api_key;
    settings.anthropic_upstream = cli.anthropic_upstream.trim_end_matches('/').to_owned();
    settings.model = cli.model.clone();
    settings.turn_timeout = Duration::from_secs(cli.turn_timeout);
    let after = |secs: u64| (secs > 0).then(|| Duration::from_secs(secs));
    settings.idle_timeout = after(cli.idle_timeout);
    settings.warm_timeout = after(cli.warm_after);
    settings.archive_timeout = after(cli.archive_after);
    // Check often enough that short idle timeouts are honoured promptly.
    if let Some(first) = settings
        .warm_timeout
        .into_iter()
        .chain(settings.idle_timeout)
        .min()
    {
        settings.supervisor_interval =
            (first / 2).clamp(Duration::from_secs(1), Duration::from_secs(15));
    }
    settings.default_timezone = default_timezone;
    settings.api_token = Some(api_token);
    settings.max_agents = cli.max_agents;
    settings.approval_timeout = Duration::from_secs(cli.approval_timeout);
    settings.secrets = secrets;
    settings.codex_bin.clone_from(&cli.codex_bin);
    settings.claude_bin.clone_from(&cli.claude_bin);
    settings.agent_url = browser_url(cli.agent_listen);
    settings.codex_home = ferrobot_daemon::codex::clean_home(cli.data_dir.join("codex"));
    #[cfg(debug_assertions)]
    {
        settings.source_update = std::env::current_exe().ok().and_then(|exe| {
            ferrobot_daemon::update::Source::detect(
                exe,
                Arc::new(ferrobot_daemon::update::Commands),
            )
        });
    }
    let state = AppState::new(store, backend, settings);

    let ui = tokio::net::TcpListener::bind(cli.listen)
        .await
        .with_context(|| format!("binding UI API on {}", cli.listen))?;
    let agents = tokio::net::TcpListener::bind(cli.agent_listen)
        .await
        .with_context(|| format!("binding agent API on {}", cli.agent_listen))?;
    tracing::info!(ui = %cli.listen, agents = %cli.agent_listen, backend = ?cli.backend, driver = ?cli.driver, "ferrobotd listening");

    lifecycle::reconcile(&state).await;
    match state.store.backfill_aliases().await {
        Ok(0) => {}
        Ok(n) => tracing::info!(names = n, "found old names of renamed agents"),
        Err(e) => tracing::warn!(error = %e, "cannot read old names of renamed agents"),
    }
    ferrobot_daemon::connectors::check_local(&state).await;
    tokio::spawn(scheduler::run(state.clone()));
    tokio::spawn(ferrobot_daemon::discord::run(
        state.clone(),
        Duration::from_secs(3),
    ));
    tokio::spawn(supervisor::run(state.clone()));
    tokio::spawn(ferrobot_daemon::cleanup::run(state.clone()));

    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
    tokio::spawn(async move {
        shutdown().await;
        let _ = stop_tx.send(true);
    });
    let stopped = |mut rx: tokio::sync::watch::Receiver<bool>| async move {
        let _ = rx.wait_for(|stop| *stop).await;
    };
    let ui_server =
        axum::serve(ui, ui_router(state.clone())).with_graceful_shutdown(stopped(stop_rx.clone()));
    let agent_server =
        axum::serve(agents, agent_router(state)).with_graceful_shutdown(stopped(stop_rx.clone()));
    // WebSockets never finish on their own: after a grace period, leaving `main`
    // drops them and runners reconnect to the next daemon.
    let grace = async {
        stopped(stop_rx).await;
        tokio::time::sleep(SHUTDOWN_GRACE).await;
        tracing::info!("closing remaining connections");
    };
    tokio::select! {
        result = async { tokio::try_join!(ui_server, agent_server) } => {
            result.context("server error")?;
        }
        () = grace => {}
    }
    tracing::info!("bye");
    Ok(())
}

/// The operator token: from `--api-token`, else the token file (created on first start).
fn api_token(cli: &Cli) -> Result<String> {
    if let Some(token) = cli.api_token.as_deref().filter(|t| !t.is_empty()) {
        ferrobot_daemon::auth::validate(token).map_err(|e| anyhow::anyhow!("--api-token: {e}"))?;
        return Ok(token.to_owned());
    }
    let token = ferrobot_daemon::auth::load_or_create(&cli.data_dir).context("API token file")?;
    tracing::info!(
        file = %ferrobot_daemon::auth::token_path(&cli.data_dir).display(),
        "UI API token (send as `Authorization: Bearer <token>`)"
    );
    Ok(token)
}

/// The configured secret store.
fn secret_store(cli: &Cli) -> SecretStore {
    match cli.secret_store {
        SecretStoreKind::Keyring => {
            if let Err(e) = SecretStore::check_keyring() {
                tracing::warn!(
                    error = %e,
                    "OS keychain unavailable: provider API keys cannot be stored \
                     (use --secret-store file on headless CI hosts)"
                );
            }
            SecretStore::Keyring
        }
        SecretStoreKind::File => {
            let path = cli.data_dir.join("secrets.json");
            tracing::warn!(file = %path.display(), "provider API keys are stored in PLAINTEXT (--secret-store file); for headless CI only");
            SecretStore::file(path)
        }
    }
}

async fn make_backend(cli: &Cli, secrets: &SecretStore) -> Result<Arc<dyn SandboxBackend>> {
    let backend: Arc<dyn SandboxBackend> = match cli.backend {
        Backend::Docker => {
            let docker = DockerBackend::connect(DockerConfig {
                image: cli.runner_image.clone(),
                snapshot_store: Some(
                    storage::open(cli.storage_url.as_deref(), &cli.data_dir)
                        .context("--storage-url")?,
                ),
                archive_key: storage::archive_key(cli.storage_url.as_deref(), secrets)
                    .await
                    .map_err(|e| anyhow::anyhow!("--storage-url: {e}"))?,
                accept_plaintext: storage::is_local(cli.storage_url.as_deref()),
                owner: image_owner(&cli.data_dir),
                ..DockerConfig::default()
            })?;
            // Keep running without an engine: /v1/health tells the app, which asks for Docker.
            if let Err(e) = docker.ping().await {
                tracing::error!(error = %e, "Docker/Podman engine not reachable; agents cannot start until it runs");
            }
            let docker = Arc::new(docker);
            tokio::spawn({
                let docker = docker.clone();
                async move { docker.prefetch_image().await }
            });
            docker
        }
        Backend::Firecracker => {
            let firecracker = FirecrackerBackend::new(FirecrackerConfig {
                firecracker_bin: cli.fc_bin.clone(),
                kernel: cli.fc_kernel.clone().unwrap_or_default(),
                rootfs: cli.fc_rootfs.clone().unwrap_or_default(),
                state_dir: cli.data_dir.join("vms"),
                host_ip: cli.fc_host_ip,
                bridge: cli.fc_bridge.clone(),
                ..FirecrackerConfig::default()
            });
            firecracker.check_kvm().context(
                "--backend firecracker runs on Linux with KVM only; use --backend docker here",
            )?;
            anyhow::ensure!(
                cli.fc_kernel.is_some() && cli.fc_rootfs.is_some(),
                "--backend firecracker needs --fc-kernel and --fc-rootfs"
            );
            Arc::new(firecracker)
        }
        Backend::Local => {
            let entry = std::fs::canonicalize(&cli.runner_entry).with_context(|| {
                format!(
                    "runner entry {} not found; build it with `npm --prefix runner run build`",
                    cli.runner_entry.display()
                )
            })?;
            tracing::warn!("local backend: agents run as host processes WITHOUT isolation");
            Arc::new(LocalProcessBackend::new(LocalProcessConfig {
                root: cli.data_dir.join("sandboxes"),
                runner_cmd: vec!["node".into(), entry.display().to_string()],
            })?)
        }
    };
    if !matches!(cli.backend, Backend::Local) && cli.agent_listen.ip().is_loopback() {
        tracing::warn!(
            "agent API listens on loopback; sandboxes cannot reach it. \
             Use --agent-listen 0.0.0.0:{} (token-authenticated)",
            cli.agent_listen.port()
        );
    }
    Ok(backend)
}

const SHUTDOWN_GRACE: Duration = Duration::from_secs(3);

async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { () = ctrl_c => {}, () = term => {} }
}

/// How a browser on this computer reaches a listener (OAuth redirects).
fn browser_url(listen: SocketAddr) -> String {
    let ip = if listen.ip().is_unspecified() {
        Ipv4Addr::LOCALHOST.into()
    } else {
        listen.ip()
    };
    format!("http://{}", SocketAddr::new(ip, listen.port()))
}

/// Names this daemon's CLI images after its data dir, so daemons on one engine keep their own.
fn image_owner(data_dir: &std::path::Path) -> String {
    use sha2::Digest as _;
    let hash = sha2::Sha256::digest(data_dir.to_string_lossy().as_bytes());
    u32::from_be_bytes([hash[0], hash[1], hash[2], hash[3]]).to_string()
}
