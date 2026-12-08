//! Creatives a campaign reuses from other campaigns of the same advertiser.

use sqlx::{PgPool, Postgres, Transaction};

use crate::{
    dto::campaign_creative::normalize,
    entities::Creative,
    error::{AppError, AppResult},
    helpers,
};

/// Replaces the campaign's reused creatives. Creatives that already belong
/// to this campaign are skipped; every other id must be the advertiser's.
pub async fn replace(
    tx: &mut Transaction<'_, Postgres>,
    advertiser_id: &str,
    (campaign_id, ids): (&str, &[String]),
) -> AppResult<Vec<String>> {
    let ids = normalize(ids)?;
    let owned: Vec<(String, String)> = sqlx::query_as(
        r#"SELECT cr.id, cr."campaignId" FROM creative cr JOIN campaign c ON c.id = cr."campaignId"
           WHERE cr.id = ANY($1) AND c."advertiserId" = $2"#,
    )
    .bind(&ids)
    .bind(advertiser_id)
    .fetch_all(&mut **tx)
    .await?;
    if owned.len() != ids.len() {
        return Err(AppError::Validation("Some selected creatives were not found".into()));
    }
    let linked: Vec<String> = owned.into_iter().filter(|(_, c)| c != campaign_id).map(|(id, _)| id).collect();
    sqlx::query(r#"DELETE FROM campaign_creative WHERE "campaignId" = $1"#)
        .bind(campaign_id)
        .execute(&mut **tx)
        .await?;
    for creative_id in &linked {
        sqlx::query(r#"INSERT INTO campaign_creative (id, "campaignId", "creativeId") VALUES ($1, $2, $3)"#)
            .bind(helpers::cuid())
            .bind(campaign_id)
            .bind(creative_id)
            .execute(&mut **tx)
            .await?;
    }
    let mut linked = linked;
    linked.sort();
    Ok(linked)
}

pub async fn linked_ids(db: &PgPool, campaign_id: &str) -> AppResult<Vec<String>> {
    let ids = sqlx::query_scalar(
        r#"SELECT "creativeId" FROM campaign_creative WHERE "campaignId" = $1 ORDER BY "creativeId""#,
    )
    .bind(campaign_id)
    .fetch_all(db)
    .await?;
    Ok(ids)
}

/// The campaign's own creatives plus the ones it reuses, newest first.
pub async fn all_for(db: &PgPool, campaign_id: &str) -> AppResult<Vec<Creative>> {
    let rows = sqlx::query_as::<_, Creative>(
        r#"SELECT * FROM creative
           WHERE "campaignId" = $1
              OR id IN (SELECT "creativeId" FROM campaign_creative WHERE "campaignId" = $1)
           ORDER BY "createdAt" DESC"#,
    )
    .bind(campaign_id)
    .fetch_all(db)
    .await?;
    Ok(rows)
}
