//! Database access for the Meta Ads connection, sign-in states and ad
//! accounts. The encrypted token is only ever read here, never returned by an API.

use sqlx::{PgPool, Row};

use super::rows::Account;
use crate::{error::AppResult, helpers::cuid};

pub struct Connection {
    pub id: String,
    pub token_enc: String,
}

/// Who started a sign-in, and (for Composio) the connection it created.
pub struct Pending {
    pub advertiser: String,
    pub user: String,
    pub composio_account: Option<String>,
}

/// Remembers a sign-in attempt for 10 minutes. Expired attempts are cleared.
pub async fn save_state(db: &PgPool, hash: &str, p: &Pending) -> AppResult<()> {
    sqlx::query(r#"DELETE FROM meta_ads_oauth_state WHERE "expiresAt" < NOW()"#).execute(db).await?;
    sqlx::query(
        r#"INSERT INTO meta_ads_oauth_state ("stateHash", "advertiserId", "userId", "composioAccountId", "expiresAt")
           VALUES ($1, $2, $3, $4, NOW() + INTERVAL '10 minutes')"#,
    )
    .bind(hash)
    .bind(&p.advertiser)
    .bind(&p.user)
    .bind(&p.composio_account)
    .execute(db)
    .await?;
    Ok(())
}

/// Uses up a sign-in attempt (single use).
pub async fn take_state(db: &PgPool, hash: &str) -> AppResult<Option<Pending>> {
    let row = sqlx::query(
        r#"DELETE FROM meta_ads_oauth_state WHERE "stateHash" = $1 AND "expiresAt" > NOW()
           RETURNING "advertiserId", "userId", "composioAccountId""#,
    )
    .bind(hash)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|r| Pending { advertiser: r.get(0), user: r.get(1), composio_account: r.get(2) }))
}

pub struct NewConnection<'a> {
    pub advertiser: &'a str,
    pub user: &'a str,
    pub meta_user: (Option<&'a str>, Option<&'a str>),
    pub token_enc: &'a str,
    pub expires_in: Option<i64>,
}

/// Saves (or replaces) the advertiser's Meta connection and marks it active.
pub async fn upsert_connection(db: &PgPool, c: NewConnection<'_>) -> AppResult<String> {
    let id: String = sqlx::query_scalar(
        r#"INSERT INTO meta_ads_connection (id, "advertiserId", "metaUserId", "metaUserName", "accessTokenEnc",
                                            "tokenExpiresAt", scope, status, "connectedByUserId")
           VALUES ($1, $2, $3, $4, $5, NOW() + make_interval(secs => $6), $7, 'ACTIVE', $8)
           ON CONFLICT ("advertiserId") DO UPDATE SET "metaUserId" = EXCLUDED."metaUserId",
             "metaUserName" = EXCLUDED."metaUserName", "accessTokenEnc" = EXCLUDED."accessTokenEnc",
             "tokenExpiresAt" = EXCLUDED."tokenExpiresAt", scope = EXCLUDED.scope, status = 'ACTIVE',
             "lastError" = NULL, "connectedByUserId" = EXCLUDED."connectedByUserId", "updatedAt" = NOW()
           RETURNING id"#,
    )
    .bind(cuid())
    .bind(c.advertiser)
    .bind(c.meta_user.0)
    .bind(c.meta_user.1)
    .bind(c.token_enc)
    .bind(c.expires_in.map(|s| s as f64))
    .bind(super::client::SCOPE)
    .bind(c.user)
    .fetch_one(db)
    .await?;
    Ok(id)
}

/// The active connection, unless its token has expired (then it's marked
/// for reconnecting and None is returned).
pub async fn load_connection(db: &PgPool, advertiser: &str) -> AppResult<Option<Connection>> {
    let row = sqlx::query(
        r#"SELECT id, "accessTokenEnc", ("tokenExpiresAt" IS NOT NULL AND "tokenExpiresAt" < NOW())
           FROM meta_ads_connection WHERE "advertiserId" = $1 AND status = 'ACTIVE'"#,
    )
    .bind(advertiser)
    .fetch_optional(db)
    .await?;
    let Some(r) = row else { return Ok(None) };
    if r.get::<bool, _>(2) {
        mark_needs_reconnect(db, &r.get::<String, _>(0)).await?;
        return Ok(None);
    }
    Ok(Some(Connection { id: r.get(0), token_enc: r.get(1) }))
}

/// Meta said the token is gone: imports stop until the advertiser reconnects.
pub async fn mark_needs_reconnect(db: &PgPool, connection: &str) -> AppResult<()> {
    sqlx::query(
        r#"UPDATE meta_ads_connection SET status = 'NEEDS_RECONNECT',
             "lastError" = 'Meta access was removed or expired. Reconnect Meta Ads.', "updatedAt" = NOW()
           WHERE id = $1"#,
    )
    .bind(connection)
    .execute(db)
    .await?;
    Ok(())
}

/// Removes the connection and everything imported through it. Returns the
/// encrypted token (if any) so the caller can remove Varaads' access on Meta.
pub async fn delete_connection(db: &PgPool, advertiser: &str) -> AppResult<Option<String>> {
    let enc = sqlx::query_scalar(
        r#"DELETE FROM meta_ads_connection WHERE "advertiserId" = $1 RETURNING "accessTokenEnc""#,
    )
    .bind(advertiser)
    .fetch_optional(db)
    .await?;
    Ok(enc)
}

/// Replaces the account list. Accounts still reachable keep their import
/// choice and data; accounts no longer reachable are removed.
pub async fn replace_accounts(db: &PgPool, connection: &str, found: &[Account]) -> AppResult<()> {
    let rows: Vec<serde_json::Value> = found
        .iter()
        .map(|a| {
            serde_json::json!({ "id": cuid(), "accountId": a.account_id, "name": a.name, "currency": a.currency,
                "tz": a.time_zone, "status": a.status, "business": a.business })
        })
        .collect();
    let mut tx = db.begin().await?;
    sqlx::query(
        r#"INSERT INTO meta_ads_account (id, "connectionId", "accountId", name, "currencyCode", "timeZone",
                                         "accountStatus", "businessName")
           SELECT r.id, $1, r."accountId", r.name, r.currency, r.tz, r.status, r.business
           FROM jsonb_to_recordset($2) AS r(id text, "accountId" text, name text, currency text, tz text,
                                            status text, business text)
           ON CONFLICT ("connectionId", "accountId") DO UPDATE SET name = EXCLUDED.name,
             "currencyCode" = EXCLUDED."currencyCode", "timeZone" = EXCLUDED."timeZone",
             "accountStatus" = EXCLUDED."accountStatus", "businessName" = EXCLUDED."businessName""#,
    )
    .bind(connection)
    .bind(serde_json::Value::Array(rows))
    .execute(&mut *tx)
    .await?;
    let keep: Vec<String> = found.iter().map(|a| a.account_id.clone()).collect();
    sqlx::query(r#"DELETE FROM meta_ads_account WHERE "connectionId" = $1 AND NOT ("accountId" = ANY($2))"#)
        .bind(connection)
        .bind(&keep)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
