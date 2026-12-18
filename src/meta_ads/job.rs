//! Background refresh: every 30 minutes, re-imports accounts the advertiser
//! chose to import whose copy is older than 12 hours (up to 20 per run).
//! META_ADS_SYNC=off disables it (e.g. for local tests).

use std::{sync::Arc, time::Duration};

use sqlx::{PgPool, Row};

use super::{sync, MetaAds};

pub fn spawn(db: PgPool, m: Arc<MetaAds>) {
    if std::env::var("META_ADS_SYNC").map(|v| v == "off").unwrap_or(false) {
        tracing::info!("meta ads background refresh disabled (META_ADS_SYNC=off)");
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(30 * 60)).await;
            if let Err(e) = run_once(&db, &m).await {
                tracing::warn!(error = %e, "meta ads background refresh failed");
            }
        }
    });
}

async fn run_once(db: &PgPool, m: &MetaAds) -> crate::error::AppResult<()> {
    // Expired tokens stop here instead of failing every half hour.
    sqlx::query(
        r#"UPDATE meta_ads_connection SET status = 'NEEDS_RECONNECT',
             "lastError" = 'Meta access was removed or expired. Reconnect Meta Ads.', "updatedAt" = NOW()
           WHERE status = 'ACTIVE' AND "tokenExpiresAt" < NOW()"#,
    )
    .execute(db)
    .await?;
    let due = sqlx::query(
        r#"SELECT a.id, c."advertiserId" FROM meta_ads_account a
           JOIN meta_ads_connection c ON c.id = a."connectionId"
           WHERE a."importEnabled" AND c.status = 'ACTIVE'
             AND (a."lastSyncedAt" IS NULL OR a."lastSyncedAt" < NOW() - INTERVAL '12 hours')
           ORDER BY a."lastSyncedAt" NULLS FIRST LIMIT 20"#,
    )
    .fetch_all(db)
    .await?;
    for row in due {
        let (account, advertiser): (String, String) = (row.get(0), row.get(1));
        if let sync::Outcome::Failed(msg) = sync::import_account(db, m, &account, &advertiser).await? {
            tracing::warn!(account = %account, reason = %msg, "meta ads refresh failed");
        }
    }
    Ok(())
}
