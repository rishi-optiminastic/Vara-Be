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
}

#[async_trait]
impl FromRequestParts<AppState> for AdvertiserCtx {
    type Rejection = AppError;
    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        // Active-account resolution order:
        //   1. `x-vara-advertiser-id` header (per-request scoping from the FE)
        //   2. `user.activeAdvertiserId` (the user's persisted selection)
        //   3. oldest advertiser owned by the user (deterministic default)
        //   4. none owned -> 403 (DSP accounts come only from registration)
        //
        // Steps 1–3 collapse into a single JOIN in the hot path.
        let jar = CookieJar::from_headers(&parts.headers);
        let token = session_cookie::session_token(&jar, &state.auth_secret)
            .ok_or(AppError::Unauthorized)?;

        let requested_advertiser_id: Option<String> = parts
            .headers
            .get(ACTIVE_ADVERTISER_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        // Single round-trip: session+user, the user's persisted active
        // advertiser, AND the header-requested advertiser (if any) — both
        // joined under the ownership predicate so we never resolve to an
        // advertiser the caller doesn't own.
        let sql = format!(
            r#"SELECT
                 s.id              AS session_id,
                 s."expiresAt"     AS expires_at,
                 s."userId"        AS user_id,
                 s."activeWorkspace" AS workspace,
                 u.email           AS email,
                 u.name            AS name,
                 u."activeAdvertiserId" AS active_advertiser_id,
                 req.id            AS req_id,
                 req."projectName" AS req_project_name,
                 req."websiteUrl"  AS req_website_url,
                 req."contactEmail" AS req_contact_email,
                 req."telegramHandle" AS req_telegram_handle,
                 req."discordHandle" AS req_discord_handle,
                 req."businessType" AS req_business_type,
                 req."onboardedAt" AS req_onboarded_at,
                 req."createdAt"   AS req_created_at,
                 req."updatedAt"   AS req_updated_at,
                 act.id            AS act_id,
                 act."projectName" AS act_project_name,
                 act."websiteUrl"  AS act_website_url,
                 act."contactEmail" AS act_contact_email,
                 act."telegramHandle" AS act_telegram_handle,
                 act."discordHandle" AS act_discord_handle,
                 act."businessType" AS act_business_type,
                 act."onboardedAt" AS act_onboarded_at,
                 act."createdAt"   AS act_created_at,
                 act."updatedAt"   AS act_updated_at
               FROM session s
               JOIN "user" u ON u.id = s."userId"
               LEFT JOIN advertiser req
                 ON req.id = $2 AND req."userId" = u.id
               LEFT JOIN advertiser act
                 ON act.id = u."activeAdvertiserId" AND act."userId" = u.id
               WHERE s.token = $1 {APP_SESSION_ONLY}"#
        );
        let row_opt = sqlx::query(&sql)
        .bind(&token)
        .bind(requested_advertiser_id.as_deref().unwrap_or(""))
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::warn!(error = %e, "session+advertiser lookup failed");
            AppError::Unauthorized
        })?;
        let row = row_opt.ok_or(AppError::Unauthorized)?;

        use sqlx::Row;
        let expires_at: NaiveDateTime = row.get("expires_at");
        if expires_at < Utc::now().naive_utc() {
            return Err(AppError::Unauthorized);
        }
        let user = AuthUser {
            id: row.get("user_id"),
            email: row.get("email"),
            name: row.get("name"),
        };
        let session = SessionCtx {
            user,
            session_id: row.get("session_id"),
            expires_at,
            workspace: row.try_get("workspace").ok().flatten(),
        };
        // Advertiser endpoints only accept a session handed off to the DSP app.
        session.require_workspace("dsp")?;

        // If the FE explicitly asked for an advertiser, honour it only when
        // it resolved through the ownership join. Anything else is a 403
        // (silently falling back would let stale FE state read another
        // account's data).
        if requested_advertiser_id.is_some() {
            let req_id: Option<String> = row.try_get("req_id").ok().flatten();
            if let Some(id) = req_id {
                let advertiser = crate::entities::Advertiser {
                    id,
                    user_id: session.user.id.clone(),
                    project_name: row.get("req_project_name"),
                    website_url: row.try_get::<Option<String>, _>("req_website_url").unwrap_or(None),
                    contact_email: row.get("req_contact_email"),
                    telegram_handle: row.get("req_telegram_handle"),
                    discord_handle: row.get("req_discord_handle"),
                    business_type: row.get("req_business_type"),
                    onboarded_at: row.get("req_onboarded_at"),
                    created_at: row.get("req_created_at"),
                    updated_at: row.get("req_updated_at"),
                };
                return Ok(Self { session, advertiser });
            }
            return Err(AppError::Forbidden);
        }

        // No explicit header — use the user's persisted active selection.
        let act_id: Option<String> = row.try_get("act_id").ok().flatten();
        if let Some(id) = act_id {
            let advertiser = crate::entities::Advertiser {
                id,
                user_id: session.user.id.clone(),
                project_name: row.get("act_project_name"),
                website_url: row.try_get::<Option<String>, _>("act_website_url").unwrap_or(None),
                contact_email: row.get("act_contact_email"),
                telegram_handle: row.get("act_telegram_handle"),
                discord_handle: row.get("act_discord_handle"),
                business_type: row.get("act_business_type"),
                onboarded_at: row.get("act_onboarded_at"),
                created_at: row.get("act_created_at"),
                updated_at: row.get("act_updated_at"),
            };
            return Ok(Self { session, advertiser });
        }

        // Persisted pointer is missing/stale. Fall back to the oldest advertiser
        // the user owns. A user with no DSP account gets 403: accounts are only
        // created by registering for the DSP portal, never implicitly.
        let owned = helpers::advertiser::list_for_user(state, &session.user.id).await?;
        let advertiser = if let Some(first) = owned.into_iter().next() {
            helpers::advertiser::set_active(state, &session.user.id, &first.id).await?;
            first
        } else {
            return Err(AppError::Forbidden);
        };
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
