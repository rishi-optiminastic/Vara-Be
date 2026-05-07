use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Value};

use crate::state::AppState;

/// Liveness — is the process up? Always 200 if the binary is running.
/// Use this for k8s `livenessProbe` and load-balancer health checks.
pub async fn liveness() -> Json<Value> {
    Json(json!({ "status": "ok" }))
}

/// Readiness — can we serve traffic? Returns 503 if the DB is unreachable.
/// Use this for k8s `readinessProbe` so traffic is removed during DB outages.
pub async fn readiness(State(state): State<AppState>) -> (StatusCode, Json<Value>) {
    match sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(&state.db).await {
        Ok(_) => (StatusCode::OK, Json(json!({ "status": "ready" }))),
        Err(e) => {
            tracing::warn!(error = %e, "readiness probe: db unreachable");
            (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "status": "db unreachable" })))
        }
    }
}
