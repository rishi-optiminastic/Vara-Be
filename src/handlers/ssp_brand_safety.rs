//! SSP "Brand safety": ad categories and advertiser domains a publisher blocks.

use axum::{extract::State, Json};
use serde_json::{json, Value};

use crate::{
    auth::PublisherCtx, dto::ssp_site::BrandSafetyInput, enums::Vertical, error::AppResult,
    state::AppState,
};

pub async fn get(State(state): State<AppState>, ctx: PublisherCtx) -> AppResult<Json<Value>> {
    let row: Option<(Vec<Vertical>, Vec<String>)> = sqlx::query_as(
        r#"SELECT "blockedVerticals", "blockedDomains" FROM publisher_brand_safety WHERE "publisherId" = $1"#,
    )
    .bind(&ctx.publisher.id)
    .fetch_optional(&state.db)
    .await?;
    let (verticals, domains) = row.unwrap_or_default();
    Ok(Json(json!({ "blockedVerticals": verticals, "blockedDomains": domains })))
}

pub async fn put(
    State(state): State<AppState>,
    ctx: PublisherCtx,
    Json(input): Json<BrandSafetyInput>,
) -> AppResult<Json<Value>> {
    let (verticals, domains) = input.clean()?;
    sqlx::query(
        r#"INSERT INTO publisher_brand_safety ("publisherId", "blockedVerticals", "blockedDomains", "updatedAt")
           VALUES ($1, $2, $3, NOW())
           ON CONFLICT ("publisherId") DO UPDATE
             SET "blockedVerticals" = EXCLUDED."blockedVerticals",
                 "blockedDomains"   = EXCLUDED."blockedDomains",
                 "updatedAt"        = NOW()"#,
    )
    .bind(&ctx.publisher.id)
    .bind(&verticals)
    .bind(&domains)
    .execute(&state.db)
    .await?;
    Ok(Json(json!({ "blockedVerticals": verticals, "blockedDomains": domains })))
}
