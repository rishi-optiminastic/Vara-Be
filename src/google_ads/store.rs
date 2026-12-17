//! Database access for the Google Ads connection, sign-in states and accounts.
//! The encrypted refresh token is only ever read here, never returned by an API.

use sqlx::{PgPool, Row};

use crate::{error::AppResult, helpers::cuid};

pub struct Connection {
    pub id: String,
    pub token_enc: String,
}

/// Remembers a sign-in attempt for 10 minutes. Expired attempts are cleared.
pub async fn save_state(db: &PgPool, hash: &str, advertiser: &str, user: &str, verifier: &str) -> AppResult<()> {
    sqlx::query(r#"DELETE FROM google_ads_oauth_state WHERE "expiresAt" < NOW()"#).execute(db).await?;
    sqlx::query(
        r#"INSERT INTO google_ads_oauth_state ("stateHash", "advertiserId", "userId", "codeVerifier", "expiresAt")
           VALUES ($1, $2, $3, $4, NOW() + INTERVAL '10 minutes')"#,
    )
    .bind(hash)
    .bind(advertiser)
    .bind(user)
    .bind(verifier)
    .execute(db)
    .await?;
    Ok(())
}

/// Uses up a sign-in attempt (single use). Returns (advertiser, user, PKCE verifier).
pub async fn take_state(db: &PgPool, hash: &str) -> AppResult<Option<(String, String, String)>> {
    let row = sqlx::query(
        r#"DELETE FROM google_ads_oauth_state WHERE "stateHash" = $1 AND "expiresAt" > NOW()
           RETURNING "advertiserId", "userId", "codeVerifier""#,
    )
    .bind(hash)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|r| (r.get(0), r.get(1), r.get(2))))
}

/// Saves (or replaces) the advertiser's Google connection and marks it active.
pub async fn upsert_connection(
    db: &PgPool,
    advertiser: &str,
    user: &str,
    email: Option<&str>,
    token_enc: &str,
) -> AppResult<String> {
    let id: String = sqlx::query_scalar(
        r#"INSERT INTO google_ads_connection (id, "advertiserId", "googleEmail", "refreshTokenEnc", scope,
                                              status, "connectedByUserId")
           VALUES ($1, $2, $3, $4, $5, 'ACTIVE', $6)
           ON CONFLICT ("advertiserId") DO UPDATE SET "googleEmail" = EXCLUDED."googleEmail",
             "refreshTokenEnc" = EXCLUDED."refreshTokenEnc", scope = EXCLUDED.scope, status = 'ACTIVE',
             "lastError" = NULL, "connectedByUserId" = EXCLUDED."connectedByUserId", "updatedAt" = NOW()
           RETURNING id"#,
    )
    .bind(cuid())
    .bind(advertiser)
    .bind(email)
    .bind(token_enc)
    .bind(super::client::SCOPE)
    .bind(user)
    .fetch_one(db)
    .await?;
    Ok(id)
}

pub async fn load_connection(db: &PgPool, advertiser: &str) -> AppResult<Option<Connection>> {
    let row = sqlx::query(
        r#"SELECT id, "refreshTokenEnc" FROM google_ads_connection WHERE "advertiserId" = $1 AND status = 'ACTIVE'"#,
    )
    .bind(advertiser)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|r| Connection { id: r.get(0), token_enc: r.get(1) }))
}

/// Google said the grant is gone: imports stop until the advertiser reconnects.
pub async fn mark_needs_reconnect(db: &PgPool, connection: &str) -> AppResult<()> {
    sqlx::query(
        r#"UPDATE google_ads_connection SET status = 'NEEDS_RECONNECT',
             "lastError" = 'Google access was revoked or expired. Reconnect Google Ads.', "updatedAt" = NOW()
           WHERE id = $1"#,
    )
    .bind(connection)
    .execute(db)
    .await?;
    Ok(())
}

/// Saves (or clears) the note about accounts Google refused during discovery.
/// Only on an ACTIVE connection: a reconnect message is never overwritten.
pub async fn set_discovery_note(db: &PgPool, connection: &str, skipped: &[String]) -> AppResult<()> {
    let note = (!skipped.is_empty()).then(|| {
        let all = format!("Google listed accounts it won't open yet: {}", skipped.join("; "));
        all.chars().take(600).collect::<String>()
    });
    sqlx::query(
        r#"UPDATE google_ads_connection SET "lastError" = $2, "updatedAt" = NOW()
           WHERE id = $1 AND status = 'ACTIVE'"#,
    )
    .bind(connection)
    .bind(note)
    .execute(db)
    .await?;
    Ok(())
}

/// Removes the connection and everything imported through it. Returns the
/// encrypted token (if any) so the caller can ask Google to revoke it.
pub async fn delete_connection(db: &PgPool, advertiser: &str) -> AppResult<Option<String>> {
    let enc = sqlx::query_scalar(
        r#"DELETE FROM google_ads_connection WHERE "advertiserId" = $1 RETURNING "refreshTokenEnc""#,
    )
    .bind(advertiser)
    .fetch_optional(db)
    .await?;
    Ok(enc)
}

/// An ad account found during discovery.
#[derive(Debug, Clone, serde::Serialize)]
pub struct FoundAccount {
    pub customer_id: String,
    pub login_customer_id: Option<String>,
    pub name: String,
    pub currency: String,
    pub time_zone: Option<String>,
    pub test: bool,
}

/// Replaces the account list. Accounts that are still reachable keep their
/// import choice and data; accounts no longer reachable are removed.
pub async fn replace_accounts(db: &PgPool, connection: &str, found: &[FoundAccount]) -> AppResult<()> {
    let rows: Vec<serde_json::Value> = found
        .iter()
        .map(|a| {
            serde_json::json!({ "id": cuid(), "customerId": a.customer_id, "login": a.login_customer_id,
                "name": a.name, "currency": a.currency, "tz": a.time_zone, "test": a.test })
        })
        .collect();
    let mut tx = db.begin().await?;
    sqlx::query(
        r#"INSERT INTO google_ads_account (id, "connectionId", "customerId", "loginCustomerId", name,
                                           "currencyCode", "timeZone", "isTestAccount")
           SELECT r.id, $1, r."customerId", r.login, r.name, r.currency, r.tz, r.test
           FROM jsonb_to_recordset($2) AS r(id text, "customerId" text, login text, name text,
                                            currency text, tz text, test boolean)
           ON CONFLICT ("connectionId", "customerId") DO UPDATE SET "loginCustomerId" = EXCLUDED."loginCustomerId",
             name = EXCLUDED.name, "currencyCode" = EXCLUDED."currencyCode", "timeZone" = EXCLUDED."timeZone",
             "isTestAccount" = EXCLUDED."isTestAccount""#,
    )
    .bind(connection)
    .bind(serde_json::Value::Array(rows))
    .execute(&mut *tx)
    .await?;
    let keep: Vec<String> = found.iter().map(|a| a.customer_id.clone()).collect();
    sqlx::query(r#"DELETE FROM google_ads_account WHERE "connectionId" = $1 AND NOT ("customerId" = ANY($2))"#)
        .bind(connection)
        .bind(&keep)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
