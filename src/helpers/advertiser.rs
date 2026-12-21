//! Advertising accounts: one login can own (or be a member of) many
//! accounts. Membership lives in `advertiser_member`; `advertiser.userId` is
//! the owner, whose wallet pays for the account. Handlers always work on one
//! already-resolved account id.

use sqlx::FromRow;

use crate::{
    auth::SessionCtx,
    entities::Advertiser,
    error::{AppError, AppResult},
    helpers,
    state::AppState,
};

/// An account the caller may use, with their role on it.
#[derive(Debug, Clone, FromRow)]
pub struct MemberAccount {
    #[sqlx(flatten)]
    pub advertiser: Advertiser,
    pub role: String,
}

const MEMBER_JOIN: &str = r#"FROM advertiser a
    JOIN advertiser_member m ON m."advertiserId" = a.id AND m."userId" = $1 AND m.status = 'ACTIVE'
    WHERE a.status = 'ACTIVE'"#;

/// Every active account the user may use, oldest first.
pub async fn list_for_user(state: &AppState, user_id: &str) -> AppResult<Vec<MemberAccount>> {
    let sql = format!(r#"SELECT a.*, m.role {MEMBER_JOIN} ORDER BY a."createdAt" ASC, a.id"#);
    Ok(sqlx::query_as::<_, MemberAccount>(&sql).bind(user_id).fetch_all(&state.db).await?)
}

/// The account, only if the user is an active member of it. None must be
/// treated as 403/404, never as "fall back to another account".
pub async fn find_member(
    state: &AppState,
    advertiser_id: &str,
    user_id: &str,
) -> AppResult<Option<(Advertiser, String)>> {
    let sql = format!(r#"SELECT a.*, m.role {MEMBER_JOIN} AND a.id = $2"#);
    let row = sqlx::query_as::<_, MemberAccount>(&sql)
        .bind(user_id)
        .bind(advertiser_id)
        .fetch_optional(&state.db)
        .await?;
    Ok(row.map(|r| (r.advertiser, r.role)))
}

/// True when this DSP sign-in's user is still an active member of the account
/// an OAuth connect was started for (Google and Meta callbacks).
pub async fn still_member(state: &AppState, session: &SessionCtx, advertiser_id: &str) -> AppResult<bool> {
    if session.require_workspace("dsp").is_err() {
        return Ok(false);
    }
    Ok(find_member(state, advertiser_id, &session.user.id).await?.is_some())
}

/// This sign-in's account: the session's active account, else the user's
/// default, else their oldest account. One query; membership is required.
pub async fn resolve_active(
    state: &AppState,
    session: &SessionCtx,
) -> AppResult<Option<(Advertiser, String)>> {
    let sql = format!(
        r#"SELECT a.*, m.role {MEMBER_JOIN}
           ORDER BY (a.id = (SELECT "activeAdvertiserId" FROM session WHERE id = $2)) IS TRUE DESC,
                    (a.id = (SELECT "defaultAdvertiserId" FROM "user" WHERE id = $1)) IS TRUE DESC,
                    a."createdAt" ASC, a.id
           LIMIT 1"#
    );
    let row = sqlx::query_as::<_, MemberAccount>(&sql)
        .bind(&session.user.id)
        .bind(&session.session_id)
        .fetch_optional(&state.db)
        .await?;
    Ok(row.map(|r| (r.advertiser, r.role)))
}

/// Trimmed account name, 1–80 characters.
pub fn clean_name(name: &str) -> AppResult<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(AppError::Validation("Account name must be 1–80 characters".into()));
    }
    Ok(name.to_string())
}

pub struct NewAccount<'a> {
    pub user_id: &'a str,
    pub session_id: &'a str,
    pub name: &'a str,
    pub website_url: Option<&'a str>,
}

/// Creates an advertising account in one transaction: the account, the
/// caller's OWNER membership, the caller's wallet if they have none (never a
/// second one), and makes it this sign-in's active account. Nothing is copied
/// from other accounts.
pub async fn create_for_user(state: &AppState, n: NewAccount<'_>) -> AppResult<Advertiser> {
    let name = clean_name(n.name)?;
    let id = helpers::cuid();
    let mut tx = state.db.begin().await?;
    let row = sqlx::query_as::<_, Advertiser>(
        r#"INSERT INTO advertiser (id, "userId", "projectName", "websiteUrl", "createdAt", "updatedAt")
           VALUES ($1, $2, $3, $4, NOW(), NOW()) RETURNING *"#,
    )
    .bind(&id)
    .bind(n.user_id)
    .bind(&name)
    .bind(n.website_url)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        r#"INSERT INTO advertiser_member (id, "advertiserId", "userId", role, status)
           VALUES ($1, $2, $3, 'OWNER', 'ACTIVE')"#,
    )
    .bind(format!("mem_{id}"))
    .bind(&id)
    .bind(n.user_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        r#"INSERT INTO wallet (id, "userId", currency, "createdAt", "updatedAt")
           VALUES ($1, $2, 'INR', NOW(), NOW()) ON CONFLICT ("userId", currency) DO NOTHING"#,
    )
    .bind(helpers::cuid())
    .bind(n.user_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(r#"UPDATE session SET "activeAdvertiserId" = $1 WHERE id = $2 AND "userId" = $3"#)
        .bind(&id)
        .bind(n.session_id)
        .bind(n.user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(r#"UPDATE "user" SET "defaultAdvertiserId" = $1 WHERE id = $2 AND "defaultAdvertiserId" IS NULL"#)
        .bind(&id)
        .bind(n.user_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(row)
}

/// Makes the account this sign-in's active account. Caller has checked
/// membership.
pub async fn set_session_active(state: &AppState, session: &SessionCtx, advertiser_id: &str) -> AppResult<()> {
    sqlx::query(r#"UPDATE session SET "activeAdvertiserId" = $1 WHERE id = $2 AND "userId" = $3"#)
        .bind(advertiser_id)
        .bind(&session.session_id)
        .bind(&session.user.id)
        .execute(&state.db)
        .await?;
    Ok(())
}

/// The account new sign-ins open. Caller has checked membership.
pub async fn set_default(state: &AppState, user_id: &str, advertiser_id: &str) -> AppResult<()> {
    sqlx::query(r#"UPDATE "user" SET "defaultAdvertiserId" = $1, "updatedAt" = NOW() WHERE id = $2"#)
        .bind(advertiser_id)
        .bind(user_id)
        .execute(&state.db)
        .await?;
    Ok(())
}

pub async fn rename(state: &AppState, advertiser_id: &str, name: &str) -> AppResult<Advertiser> {
    let name = clean_name(name)?;
    let row = sqlx::query_as::<_, Advertiser>(
        r#"UPDATE advertiser SET "projectName" = $2, "updatedAt" = NOW() WHERE id = $1 RETURNING *"#,
    )
    .bind(advertiser_id)
    .bind(&name)
    .fetch_one(&state.db)
    .await?;
    Ok(row)
}
