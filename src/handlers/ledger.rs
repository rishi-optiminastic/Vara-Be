//! Ledger endpoints: ad spend from the ad server, plus the consistency check
//! and settlement reconciliation for admins (session) or internal jobs (token).

use axum::{extract::State, Json};
use serde_json::{json, Value};

use crate::{
    auth::{AdminCtx, InternalCaller},
    dto::ledger::{ReconcileInput, SpendInput},
    error::AppResult,
    ledger::{check, spend},
    recon,
    state::AppState,
};

/// POST /api/internal/spend - one spend batch. Replays return the first result.
pub async fn record_spend(
    State(state): State<AppState>,
    _caller: InternalCaller,
    Json(input): Json<SpendInput>,
) -> AppResult<Json<spend::SpendResult>> {
    let batch = input.into_batch()?;
    Ok(Json(spend::record(&state.db, &batch).await?))
}

pub async fn check_admin(State(state): State<AppState>, _admin: AdminCtx) -> AppResult<Json<check::Report>> {
    Ok(Json(check::run(&state.db).await?))
}

pub async fn check_internal(State(state): State<AppState>, _caller: InternalCaller) -> AppResult<Json<check::Report>> {
    Ok(Json(check::run(&state.db).await?))
}

pub async fn reconcile_admin(
    State(state): State<AppState>,
    admin: AdminCtx,
    Json(input): Json<ReconcileInput>,
) -> AppResult<Json<Value>> {
    tracing::info!(admin = %admin.session.user.id, day = %input.day, "manual settlement reconciliation");
    Ok(Json(recon::run(&state, input.day).await?))
}

pub async fn reconcile_internal(
    State(state): State<AppState>,
    _caller: InternalCaller,
    Json(input): Json<ReconcileInput>,
) -> AppResult<Json<Value>> {
    Ok(Json(json!({ "result": recon::run(&state, input.day).await? })))
}
