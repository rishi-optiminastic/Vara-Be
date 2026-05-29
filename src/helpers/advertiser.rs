//! Multi-account helpers: a single Vara user can own many advertiser
//! accounts (one login, many ad accounts — Google-Ads style). Resolution
//! goes through these helpers; handlers always operate on a single
//! already-resolved advertiser id.

use crate::{entities::Advertiser, error::AppResult, helpers, state::AppState};

pub async fn list_for_user(state: &AppState, user_id: &str) -> AppResult<Vec<Advertiser>> {
    let rows = sqlx::query_as::<_, Advertiser>(
        r#"SELECT * FROM advertiser WHERE "userId" = $1 ORDER BY "createdAt" ASC"#,
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await?;
    Ok(rows)
}

/// Fetch an advertiser only if it belongs to `user_id`. Returns None when
/// the caller doesn't own it — callers must treat that as 404/403 rather
/// than silently falling back to a different account.
pub async fn find_owned(
    state: &AppState,
    advertiser_id: &str,
    user_id: &str,
) -> AppResult<Option<Advertiser>> {
    let row = sqlx::query_as::<_, Advertiser>(
        r#"SELECT * FROM advertiser WHERE id = $1 AND "userId" = $2"#,
    )
    .bind(advertiser_id)
    .bind(user_id)
    .fetch_optional(&state.db)
    .await?;
    Ok(row)
}

pub async fn create_for_user(
    state: &AppState,
    user_id: &str,
    project_name: &str,
) -> AppResult<Advertiser> {
    let id = helpers::cuid();
    let name = if project_name.is_empty() { "Untitled account" } else { project_name };
    let row = sqlx::query_as::<_, Advertiser>(
        r#"INSERT INTO advertiser (id, "userId", "projectName", "contractAddrs", "createdAt", "updatedAt")
           VALUES ($1, $2, $3, '{}', NOW(), NOW())
           RETURNING *"#,
    )
    .bind(&id)
    .bind(user_id)
    .bind(name)
    .fetch_one(&state.db)
    .await?;
    Ok(row)
}

/// Persist the user's active advertiser selection. Caller MUST verify
/// ownership first (we don't recheck here — keep the query cheap on the
/// hot switch path). The schema's FK + uniqueness on `activeAdvertiserId`
/// prevents pointing at someone else's row from succeeding silently in
/// practice, but ownership is still the caller's responsibility.
pub async fn set_active(
    state: &AppState,
    user_id: &str,
    advertiser_id: &str,
) -> AppResult<()> {
    sqlx::query(r#"UPDATE "user" SET "activeAdvertiserId" = $1, "updatedAt" = NOW() WHERE id = $2"#)
        .bind(advertiser_id)
        .bind(user_id)
        .execute(&state.db)
        .await?;
    Ok(())
}

/// First-login bootstrap: create the user's initial advertiser and mark
/// it active. Used by `AdvertiserCtx` when a session has no accounts yet.
pub async fn bootstrap_first(
    state: &AppState,
    user_id: &str,
    fallback_name: &str,
) -> AppResult<Advertiser> {
    let project_name = if fallback_name.is_empty() { "My Project" } else { fallback_name };
    let adv = create_for_user(state, user_id, project_name).await?;
    set_active(state, user_id, &adv.id).await?;
    Ok(adv)
}
