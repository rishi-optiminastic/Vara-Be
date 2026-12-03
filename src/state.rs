use std::sync::Arc;

use sqlx::PgPool;

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    /// BETTER_AUTH_SECRET: verifies Better Auth session cookie signatures.
    pub auth_secret: Arc<str>,
    /// INTERNAL_API_TOKEN for server-to-server endpoints; None disables them.
    pub internal_api_token: Option<Arc<str>>,
}
