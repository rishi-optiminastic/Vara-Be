use crate::{entities::Publisher, error::AppResult, state::AppState};

/// The user's publisher (SSP) account, if they registered one.
pub async fn find_for_user(state: &AppState, user_id: &str) -> AppResult<Option<Publisher>> {
    Ok(sqlx::query_as::<_, Publisher>(r#"SELECT * FROM publisher WHERE "userId" = $1"#)
        .bind(user_id)
        .fetch_optional(&state.db)
        .await?)
}
