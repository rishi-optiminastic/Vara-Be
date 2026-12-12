//! The new-campaign wizard draft, saved per advertiser account (audit #34),
//! so an unfinished campaign follows the user to any device.

use axum::{extract::State, http::StatusCode, Json};
use serde_json::{json, Value};

use crate::{
    auth::AdvertiserCtx, dto::campaign_draft::DraftInput, error::AppResult, state::AppState,
};

/// `GET /api/campaign-draft`: the saved draft, or `{ "draft": null }`.
pub async fn get(State(state): State<AppState>, ctx: AdvertiserCtx) -> AppResult<Json<Value>> {
    let row: Option<(Value, i64)> = sqlx::query_as(
        r#"SELECT data, (EXTRACT(EPOCH FROM "savedAt") * 1000)::BIGINT
           FROM campaign_draft WHERE "advertiserId" = $1"#,
    )
    .bind(&ctx.advertiser.id)
    .fetch_optional(&state.db)
    .await?;
    let draft = row.map(|(mut data, saved_at)| {
        data["savedAt"] = json!(saved_at);
        data
    });
    Ok(Json(json!({ "draft": draft })))
}

/// `PUT /api/campaign-draft`: save (replace) the draft. Returns when it was saved.
pub async fn put(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Json(input): Json<DraftInput>,
) -> AppResult<Json<Value>> {
    let data = input.validated()?;
    let saved_at: i64 = sqlx::query_scalar(
        r#"INSERT INTO campaign_draft ("advertiserId", data, "savedAt")
           VALUES ($1, $2, NOW())
           ON CONFLICT ("advertiserId") DO UPDATE SET data = EXCLUDED.data, "savedAt" = NOW()
           RETURNING (EXTRACT(EPOCH FROM "savedAt") * 1000)::BIGINT"#,
    )
    .bind(&ctx.advertiser.id)
    .bind(&data)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(json!({ "savedAt": saved_at })))
}

/// `DELETE /api/campaign-draft`: discard the draft (also done after launch).
pub async fn delete(State(state): State<AppState>, ctx: AdvertiserCtx) -> AppResult<StatusCode> {
    sqlx::query(r#"DELETE FROM campaign_draft WHERE "advertiserId" = $1"#)
        .bind(&ctx.advertiser.id)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
