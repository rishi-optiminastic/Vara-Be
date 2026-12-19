//! Admin review queue for creatives (audit #29). Every route takes
//! `AdminCtx`, which checks `user.role = 'admin'` in the database.

use axum::{
    extract::{Path, Query, State},
    response::Response,
    Json,
};
use serde_json::{json, Value};

use crate::{
    auth::AdminCtx,
    dto::creative_review::{ReviewDecision, ReviewQuery},
    entities::Creative,
    enums::CreativeReviewStatus,
    error::{AppError, AppResult},
    handlers::asset_library::file_response,
    state::AppState,
};

const QUEUE_LIMIT: i64 = 200;

#[derive(sqlx::FromRow)]
struct QueueRow {
    #[sqlx(flatten)]
    creative: Creative,
    campaign_name: String,
    advertiser_name: String,
}

/// `GET /api/admin/creatives/review?status=PENDING_REVIEW|APPROVED|REJECTED`:
/// oldest pending first; decided ads newest decision first.
pub async fn queue(
    State(state): State<AppState>,
    _admin: AdminCtx,
    Query(q): Query<ReviewQuery>,
) -> AppResult<Json<Value>> {
    let status = q.status.unwrap_or(CreativeReviewStatus::PendingReview);
    let rows = sqlx::query_as::<_, QueueRow>(
        r#"SELECT cr.*, c.name AS campaign_name, a."projectName" AS advertiser_name
           FROM creative cr
           JOIN campaign c ON c.id = cr."campaignId"
           JOIN advertiser a ON a.id = c."advertiserId"
           WHERE cr."reviewStatus" = $1
           ORDER BY CASE WHEN $1 = 'PENDING_REVIEW' THEN cr."createdAt" END ASC,
                    cr."reviewedAt" DESC NULLS LAST, cr."createdAt" DESC
           LIMIT $2"#,
    )
    .bind(status)
    .bind(QUEUE_LIMIT)
    .fetch_all(&state.db)
    .await?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| json!({ "creative": r.creative, "campaignName": r.campaign_name, "advertiserName": r.advertiser_name }))
        .collect();
    Ok(Json(json!({ "items": items })))
}

/// `POST /api/admin/creatives/:id/review` with `{decision, reason?}`. An ad can
/// be decided again (e.g. approved after a fix was confirmed).
pub async fn decide(
    State(state): State<AppState>,
    admin: AdminCtx,
    Path(id): Path<String>,
    Json(input): Json<ReviewDecision>,
) -> AppResult<Json<Value>> {
    let reason = input.validate()?;
    let creative = sqlx::query_as::<_, Creative>(
        r#"UPDATE creative SET "reviewStatus" = $2, "reviewedAt" = NOW(), "reviewedBy" = $3, "rejectionReason" = $4
           WHERE id = $1 RETURNING *"#,
    )
    .bind(&id)
    .bind(input.decision)
    .bind(&admin.session.user.id)
    .bind(reason)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    tracing::info!(creative = %creative.id, decision = ?input.decision, admin = %admin.session.user.id, "creative reviewed");
    Ok(Json(json!({ "creative": creative })))
}

/// `GET /api/admin/assets/:id/content`: an uploaded file of any advertiser, so
/// reviewers can see ads that use Asset library files.
pub async fn asset_content(
    State(state): State<AppState>,
    _admin: AdminCtx,
    Path(id): Path<String>,
) -> AppResult<Response> {
    let row: Option<(Vec<u8>, Option<String>)> = sqlx::query_as(
        r#"SELECT b.data, a."fileMimeType" FROM asset_blob b JOIN asset a ON a.id = b."assetId" WHERE a.id = $1"#,
    )
    .bind(&id)
    .fetch_optional(&state.db)
    .await?;
    let (data, mime) = row.ok_or(AppError::NotFound)?;
    Ok(file_response(data, mime))
}
