//! The signed-in person's own profile (audit #39).

use axum::{extract::State, Json};
use serde_json::{json, Value};

use crate::{
    auth::AdvertiserCtx, dto::onboarding::ProfileInput, error::AppResult, state::AppState,
};

/// `PATCH /api/me/dsp/profile`: rename yourself. Only your own user row.
pub async fn update(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Json(input): Json<ProfileInput>,
) -> AppResult<Json<Value>> {
    let name = input.validated_name()?;
    let name: String = sqlx::query_scalar(
        r#"UPDATE "user" SET name = $2, "updatedAt" = NOW() WHERE id = $1 RETURNING name"#,
    )
    .bind(&ctx.session.user.id)
    .bind(&name)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(json!({ "name": name })))
}
