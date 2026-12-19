//! Meta Ads read-only import: connect an advertiser's Facebook account with
//! the ads_read permission, list their ad accounts, and copy campaigns, ad
//! sets, ads and 30-day metrics into Varaads. Nothing is ever changed on Meta.

pub mod accounts;
pub mod client;
pub mod composio;
pub mod copy;
pub mod copy_groups;
pub mod copy_map;
mod fetch;
pub mod job;
pub mod rows;
pub mod store;
pub mod sync;

use std::sync::Arc;

use client::{MetaClient, Via};
use composio::{Composio, ComposioConfig};

use crate::google_ads::crypto::TokenCipher;

/// Everything needed to talk to Meta; None in AppState when not configured.
pub struct MetaAds {
    pub client: MetaClient,
    pub cipher: TokenCipher,
    /// Where Facebook (or Composio) sends the browser after the login.
    pub redirect_uri: String,
}

fn env_nonempty(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

impl MetaAds {
    /// Needs META_ADS_REDIRECT_URI and INTEGRATIONS_ENCRYPTION_KEY, plus either
    /// COMPOSIO_API_KEY + COMPOSIO_META_AUTH_CONFIG_ID (Composio runs the login)
    /// or META_APP_ID + META_APP_SECRET (Varaads' own Meta app; optional
    /// META_LOGIN_CONFIG_ID for Facebook Login for Business). Composio wins when
    /// both are set. META_GRAPH_VERSION picks the API version; META_GRAPH_BASE,
    /// META_DIALOG_URL and COMPOSIO_API_BASE override endpoints for local tests.
    pub fn from_env() -> Option<Arc<Self>> {
        let redirect_uri = env_nonempty("META_ADS_REDIRECT_URI")?;
        let key = env_nonempty("INTEGRATIONS_ENCRYPTION_KEY")?;
        let Some(cipher) = TokenCipher::from_base64(&key) else {
            tracing::error!("INTEGRATIONS_ENCRYPTION_KEY must be 32 bytes in base64; Meta Ads import disabled");
            return None;
        };
        let version = env_nonempty("META_GRAPH_VERSION").unwrap_or_else(|| "v24.0".into());
        let graph_base = env_nonempty("META_GRAPH_BASE").unwrap_or_else(|| format!("https://graph.facebook.com/{version}"));
        let via = composio_from_env().or_else(|| direct_from_env(&version, &redirect_uri))?;
        Some(Arc::new(Self { client: MetaClient::new(graph_base, via), cipher, redirect_uri }))
    }

    pub fn uses_composio(&self) -> bool {
        matches!(self.client.via, Via::Composio(_))
    }
}

fn composio_from_env() -> Option<Via> {
    let api_key = env_nonempty("COMPOSIO_API_KEY")?;
    let auth_config = env_nonempty("COMPOSIO_META_AUTH_CONFIG_ID")?;
    let base = env_nonempty("COMPOSIO_API_BASE").unwrap_or_else(|| "https://backend.composio.dev/api/v3".into());
    Some(Via::Composio(Composio::new(ComposioConfig { base, api_key, auth_config })))
}

fn direct_from_env(version: &str, redirect_uri: &str) -> Option<Via> {
    Some(Via::Direct(client::Endpoints {
        dialog_url: env_nonempty("META_DIALOG_URL").unwrap_or_else(|| format!("https://www.facebook.com/{version}/dialog/oauth")),
        app_id: env_nonempty("META_APP_ID")?,
        app_secret: env_nonempty("META_APP_SECRET")?,
        redirect_uri: redirect_uri.to_string(),
        login_config_id: env_nonempty("META_LOGIN_CONFIG_ID"),
    }))
}
