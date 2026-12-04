use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use tracing_subscriber::EnvFilter;

use bridge::agent::anthropic::{self, AnthropicClient};
use bridge::agent::chaos::{Chaos, ChaosSwitch};
use bridge::agent::client::Offline;
use bridge::agent::openai::{self, OpenAiClient};
use bridge::agent::{Agent, LlmClient, Policy};
use bridge::app::{App, Clock};
use bridge::domain::catalog::Catalog;
use bridge::store::Store;

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

/// Which model provider to use. Set `BRIDGE_PROVIDER` to choose; otherwise
/// the first key found wins, Anthropic before OpenAI.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Provider {
    Anthropic,
    OpenAi,
}

fn provider() -> anyhow::Result<Option<Provider>> {
    match env("BRIDGE_PROVIDER").map(|p| p.to_lowercase()).as_deref() {
        Some("anthropic" | "claude") => Ok(Some(Provider::Anthropic)),
        Some("openai") => Ok(Some(Provider::OpenAi)),
        Some(other) => anyhow::bail!("BRIDGE_PROVIDER must be anthropic or openai, not {other:?}"),
        None if env("ANTHROPIC_API_KEY").is_some() => Ok(Some(Provider::Anthropic)),
        None if env("OPENAI_API_KEY").is_some() => Ok(Some(Provider::OpenAi)),
        None => Ok(None),
    }
}

/// Builds the real client when a key is set, otherwise runs on fallbacks.
/// Keys are moved into the client and never printed.
fn llm_client() -> anyhow::Result<Arc<dyn LlmClient>> {
    let (provider, key_var) = match provider()? {
        Some(Provider::Anthropic) => (Provider::Anthropic, "ANTHROPIC_API_KEY"),
        Some(Provider::OpenAi) => (Provider::OpenAi, "OPENAI_API_KEY"),
        None => {
            tracing::warn!(
                "no ANTHROPIC_API_KEY or OPENAI_API_KEY set: agent features use their built-in fallbacks"
            );
            return Ok(Arc::new(Offline));
        }
    };
    let Some(key) = env(key_var) else {
        tracing::warn!("{key_var} is not set: agent features use their built-in fallbacks");
        return Ok(Arc::new(Offline));
    };
    let client: Arc<dyn LlmClient> = match provider {
        Provider::Anthropic => {
            let model = env("BRIDGE_MODEL").unwrap_or_else(|| anthropic::DEFAULT_MODEL.to_owned());
            let refusal_fallback = env("BRIDGE_REFUSAL_FALLBACK").is_none_or(|v| v != "off");
            Arc::new(
                AnthropicClient::new(key, model)
                    .context("building the HTTP client")?
                    .with_refusal_fallback(refusal_fallback),
            )
        }
        Provider::OpenAi => {
            let model = env("BRIDGE_MODEL").unwrap_or_else(|| openai::DEFAULT_MODEL.to_owned());
            let mut client = OpenAiClient::new(key, model).context("building the HTTP client")?;
            // Any OpenAI-compatible server: a proxy, Azure, or a local model.
            if let Some(url) = env("OPENAI_BASE_URL") {
                client = client.with_base_url(url.trim_end_matches('/').trim_end_matches("/v1"));
            }
            Arc::new(client)
        }
    };
    tracing::info!(client = %client.label(), "agent connected");
    Ok(client)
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
