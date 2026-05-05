use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::{json, Value};

use crate::{
    auth::AdvertiserCtx,
    dto::ad_group::{CreateAdGroupInput, UpdateAdGroupInput},
    entities::{AdGroup, AdGroupTargeting, Campaign},
    error::{AppError, AppResult},
    helpers::{self, money::usd_to_cents},
    state::AppState,
};

async fn enrich(
    state: &AppState,
    groups: Vec<AdGroup>,
) -> AppResult<Vec<Value>> {
    let group_ids: Vec<String> = groups.iter().map(|g| g.id.clone()).collect();
    let campaign_ids: Vec<String> = groups.iter().map(|g| g.campaign_id.clone()).collect();
    let targetings = if group_ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as::<_, AdGroupTargeting>(
            r#"SELECT * FROM ad_group_targeting WHERE "adGroupId" = ANY($1)"#,
        )
        .bind(&group_ids)
        .fetch_all(&state.db)
        .await?
    };
    let campaigns = if campaign_ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as::<_, Campaign>(
            r#"SELECT * FROM campaign WHERE id = ANY($1)"#,
        )
        .bind(&campaign_ids)
        .fetch_all(&state.db)
        .await?
    };
    Ok(groups
        .into_iter()
        .map(|g| {
            let mut v = serde_json::to_value(&g).unwrap_or(Value::Null);
            let t = targetings.iter().find(|t| t.ad_group_id == g.id);
            let c = campaigns.iter().find(|c| c.id == g.campaign_id);
            if let Some(obj) = v.as_object_mut() {
                obj.insert("targeting".into(), serde_json::to_value(t).unwrap_or(Value::Null));
                if let Some(c) = c {
                    obj.insert(
                        "campaign".into(),
                        json!({ "id": c.id, "name": c.name }),
                    );
                } else {
                    obj.insert("campaign".into(), Value::Null);
                }
            }
            v
        })
        .collect())
}

pub async fn list(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
) -> AppResult<Json<Value>> {
    let groups = sqlx::query_as::<_, AdGroup>(
        r#"SELECT g.* FROM ad_group g
           JOIN campaign c ON c.id = g."campaignId"
           WHERE c."advertiserId" = $1
           ORDER BY g."createdAt" DESC"#,
    )
    .bind(&ctx.advertiser.id)
    .fetch_all(&state.db)
    .await?;
    let payload = enrich(&state, groups).await?;
    Ok(Json(json!({ "adGroups": payload })))
}

async fn find_owned(
    state: &AppState,
    id: &str,
    advertiser_id: &str,
) -> AppResult<AdGroup> {
    sqlx::query_as::<_, AdGroup>(
        r#"SELECT g.* FROM ad_group g
           JOIN campaign c ON c.id = g."campaignId"
           WHERE g.id = $1 AND c."advertiserId" = $2"#,
    )
    .bind(id)
    .bind(advertiser_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)
}

pub async fn create(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Json(input): Json<CreateAdGroupInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    input.validate()?;
    let owns: Option<String> = sqlx::query_scalar(
        r#"SELECT id FROM campaign WHERE id = $1 AND "advertiserId" = $2"#,
    )
    .bind(&input.campaign_id)
    .bind(&ctx.advertiser.id)
    .fetch_optional(&state.db)
    .await?;
    if owns.is_none() {
        return Err(AppError::NotFound);
    }

    let id = helpers::cuid();
    let mut tx = state.db.begin().await?;
    let group = sqlx::query_as::<_, AdGroup>(
        r#"INSERT INTO ad_group (id, "campaignId", name, status, "bidUsdCents", "pricingModel", "bidStrategy",
            "dailyCapUsdCents", "startDate", "endDate", "createdAt", "updatedAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, NOW(), NOW())
           RETURNING *"#,
    )
    .bind(&id)
    .bind(&input.campaign_id)
    .bind(&input.name)
    .bind(input.status)
    .bind(usd_to_cents(input.bid_usd))
    .bind(input.pricing_model)
    .bind(input.bid_strategy)
    .bind(input.daily_cap_usd.map(usd_to_cents))
    .bind(input.start_date.map(|d| d.naive_utc()))
    .bind(input.end_date.map(|d| d.naive_utc()))
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        r#"INSERT INTO ad_group_targeting (id, "adGroupId", chains, geos, "deviceTypes", "segmentIds", "holdsAnyContract", "excludesContracts")
           VALUES ($1, $2, $3, $4, $5, '{}', '{}', '{}')"#,
    )
    .bind(helpers::cuid())
    .bind(&group.id)
    .bind(&input.chains)
    .bind(&input.geos)
    .bind(&input.device_types)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let payload = enrich(&state, vec![group]).await?;
    Ok((StatusCode::CREATED, Json(json!({ "adGroup": payload.into_iter().next() }))))
}

pub async fn get(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let group = find_owned(&state, &id, &ctx.advertiser.id).await?;
    let payload = enrich(&state, vec![group]).await?;
    Ok(Json(json!({ "adGroup": payload.into_iter().next() })))
}

pub async fn update(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
    Json(input): Json<UpdateAdGroupInput>,
) -> AppResult<Json<Value>> {
    find_owned(&state, &id, &ctx.advertiser.id).await?;
    let group = sqlx::query_as::<_, AdGroup>(
        r#"UPDATE ad_group SET
            name = COALESCE($2, name),
            status = COALESCE($3, status),
            "bidUsdCents" = COALESCE($4, "bidUsdCents"),
            "pricingModel" = COALESCE($5, "pricingModel"),
            "bidStrategy" = COALESCE($6, "bidStrategy"),
            "dailyCapUsdCents" = COALESCE($7, "dailyCapUsdCents"),
            "startDate" = COALESCE($8, "startDate"),
            "endDate" = COALESCE($9, "endDate"),
            "updatedAt" = NOW()
           WHERE id = $1 RETURNING *"#,
    )
    .bind(&id)
    .bind(&input.name)
    .bind(input.status)
    .bind(input.bid_usd.map(usd_to_cents))
    .bind(input.pricing_model)
    .bind(input.bid_strategy)
    .bind(input.daily_cap_usd.map(usd_to_cents))
    .bind(input.start_date.map(|d| d.naive_utc()))
    .bind(input.end_date.map(|d| d.naive_utc()))
    .fetch_one(&state.db)
    .await?;
    let payload = enrich(&state, vec![group]).await?;
    Ok(Json(json!({ "adGroup": payload.into_iter().next() })))
}

pub async fn delete(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    find_owned(&state, &id, &ctx.advertiser.id).await?;
    sqlx::query("DELETE FROM ad_group WHERE id = $1")
        .bind(&id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}
