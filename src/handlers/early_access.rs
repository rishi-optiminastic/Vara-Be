use axum::Json;
use serde_json::{json, Value};

use crate::{
    dto::early_access::EarlyAccessInput,
    error::AppResult,
};

pub async fn submit(Json(input): Json<EarlyAccessInput>) -> AppResult<Json<Value>> {
    input.validate()?;
    // TODO: persist to a real CRM/DB. Mirrors the Next.js no-op.
    tracing::info!(name = %input.name, email = %input.email, "early access submission");
    Ok(Json(json!({ "ok": true })))
}
