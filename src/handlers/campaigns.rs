use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;

use crate::{
    auth::AdvertiserCtx,
    dto::{
        campaign::{CreateCampaignWizardInput, UpdateCampaignInput},
        targeting::TargetingInput,
    },
    entities::{Campaign, MetricDaily, Targeting},
    enums::CampaignStatus,
    error::{AppError, AppResult},
    helpers::{self, asset_assignment::{self, Target}, campaign_creatives, creative_insert, money::inr_to_micros, wallet_escrow, wizard_ad_group},
    state::AppState,
};

pub async fn list(State(state): State<AppState>, ctx: AdvertiserCtx) -> AppResult<Json<Value>> {
    let campaigns = sqlx::query_as::<_, Campaign>(
        r#"SELECT * FROM campaign WHERE "advertiserId" = $1 ORDER BY "createdAt" DESC"#,
    )
    .bind(&ctx.advertiser.id)
    .fetch_all(&state.db)
    .await?;

    let counts: Vec<(String, i64)> = if campaigns.is_empty() {
        Vec::new()
    } else {
        let ids: Vec<String> = campaigns.iter().map(|c| c.id.clone()).collect();
        let rows = sqlx::query(
            r#"SELECT id, COUNT(*) AS c FROM (
                   SELECT "campaignId" AS id FROM creative WHERE "campaignId" = ANY($1)
                   UNION ALL
                   SELECT "campaignId" AS id FROM campaign_creative WHERE "campaignId" = ANY($1)
               ) t GROUP BY id"#,
        )
        .bind(&ids)
        .fetch_all(&state.db)
        .await?;
        rows.into_iter().map(|r| (r.get::<String, _>("id"), r.get::<i64, _>("c"))).collect()
    };

    let payload: Vec<Value> = campaigns
        .into_iter()
        .map(|c| {
            let creative_count =
                counts.iter().find(|(id, _)| id == &c.id).map(|(_, n)| *n).unwrap_or(0);
            let mut v = serde_json::to_value(&c).unwrap_or(Value::Null);
            if let Some(obj) = v.as_object_mut() {
                obj.insert("_count".into(), json!({ "creatives": creative_count }));
            }
            v
        })
        .collect();
    Ok(Json(json!({ "campaigns": payload })))
}

pub async fn create(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Json(input): Json<CreateCampaignWizardInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    input.validate()?;
    let id = helpers::cuid();
    let mut tx = state.db.begin().await?;
    let campaign = sqlx::query_as::<_, Campaign>(
        r#"INSERT INTO campaign (
            id, "advertiserId", name, description, vertical, objective, status,
            "pricingModel", "bidStrategy", pacing, "budgetMicros", "dailyCapMicros",
            "bidMicros", "frequencyCapPerUser", "frequencyCapHours",
            "startDate", "endDate", "brandSafetyKeywords", "createdAt", "updatedAt"
        ) VALUES (
            $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, NOW(), NOW()
        ) RETURNING *"#,
    )
    .bind(&id)
    .bind(&ctx.advertiser.id)
    .bind(&input.name)
    .bind(&input.description)
    .bind(input.vertical)
    .bind(input.objective)
    .bind(input.status)
    .bind(input.pricing_model)
    .bind(input.bid_strategy)
    .bind(input.pacing)
    .bind(inr_to_micros(input.budget_inr))
    .bind(input.daily_cap_inr.map(inr_to_micros))
    .bind(inr_to_micros(input.bid_inr))
    .bind(input.frequency_cap_per_user)
    .bind(input.frequency_cap_hours)
    .bind(input.start_date.naive_utc())
    .bind(input.end_date.map(|d| d.naive_utc()))
    .bind(&input.brand_safety_keywords)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query(
        r#"INSERT INTO targeting (id, "campaignId", geos, "deviceTypes")
           VALUES ($1, $2, $3, $4)"#,
    )
    .bind(helpers::cuid())
    .bind(&campaign.id)
    .bind(&input.geos)
    .bind(&input.device_types)
    .execute(&mut *tx)
    .await?;

    let ad_group_id = match &input.ad_group {
        Some(group) => {
            let targeting = wizard_ad_group::WizardTargeting { geos: &input.geos, device_types: &input.device_types };
            Some(wizard_ad_group::create(&mut tx, &campaign, group, targeting).await?)
        }
        None => None,
    };

    // The wizard's ads go into the ad group it created (audit #23); without one they serve campaign-wide.
    for ad in &input.ads {
        let new = creative_insert::NewCreative {
            campaign_id: &campaign.id,
            ad_group_id: ad_group_id.as_deref(),
            name: &ad.name,
            format: ad.format,
            click_url: &ad.click_url,
        };
        creative_insert::insert(&mut tx, &ctx.advertiser.id, (new, &ad.content)).await?;
    }
    asset_assignment::replace(&mut tx, &ctx.advertiser.id, (Target::Campaign(&campaign.id), &input.assets)).await?;
    campaign_creatives::replace(&mut tx, &ctx.advertiser.id, (&campaign.id, &input.creative_ids)).await?;

    // The wizard draft became this campaign, so it is no longer unfinished (audit #34).
    sqlx::query(r#"DELETE FROM campaign_draft WHERE "advertiserId" = $1"#)
        .bind(&ctx.advertiser.id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    // Reserve budget from the wallet when the campaign starts ACTIVE.
    if matches!(campaign.status, CampaignStatus::Active) {
        if let Err(err) = wallet_escrow::reserve_for_campaign(&state.db, &campaign.id).await {
            // Roll back: delete the just-created campaign so the user can fix
            // their budget instead of being stuck with a half-active record.
            sqlx::query("DELETE FROM campaign WHERE id = $1")
                .bind(&campaign.id)
                .execute(&state.db)
                .await
                .ok();
            return Err(err);
        }
    }

    Ok((StatusCode::CREATED, Json(json!({ "campaign": campaign }))))
}

async fn load_owned(state: &AppState, id: &str, advertiser_id: &str) -> AppResult<Campaign> {
    sqlx::query_as::<_, Campaign>(r#"SELECT * FROM campaign WHERE id = $1 AND "advertiserId" = $2"#)
        .bind(id)
        .bind(advertiser_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)
}

pub async fn get(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let campaign = load_owned(&state, &id, &ctx.advertiser.id).await?;
    let targeting =
        sqlx::query_as::<_, Targeting>(r#"SELECT * FROM targeting WHERE "campaignId" = $1"#)
            .bind(&id)
            .fetch_optional(&state.db)
            .await?;
    let creatives = campaign_creatives::all_for(&state.db, &id).await?;
    let mut v = serde_json::to_value(&campaign).unwrap_or(Value::Null);
    if let Some(obj) = v.as_object_mut() {
        obj.insert("targeting".into(), serde_json::to_value(&targeting).unwrap_or(Value::Null));
        obj.insert("creatives".into(), serde_json::to_value(&creatives).unwrap_or(Value::Null));
    }
    Ok(Json(json!({ "campaign": v })))
}

pub async fn update(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
    Json(input): Json<UpdateCampaignInput>,
) -> AppResult<Json<Value>> {
    input.validate()?;
    let prev = load_owned(&state, &id, &ctx.advertiser.id).await?;
    input.check_rules(&prev)?;
    // Build dynamic UPDATE — pragmatic approach using COALESCE.
    let campaign = sqlx::query_as::<_, Campaign>(
        r#"UPDATE campaign SET
            name = COALESCE($2, name),
            description = CASE WHEN $18 = TRUE THEN $3 ELSE description END,
            vertical = COALESCE($4, vertical),
            objective = COALESCE($5, objective),
            status = COALESCE($6, status),
            "pricingModel" = COALESCE($7, "pricingModel"),
            "bidStrategy" = COALESCE($8, "bidStrategy"),
            pacing = COALESCE($9, pacing),
            "budgetMicros" = COALESCE($10, "budgetMicros"),
            "dailyCapMicros" = CASE WHEN $19 = TRUE THEN $11 ELSE "dailyCapMicros" END,
            "bidMicros" = COALESCE($12, "bidMicros"),
            "frequencyCapPerUser" = CASE WHEN $20 = TRUE THEN $13 ELSE "frequencyCapPerUser" END,
            "frequencyCapHours" = CASE WHEN $21 = TRUE THEN $14 ELSE "frequencyCapHours" END,
            "startDate" = COALESCE($15, "startDate"),
            "endDate" = CASE WHEN $22 = TRUE THEN $16 ELSE "endDate" END,
            "conversionWindowDays" = CASE WHEN $23 = TRUE THEN $17 ELSE "conversionWindowDays" END,
            "brandSafetyKeywords" = COALESCE($24, "brandSafetyKeywords"),
            "updatedAt" = NOW()
           WHERE id = $1 RETURNING *"#,
    )
    .bind(&id)
    .bind(&input.name)
    .bind(&input.description)
    .bind(input.vertical)
    .bind(input.objective)
    .bind(input.status)
    .bind(input.pricing_model)
    .bind(input.bid_strategy)
    .bind(input.pacing)
    .bind(input.budget_inr.map(inr_to_micros))
    .bind(input.daily_cap_inr.map(inr_to_micros))
    .bind(input.bid_inr.map(inr_to_micros))
    .bind(input.frequency_cap_per_user)
    .bind(input.frequency_cap_hours)
    .bind(input.start_date.map(|d| d.naive_utc()))
    .bind(input.end_date.map(|d| d.naive_utc()))
    .bind(input.conversion_window_days)
    .bind(input.description.is_some())
    .bind(input.daily_cap_inr.is_some())
    .bind(input.frequency_cap_per_user.is_some())
    .bind(input.frequency_cap_hours.is_some())
    .bind(input.end_date.is_some())
    .bind(input.conversion_window_days.is_some())
    .bind(&input.brand_safety_keywords)
    .fetch_one(&state.db)
    .await?;

    // Escrow lifecycle on status transitions.
    if prev.status != campaign.status {
        let becoming_active = matches!(campaign.status, CampaignStatus::Active)
            && !matches!(prev.status, CampaignStatus::Active);
        let leaving_active = matches!(prev.status, CampaignStatus::Active)
            && !matches!(campaign.status, CampaignStatus::Active);
        if becoming_active {
            if let Err(err) = wallet_escrow::reserve_for_campaign(&state.db, &campaign.id).await {
                // Roll status back so the campaign doesn't sit half-active.
                sqlx::query(r#"UPDATE campaign SET status = $2 WHERE id = $1"#)
                    .bind(&campaign.id)
                    .bind(prev.status)
                    .execute(&state.db)
                    .await
                    .ok();
                return Err(err);
            }
        } else if leaving_active {
            wallet_escrow::release_from_campaign(&state.db, &campaign.id).await?;
        }
    }

    Ok(Json(json!({ "campaign": campaign })))
}

pub async fn delete(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let prev = load_owned(&state, &id, &ctx.advertiser.id).await?;
    if prev.reserved_micros > 0 {
        wallet_escrow::release_from_campaign(&state.db, &id).await.ok();
    }
    sqlx::query("DELETE FROM campaign WHERE id = $1").bind(&id).execute(&state.db).await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Debug, Deserialize)]
pub struct MetricsQuery {
    #[serde(default)]
    pub days: Option<i64>,
}

pub async fn metrics(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
    Query(q): Query<MetricsQuery>,
) -> AppResult<Json<Value>> {
    load_owned(&state, &id, &ctx.advertiser.id).await?;
    let days = q.days.unwrap_or(30).clamp(1, 365);
    let since = (Utc::now() - Duration::days(days)).date_naive();
    let metrics = sqlx::query_as::<_, MetricDaily>(
        r#"SELECT * FROM metric_daily WHERE "campaignId" = $1 AND "date" >= $2 ORDER BY "date" ASC"#,
    )
    .bind(&id)
    .bind(since)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(json!({ "metrics": metrics })))
}

pub async fn put_targeting(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
    Json(input): Json<TargetingInput>,
) -> AppResult<Json<Value>> {
    input.validate()?;
    load_owned(&state, &id, &ctx.advertiser.id).await?;
    let targeting = sqlx::query_as::<_, Targeting>(
        r#"INSERT INTO targeting (id, "campaignId", geos, "deviceTypes")
           VALUES ($1, $2, $3, $4)
           ON CONFLICT ("campaignId") DO UPDATE SET
             geos = EXCLUDED.geos,
             "deviceTypes" = EXCLUDED."deviceTypes"
           RETURNING *"#,
    )
    .bind(helpers::cuid())
    .bind(&id)
    .bind(&input.geos)
    .bind(&input.device_types)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(json!({ "targeting": targeting })))
}
