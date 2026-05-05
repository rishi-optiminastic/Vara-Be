use axum::Json;
use serde_json::{json, Value};

use crate::{
    auth::SessionCtx,
    dto::onboarding::SspOnboardingInput,
    error::AppResult,
};

pub async fn submit(
    _session: SessionCtx,
    Json(input): Json<SspOnboardingInput>,
) -> AppResult<Json<Value>> {
    input.validate()?;
    // TS route is currently a no-op (validates and acks). Mirror that.
    Ok(Json(json!({ "ok": true })))
}
