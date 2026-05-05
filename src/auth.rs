use axum::{
    async_trait,
    extract::FromRequestParts,
    http::request::Parts,
};
use axum_extra::extract::CookieJar;
use chrono::{NaiveDateTime, Utc};
use serde::Serialize;
use sqlx::FromRow;

use crate::{error::AppError, helpers, state::AppState};

const SESSION_COOKIE_NAME: &str = "better-auth.session_token";
const FALLBACK_COOKIE_NAME: &str = "session_token";

#[derive(Debug, Clone, Serialize)]
pub struct AuthUser {
    pub id: String,
    pub email: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct SessionCtx {
    pub user: AuthUser,
    pub session_id: String,
    pub expires_at: NaiveDateTime,
}

/// Better Auth signs cookies as `<token>.<signature>`. We split on the first
/// '.', take the token part, and look it up in the `session` table. The token
/// itself is a random secret; verifying its presence + non-expiry is a
/// sufficient auth check for our trust boundary.
fn extract_token(raw: &str) -> &str {
    raw.split_once('.').map(|(t, _)| t).unwrap_or(raw)
}

#[derive(FromRow)]
struct SessionRow {
    id: String,
    #[sqlx(rename = "expiresAt")]
    expires_at: NaiveDateTime,
    #[sqlx(rename = "userId")]
    user_id: String,
    email: String,
    name: String,
}

pub async fn load_session(state: &AppState, jar: &CookieJar) -> Option<SessionCtx> {
    let raw = jar
        .get(SESSION_COOKIE_NAME)
        .or_else(|| jar.get(FALLBACK_COOKIE_NAME))?
        .value()
        .to_string();
    let token = extract_token(&raw).to_string();
    let result = sqlx::query_as::<_, SessionRow>(
        r#"SELECT s.id, s."expiresAt", s."userId", u.email, u.name
           FROM session s JOIN "user" u ON u.id = s."userId"
           WHERE s.token = $1"#,
    )
    .bind(&token)
    .fetch_optional(&state.db)
    .await;
    let row = match result {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(error = %e, "session lookup failed");
            return None;
        }
    };
    let row = row?;
    if row.expires_at < Utc::now().naive_utc() {
        return None;
    }
    Some(SessionCtx {
        user: AuthUser { id: row.user_id, email: row.email, name: row.name },
        session_id: row.id,
        expires_at: row.expires_at,
    })
}

#[async_trait]
impl FromRequestParts<AppState> for SessionCtx {
    type Rejection = AppError;
    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let jar = CookieJar::from_headers(&parts.headers);
        load_session(state, &jar).await.ok_or(AppError::Unauthorized)
    }
}

#[derive(Debug, Clone)]
pub struct AdvertiserCtx {
    pub session: SessionCtx,
    pub advertiser: crate::entities::Advertiser,
}

#[async_trait]
impl FromRequestParts<AppState> for AdvertiserCtx {
    type Rejection = AppError;
    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let session = SessionCtx::from_request_parts(parts, state).await?;
        let advertiser =
            helpers::advertiser::get_or_create(state, &session.user.id, &session.user.name).await?;
        Ok(Self { session, advertiser })
    }
}

#[derive(Debug, Clone)]
pub struct PublisherCtx {
    pub session: SessionCtx,
    pub publisher: crate::entities::Publisher,
}

#[async_trait]
impl FromRequestParts<AppState> for PublisherCtx {
    type Rejection = AppError;
    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let session = SessionCtx::from_request_parts(parts, state).await?;
        let publisher =
            helpers::publisher::get_or_create(state, &session.user.id, &session.user.name).await?;
        Ok(Self { session, publisher })
    }
}
