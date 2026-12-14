mod config;
mod http;
mod reload;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use rspigot_auth::MojangSessionVerifier;
use std::time::Duration;

use rspigot_proxy_network::{Shared, serve};
use rspigot_proxy_plugins::PluginHub;
use tokio::net::TcpListener;

use crate::config::{DEFAULT, FILE, ProxyFile};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    let root = std::env::args()
        .nth(1)
        .map_or_else(|| PathBuf::from("."), PathBuf::from);
    let path = root.join(FILE);
    if !path.exists() {
        std::fs::write(&path, DEFAULT)
            .with_context(|| format!("cannot write {}", path.display()))?;
        tracing::info!("Wrote a default {}", path.display());
    }
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("cannot read {}", path.display()))?;
    let file = ProxyFile::parse(&text)?;
    let settings = file.settings(&root)?;
    let registry = file.registry()?;
    let listener = TcpListener::bind(&file.bind)
        .await
        .with_context(|| format!("cannot listen on {}", file.bind))?;
    tracing::info!(
        "rspigot-proxy listening on {} (online mode: {}, try: {})",
        file.bind,
        settings.online_mode,
        file.try_order.join(", ")
    );
    let decide_timeout = file
        .plugins
        .as_ref()
        .map_or(Duration::from_secs(1), config::PluginsFile::decide_timeout);
    let shared = Arc::new(Shared::new(
        settings,
        registry,
        MojangSessionVerifier::new(false),
        PluginHub::new(decide_timeout),
    )?);
    if let Some(plugins) = &file.plugins {
        let token = plugins.token(&root)?;
        if token.is_none() && !plugin_bind_is_loopback(&plugins.bind) {
            tracing::warn!(
                "The plugin host listens on {} without a token; set plugins.token_file",
                plugins.bind
            );
        }
        let plugin_listener = TcpListener::bind(&plugins.bind)
            .await
            .with_context(|| format!("cannot listen for plugins on {}", plugins.bind))?;
        let shared = Arc::clone(&shared);
        tokio::spawn(async move {
            if let Err(error) = rspigot_proxy_plugins::serve(plugin_listener, shared, token).await {
                tracing::error!("The plugin host stopped: {error}");
            }
        });
    }
    if let Some(metrics) = &file.metrics {
        let metrics_listener = TcpListener::bind(&metrics.bind)
            .await
            .with_context(|| format!("cannot serve metrics on {}", metrics.bind))?;
        tracing::info!("Metrics and health on http://{}", metrics.bind);
        let shared = Arc::clone(&shared);
        tokio::spawn(async move {
            if let Err(error) = http::serve(metrics_listener, shared).await {
                tracing::error!("The metrics server stopped: {error}");
            }
        });
    }
    shared.enable_admin_commands(file.commands.admin.commands());
    {
        let shared = Arc::clone(&shared);
        let file = file.clone();
        let root = root.clone();
        let path = path.clone();
        tokio::spawn(async move { reload_loop(shared, file, root, path).await });
    }
    tokio::select! {
        result = serve(listener, Arc::clone(&shared)) => result?,
        () = stop_signal() => drain(&shared, None).await,
        requested = shared.stopped() => drain(&shared, requested).await,
    }
    Ok(())
}

async fn hangup_signal(hangup: &mut Option<HangupSignal>) {
    match hangup {
        Some(signal) => {
            if signal.recv().await.is_none() {
                std::future::pending::<()>().await;
            }
        }
        None => std::future::pending().await,
    }
}

#[cfg(unix)]
type HangupSignal = tokio::signal::unix::Signal;

#[cfg(not(unix))]
struct HangupSignal;

#[cfg(not(unix))]
impl HangupSignal {
    async fn recv(&mut self) -> Option<()> {
        None
    }
}

fn listen_for_hangup() -> Option<HangupSignal> {
    #[cfg(unix)]
    {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup()) {
            Ok(hangup) => Some(hangup),
            Err(error) => {
                tracing::error!("Cannot listen for SIGHUP: {error}");
                None
            }
        }
    }
    #[cfg(not(unix))]
    {
        None
    }
}

async fn reload_loop(
    shared: Arc<Shared<MojangSessionVerifier, PluginHub>>,
    mut current: ProxyFile,
    root: PathBuf,
    path: PathBuf,
) {
    let mut hangup = listen_for_hangup();
    loop {
        tokio::select! {
            () = hangup_signal(&mut hangup) => {}
            () = shared.reload_requested() => {}
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                tracing::error!("Reload failed, cannot read {}: {error}", path.display());
                continue;
            }
        };
        match reload::apply(&shared, &current, &text, &root) {
            Ok((next, ignored)) => {
                tracing::info!("Reloaded {}", path.display());
                if !ignored.is_empty() {
                    tracing::warn!(
                        "Changed but needs a restart to take effect: {}",
                        ignored.join(", ")
                    );
                }
                current = next;
            }
            Err(error) => tracing::error!("Reload failed, nothing changed: {error:#}"),
        }
    }
}

fn plugin_bind_is_loopback(bind: &str) -> bool {
    bind.parse::<std::net::SocketAddr>()
        .is_ok_and(|address| address.ip().is_loopback())
}

async fn stop_signal() {
    #[cfg(unix)]
    {
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                .expect("cannot listen for SIGTERM");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

async fn drain<V: Send + Sync + 'static>(shared: &Shared<V, PluginHub>, message: Option<String>) {
    let live = shared.live();
    let message = message.as_deref().unwrap_or(&live.shutdown_message);
    let players = shared.begin_shutdown_to(message, live.shutdown_transfer.as_ref());
    let timeout = live.shutdown_timeout;
    tracing::info!(
        "Stopping: telling {players} players and waiting up to {} s",
        timeout.as_secs()
    );
    let deadline = tokio::time::Instant::now() + timeout;
    while shared.online() > 0 && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let left = shared.online();
    if left > 0 {
        tracing::warn!("Stopped with {left} players still connected");
    } else {
        tracing::info!("Every player left, stopped");
    }
}
