use crate::{entities::Publisher, error::AppResult, helpers, state::AppState};

pub async fn get_or_create(
    state: &AppState,
    user_id: &str,
    fallback_name: &str,
) -> AppResult<Publisher> {
    if let Some(existing) =
        sqlx::query_as::<_, Publisher>(r#"SELECT * FROM publisher WHERE "userId" = $1"#)
            .bind(user_id)
            .fetch_optional(&state.db)
            .await?
    {
        return Ok(existing);
    }
    let id = helpers::cuid();
    let site_name = if fallback_name.is_empty() { "My Site" } else { fallback_name };
    let row = sqlx::query_as::<_, Publisher>(
        r#"INSERT INTO publisher (id, "userId", "siteName", "createdAt", "updatedAt")
           VALUES ($1, $2, $3, NOW(), NOW())
           RETURNING *"#,
    )
    .bind(&id)
    .bind(user_id)
    .bind(site_name)
    .fetch_one(&state.db)
    .await?;
    Ok(row)
}
