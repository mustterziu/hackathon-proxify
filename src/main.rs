use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use tracing_subscriber::EnvFilter;

use bridge::agent::anthropic::{AnthropicClient, DEFAULT_MODEL};
use bridge::agent::chaos::{Chaos, ChaosSwitch};
use bridge::agent::client::Offline;
use bridge::agent::{Agent, LlmClient, Policy};
use bridge::app::{App, Clock};
use bridge::domain::catalog::Catalog;
use bridge::store::Store;

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

/// Picks the real client when a key is set, otherwise runs on fallbacks.
/// The key is moved into the client and never printed.
fn llm_client() -> anyhow::Result<Arc<dyn LlmClient>> {
    let Some(key) = env("ANTHROPIC_API_KEY") else {
        tracing::warn!("ANTHROPIC_API_KEY is not set: agent features use their built-in fallbacks");
        return Ok(Arc::new(Offline));
    };
    let model = env("BRIDGE_MODEL").unwrap_or_else(|| DEFAULT_MODEL.to_owned());
    let refusal_fallback = env("BRIDGE_REFUSAL_FALLBACK").is_none_or(|v| v != "off");
    let client = AnthropicClient::new(key, model)
        .context("building the HTTP client")?
        .with_refusal_fallback(refusal_fallback);
    tracing::info!(client = %client.label(), "agent connected");
    Ok(Arc::new(client))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "bridge=info,tower_http=info".into()),
        )
        .init();

    let addr: SocketAddr = env("BRIDGE_ADDR")
        .unwrap_or_else(|| "127.0.0.1:3000".into())
        .parse()
        .context("BRIDGE_ADDR must look like 127.0.0.1:3000")?;
    let db = env("BRIDGE_DB").unwrap_or_else(|| "bridge.db".into());

    let mut policy = Policy::default();
    if let Some(secs) = env("BRIDGE_LLM_TIMEOUT_SECS") {
        policy.timeout = Duration::from_secs(
            secs.parse()
                .context("BRIDGE_LLM_TIMEOUT_SECS must be a number")?,
        );
    }

    let chaos = ChaosSwitch::default();
    let client: Arc<dyn LlmClient> = Arc::new(Chaos::new(llm_client()?, chaos.clone()));
    let app = App {
        catalog: Arc::new(Catalog::builtin().context("loading the skill catalog")?),
        store: Store::open(std::path::Path::new(&db))
            .with_context(|| format!("opening the database at {db}"))?,
        agent: Arc::new(Agent::new(client, policy)),
        chaos,
        clock: Clock::default(),
    };

    let router = bridge::web::router(app);
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("binding {addr}"))?;
    tracing::info!("Bridge is running on http://{addr}");
    axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
