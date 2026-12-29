//! Google Ads read-only import: connect an advertiser's Google account,
//! discover their ad accounts, and copy campaigns, ad groups, ads, image
//! assets and 30-day metrics into Varaads.

pub mod accounts;
pub mod client;
pub mod copy;
pub mod copy_map;
pub mod crypto;
pub mod job;
pub mod rows;
pub mod stats;
pub mod stats_save;
pub mod store;
pub mod sync;

use std::sync::Arc;

use client::GoogleAdsClient;
use crypto::TokenCipher;

/// Everything needed to talk to Google; None in AppState when not configured.
pub struct GoogleAds {
    pub client: GoogleAdsClient,
    pub cipher: TokenCipher,
}

fn env_nonempty(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

impl GoogleAds {
    /// Needs GOOGLE_ADS_CLIENT_ID, GOOGLE_ADS_CLIENT_SECRET, GOOGLE_ADS_REDIRECT_URI
    /// and INTEGRATIONS_ENCRYPTION_KEY (32 bytes, base64). The Google endpoints can be
    /// overridden for local tests (GOOGLE_ADS_API_BASE, GOOGLE_OAUTH_*_URL).
    pub fn from_env() -> Option<Arc<Self>> {
        let client_id = env_nonempty("GOOGLE_ADS_CLIENT_ID")?;
        let client_secret = env_nonempty("GOOGLE_ADS_CLIENT_SECRET")?;
        let redirect_uri = env_nonempty("GOOGLE_ADS_REDIRECT_URI")?;
        let key = env_nonempty("INTEGRATIONS_ENCRYPTION_KEY")?;
        let Some(cipher) = TokenCipher::from_base64(&key) else {
            tracing::error!("INTEGRATIONS_ENCRYPTION_KEY must be 32 bytes in base64; Google Ads import disabled");
            return None;
        };
        let client = GoogleAdsClient::new(client::Endpoints {
            api_base: env_nonempty("GOOGLE_ADS_API_BASE")
                .unwrap_or_else(|| "https://googleads.googleapis.com/v26".into()),
            auth_url: env_nonempty("GOOGLE_OAUTH_AUTH_URL")
                .unwrap_or_else(|| "https://accounts.google.com/o/oauth2/v2/auth".into()),
            token_url: env_nonempty("GOOGLE_OAUTH_TOKEN_URL")
                .unwrap_or_else(|| "https://oauth2.googleapis.com/token".into()),
            revoke_url: env_nonempty("GOOGLE_OAUTH_REVOKE_URL")
                .unwrap_or_else(|| "https://oauth2.googleapis.com/revoke".into()),
            client_id,
            client_secret,
            redirect_uri,
            developer_token: env_nonempty("GOOGLE_ADS_DEVELOPER_TOKEN"),
        });
        Some(Arc::new(Self { client, cipher }))
    }
}
