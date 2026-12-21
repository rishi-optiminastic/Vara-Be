use axum::{async_trait, extract::FromRequestParts, http::request::Parts};
use axum_extra::extract::CookieJar;
use chrono::{NaiveDateTime, Utc};
use serde::Serialize;
use sqlx::FromRow;

use crate::{error::AppError, helpers, session_cookie, state::AppState};

/// Header the FE sends to scope the request to a specific advertiser
/// account when a user has more than one. Takes precedence over the
/// user's persisted active selection so a tab can act on a non-default
/// account without mutating the user's state.
const ACTIVE_ADVERTISER_HEADER: &str = "x-vara-advertiser-id";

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
    /// Which application this session was handed off to: "dsp" or "ssp".
    /// App sessions are bound to one workspace, so a DSP session can't call
    /// SSP endpoints and vice versa.
    pub workspace: Option<String>,
}

impl SessionCtx {
    /// 403 unless this session belongs to the given workspace ("dsp" / "ssp").
    pub fn require_workspace(&self, workspace: &str) -> Result<(), AppError> {
        if self.workspace.as_deref() == Some(workspace) {
            Ok(())
        } else {
            Err(AppError::Forbidden)
        }
    }
}

/// Only independent DSP/SSP application sessions are accepted. A varaads.com
/// login transaction (`sessionType = 'login'`) or a row from the old
/// parent/child design (`'legacy'`) is never valid here, even with a correctly
/// signed cookie. Each app session stands alone: nothing about any other
/// session (the other app's, or a login) is consulted. The extractors below
/// additionally require the workspace that matches the route (dsp / ssp).
const APP_SESSION_ONLY: &str =
    r#"AND s."sessionType" = 'app' AND s."activeWorkspace" IN ('dsp', 'ssp')"#;

#[derive(FromRow)]
struct SessionRow {
    id: String,
    #[sqlx(rename = "expiresAt")]
    expires_at: NaiveDateTime,
    #[sqlx(rename = "userId")]
    user_id: String,
    email: String,
    name: String,
    #[sqlx(rename = "activeWorkspace")]
    active_workspace: Option<String>,
}

pub async fn load_session(state: &AppState, jar: &CookieJar) -> Option<SessionCtx> {
    let token = session_cookie::session_token(jar, &state.auth_secret)?;
    let sql = format!(
        r#"SELECT s.id, s."expiresAt", s."userId", u.email, u.name, s."activeWorkspace"
           FROM session s JOIN "user" u ON u.id = s."userId"
           WHERE s.token = $1 {APP_SESSION_ONLY}"#
    );
    let result = sqlx::query_as::<_, SessionRow>(&sql)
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
        workspace: row.active_workspace,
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
    /// The caller's role on this account: OWNER, ADMIN or MEMBER.
    pub role: String,
}

impl AdvertiserCtx {
    /// The user whose wallet pays for this account (its owner).
    pub fn wallet_owner(&self) -> &str {
        &self.advertiser.user_id
    }

    pub fn can_manage(&self) -> bool {
        matches!(self.role.as_str(), "OWNER" | "ADMIN")
    }
}

#[async_trait]
impl FromRequestParts<AppState> for AdvertiserCtx {
    type Rejection = AppError;
    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        // Which advertising account a request acts for, in order:
        //   1. the `x-vara-advertiser-id` header (the account the page was
        //      showing when the request was made);
        //   2. this sign-in's active account (session."activeAdvertiserId");
        //   3. the user's default account;
        //   4. the user's oldest account.
        // Every step requires an ACTIVE membership on an ACTIVE account. A
        // header naming any other account is refused (403), never ignored.
        let session = SessionCtx::from_request_parts(parts, state).await?;
        session.require_workspace("dsp")?;
        let requested = parts
            .headers
            .get(ACTIVE_ADVERTISER_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(id) = requested {
            let found = helpers::advertiser::find_member(state, &id, &session.user.id).await?;
            let (advertiser, role) = found.ok_or(AppError::Forbidden)?;
            return Ok(Self { session, advertiser, role });
        }
        let found = helpers::advertiser::resolve_active(state, &session).await?;
        // No DSP account at all -> 403 (accounts come only from registering).
        let (advertiser, role) = found.ok_or(AppError::Forbidden)?;
        Ok(Self { session, advertiser, role })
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
        // Publisher endpoints only accept a session handed off to the SSP app.
        session.require_workspace("ssp")?;
        // No SSP account -> 403 (never created implicitly).
        let publisher = helpers::publisher::find_for_user(state, &session.user.id)
            .await?
            .ok_or(AppError::Forbidden)?;
        Ok(Self { session, publisher })
    }
}

/// A signed-in user whose `user.role` is "admin". Checked against the DB on
/// every request, so revoking the role takes effect immediately. This is the
/// only protection for admin operations; the frontend never decides it.
#[derive(Debug, Clone)]
pub struct AdminCtx {
    pub session: SessionCtx,
}

#[async_trait]
impl FromRequestParts<AppState> for AdminCtx {
    type Rejection = AppError;
    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let session = SessionCtx::from_request_parts(parts, state).await?;
        let role: Option<String> = sqlx::query_scalar(r#"SELECT role FROM "user" WHERE id = $1"#)
            .bind(&session.user.id)
            .fetch_optional(&state.db)
            .await?;
        if role.as_deref() != Some("admin") {
            return Err(AppError::Forbidden);
        }
        Ok(Self { session })
    }
}

/// Header carrying `INTERNAL_API_TOKEN` on server-to-server calls (ad server).
pub const INTERNAL_TOKEN_HEADER: &str = "x-internal-token";

/// A trusted internal service (never a browser). The token exists only in this
/// service's secrets and the ad server's; the web app strips the header from
/// browser traffic. With no token configured the endpoints are disabled (503).
#[derive(Debug, Clone, Copy)]
pub struct InternalCaller;

#[async_trait]
impl FromRequestParts<AppState> for InternalCaller {
    type Rejection = AppError;
    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let expected = state.internal_api_token.as_deref().ok_or(AppError::ServiceUnavailable)?;
        let given = parts
            .headers
            .get(INTERNAL_TOKEN_HEADER)
            .and_then(|v| v.to_str().ok())
            .ok_or(AppError::Unauthorized)?;
        if token_matches(given, expected) {
            Ok(Self)
        } else {
            Err(AppError::Forbidden)
        }
    }
}

/// Constant-time comparison: both sides are hashed first, so timing reveals
/// neither the content nor the length of the expected token.
fn token_matches(given: &str, expected: &str) -> bool {
    use hmac::Mac;
    use sha2::Digest;
    let expected_digest = sha2::Sha256::digest(expected.as_bytes());
    let mut mac = match hmac::Hmac::<sha2::Sha256>::new_from_slice(&expected_digest) {
        Ok(mac) => mac,
        Err(_) => return false,
    };
    mac.update(given.as_bytes());
    let mut reference = match hmac::Hmac::<sha2::Sha256>::new_from_slice(&expected_digest) {
        Ok(mac) => mac,
        Err(_) => return false,
    };
    reference.update(expected.as_bytes());
    // verify_slice compares in constant time.
    mac.verify_slice(&reference.finalize().into_bytes()).is_ok()
}

#[cfg(test)]
mod tests {
    use super::token_matches;

    #[test]
    fn token_comparison() {
        let expected = "a-very-long-internal-token-value-0123";
        assert!(token_matches(expected, expected));
        assert!(!token_matches("a-very-long-internal-token-value-0124", expected));
        assert!(!token_matches("short", expected));
        assert!(!token_matches("", expected));
    }
}
