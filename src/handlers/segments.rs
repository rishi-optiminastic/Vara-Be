use axum::{extract::State, Json};
use serde_json::{json, Value};

use crate::{
    auth::AdvertiserCtx, entities::WalletSegment, error::AppResult, state::AppState,
};

pub async fn list(
    State(state): State<AppState>,
    _ctx: AdvertiserCtx,
) -> AppResult<Json<Value>> {
    let segments = sqlx::query_as::<_, WalletSegment>(
        r#"SELECT * FROM wallet_segment ORDER BY name ASC"#,
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(json!({ "segments": segments })))
}
