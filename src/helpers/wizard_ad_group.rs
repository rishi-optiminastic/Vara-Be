//! The campaign wizard's "Ad group" step: creates a real ad group with the
//! campaign, carrying its bidding, dates and targeting, plus an optional saved
//! audience. Runs inside the wizard's transaction, so both exist or neither.

use crate::{
    dto::campaign::WizardAdGroup,
    entities::Campaign,
    enums::DeviceType,
    error::{AppError, AppResult},
    helpers,
    ledger::Tx,
};

/// The campaign-level countries and devices the wizard step also gives the ad group.
pub struct WizardTargeting<'a> {
    pub geos: &'a [String],
    pub device_types: &'a [DeviceType],
}

async fn ensure_audience_owned(tx: &mut Tx<'_>, advertiser_id: &str, audience_id: &str) -> AppResult<()> {
    let owned: Option<String> =
        sqlx::query_scalar(r#"SELECT id FROM audience WHERE id = $1 AND "advertiserId" = $2"#)
            .bind(audience_id)
            .bind(advertiser_id)
            .fetch_optional(&mut **tx)
            .await?;
    owned.map(|_| ()).ok_or_else(|| AppError::Validation("Audience not found".into()))
}

/// Inserts the ad group and its targeting for a just-created campaign and
/// returns its id, so the wizard's ads can be placed in it (audit #23).
pub async fn create(
    tx: &mut Tx<'_>,
    campaign: &Campaign,
    group: &WizardAdGroup,
    targeting: WizardTargeting<'_>,
) -> AppResult<String> {
    if let Some(aid) = &group.audience_id {
        ensure_audience_owned(tx, &campaign.advertiser_id, aid).await?;
    }
    let id = helpers::cuid();
    sqlx::query(
        r#"INSERT INTO ad_group (id, "campaignId", name, status, "bidMicros", "pricingModel", "bidStrategy",
            "dailyCapMicros", "startDate", "endDate", "audienceId", "createdAt", "updatedAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, NOW(), NOW())"#,
    )
    .bind(&id)
    .bind(&campaign.id)
    .bind(group.name.trim())
    .bind(campaign.status)
    .bind(campaign.bid_micros)
    .bind(campaign.pricing_model)
    .bind(campaign.bid_strategy)
    .bind(campaign.daily_cap_micros)
    .bind(campaign.start_date)
    .bind(campaign.end_date)
    .bind(&group.audience_id)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        r#"INSERT INTO ad_group_targeting (id, "adGroupId", geos, "deviceTypes") VALUES ($1, $2, $3, $4)"#,
    )
    .bind(helpers::cuid())
    .bind(&id)
    .bind(targeting.geos)
    .bind(targeting.device_types)
    .execute(&mut **tx)
    .await?;
    Ok(id)
}
