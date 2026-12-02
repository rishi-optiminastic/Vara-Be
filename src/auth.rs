use axum::{async_trait, extract::FromRequestParts, http::request::Parts};
use axum_extra::extract::CookieJar;
use chrono::{NaiveDateTime, Utc};
use serde::Serialize;
use sqlx::FromRow;

use crate::{error::AppError, helpers, state::AppState};

const SESSION_COOKIE_NAME: &str = "better-auth.session_token";
const FALLBACK_COOKIE_NAME: &str = "session_token";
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
    let raw =
        jar.get(SESSION_COOKIE_NAME).or_else(|| jar.get(FALLBACK_COOKIE_NAME))?.value().to_string();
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
        // Active-account resolution order:
        //   1. `x-vara-advertiser-id` header (per-request scoping from the FE)
        //   2. `user.activeAdvertiserId` (the user's persisted selection)
        //   3. oldest advertiser owned by the user (deterministic default)
        //   4. bootstrap a new advertiser on first-ever login
        //
        // Steps 1–3 collapse into a single JOIN in the hot path.
        let jar = CookieJar::from_headers(&parts.headers);
        let raw = jar
            .get(SESSION_COOKIE_NAME)
            .or_else(|| jar.get(FALLBACK_COOKIE_NAME))
            .ok_or(AppError::Unauthorized)?
            .value()
            .to_string();
        let token = extract_token(&raw).to_string();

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
        let row_opt = sqlx::query(
            r#"SELECT
                 s.id              AS session_id,
                 s."expiresAt"     AS expires_at,
                 s."userId"        AS user_id,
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
               WHERE s.token = $1"#,
        )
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
        let session = SessionCtx { user, session_id: row.get("session_id"), expires_at };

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

        // Persisted pointer is missing/stale (or first-ever login). Fall back
        // to the oldest advertiser the user owns; if they own none, bootstrap.
        let owned = helpers::advertiser::list_for_user(state, &session.user.id).await?;
        let advertiser = if let Some(first) = owned.into_iter().next() {
            helpers::advertiser::set_active(state, &session.user.id, &first.id).await?;
            first
        } else {
            helpers::advertiser::bootstrap_first(state, &session.user.id, &session.user.name).await?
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
        let publisher =
            helpers::publisher::get_or_create(state, &session.user.id, &session.user.name).await?;
        Ok(Self { session, publisher })
    }
}
