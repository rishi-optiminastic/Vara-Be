//! Background refresh: every 30 minutes, re-imports accounts the advertiser
//! chose to import whose copy is older than 6 hours (up to 20 per run). About 11 searches per import, 4 imports a day,
//! so roughly 65 accounts stay under the Explorer limit of 2,880 operations a day.
//! GOOGLE_ADS_SYNC=off disables it (e.g. for local tests).

use std::{sync::Arc, time::Duration};

use sqlx::{PgPool, Row};

use super::{sync, GoogleAds};

pub fn spawn(db: PgPool, g: Arc<GoogleAds>) {
    if std::env::var("GOOGLE_ADS_SYNC").map(|v| v == "off").unwrap_or(false) {
        tracing::info!("google ads background refresh disabled (GOOGLE_ADS_SYNC=off)");
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(30 * 60)).await;
            if let Err(e) = run_once(&db, &g).await {
                tracing::warn!(error = %e, "google ads background refresh failed");
            }
        }
    });
}

async fn run_once(db: &PgPool, g: &GoogleAds) -> crate::error::AppResult<()> {
    let due = sqlx::query(
        r#"SELECT a.id, c."advertiserId" FROM google_ads_account a
           JOIN google_ads_connection c ON c.id = a."connectionId"
           WHERE a."importEnabled" AND c.status = 'ACTIVE'
             AND (a."lastSyncedAt" IS NULL OR a."lastSyncedAt" < NOW() - INTERVAL '6 hours')
           ORDER BY a."lastSyncedAt" NULLS FIRST LIMIT 20"#,
    )
    .fetch_all(db)
    .await?;
    for row in due {
        let (account, advertiser): (String, String) = (row.get(0), row.get(1));
        if let sync::Outcome::Failed(msg) = sync::import_account(db, g, &account, &advertiser).await? {
            tracing::warn!(account = %account, reason = %msg, "google ads refresh failed");
        }
    }
    Ok(())
}
