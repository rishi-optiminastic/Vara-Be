use axum::{extract::State, Json};
use serde_json::{json, Value};

use crate::{
    auth::AdvertiserCtx,
    error::AppResult,
    helpers::{wallet as wallet_helpers, wallet_escrow},
    state::AppState,
};

pub async fn get(State(state): State<AppState>, ctx: AdvertiserCtx) -> AppResult<Json<Value>> {
    // Self-heal any reservation drift (e.g. campaigns created before escrow
    // shipped, or partial spend without matching wallet update) before the
    // FE renders. Cheap: one transaction touching one wallet + its campaigns.
    // The wallet is the signed-in user's, shared by all their accounts.
    wallet_escrow::reconcile_user_reservations(&state.db, &ctx.session.user.id).await?;

    let data = wallet_helpers::load_page_data(&state, &ctx.session.user.id).await?;
    Ok(Json(json!({ "wallet": data.wallet, "transactions": data.transactions })))
}
