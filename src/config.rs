use std::env;

#[derive(Clone, Debug)]
pub struct Config {
    pub database_url: String,
    pub better_auth_secret: String,
    pub bind_addr: String,
    pub allowed_origins: Vec<String>,
    pub internal_api_token: Option<String>,
}

/// Production web origins. Browsers normally reach the API through the web
/// app's same-origin /api proxy; CORS only matters for direct calls.
const PRODUCTION_ORIGINS: [&str; 3] =
    ["https://varaads.com", "https://dsp.varaads.com", "https://ssp.varaads.com"];
/// Shortest INTERNAL_API_TOKEN accepted; anything shorter is treated as unset.
const MIN_INTERNAL_TOKEN_LEN: usize = 32;

impl Config {
    pub fn from_env() -> Self {
        // Origins come from ALLOWED_ORIGINS (comma-separated) if set, else
        // NEXT_PUBLIC_APP_URL, with the production web origin always included.
        let mut origins: Vec<String> = env::var("ALLOWED_ORIGINS")
            .ok()
            .or_else(|| env::var("NEXT_PUBLIC_APP_URL").ok())
            .unwrap_or_else(|| "http://localhost:3000".to_string())
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        for origin in PRODUCTION_ORIGINS {
            if !origins.iter().any(|o| o == origin) {
                origins.push(origin.to_string());
            }
        }

        // Prefer the direct (non-pooled) URL when present — sqlx uses
        // prepared statements which Neon's pooler (PgBouncer in transaction
        // mode) doesn't reliably support, causing PoolTimedOut on cold start.
        let database_url = env::var("DIRECT_URL")
            .or_else(|_| env::var("DATABASE_URL"))
            .expect("DATABASE_URL or DIRECT_URL is required");

        Self {
            database_url,
            better_auth_secret: env::var("BETTER_AUTH_SECRET")
                .unwrap_or_else(|_| "dev-secret-replace-me-32-chars-long".to_string()),
            bind_addr: env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8000".to_string()),
            allowed_origins: origins,
            internal_api_token: internal_api_token(),
        }
    }
}

fn internal_api_token() -> Option<String> {
    let token = env::var("INTERNAL_API_TOKEN").ok()?.trim().to_string();
    if token.len() < MIN_INTERNAL_TOKEN_LEN {
        tracing::warn!("INTERNAL_API_TOKEN is shorter than 32 chars; internal endpoints disabled");
        return None;
    }
    Some(token)
}
