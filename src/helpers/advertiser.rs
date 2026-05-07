use crate::{entities::Advertiser, error::AppResult, helpers, state::AppState};

pub async fn get_or_create(
    state: &AppState,
    user_id: &str,
    fallback_name: &str,
) -> AppResult<Advertiser> {
    if let Some(existing) =
        sqlx::query_as::<_, Advertiser>(r#"SELECT * FROM advertiser WHERE "userId" = $1"#)
            .bind(user_id)
            .fetch_optional(&state.db)
            .await?
    {
        return Ok(existing);
    }
    let id = helpers::cuid();
    let project_name = if fallback_name.is_empty() { "My Project" } else { fallback_name };
    let row = sqlx::query_as::<_, Advertiser>(
        r#"INSERT INTO advertiser (id, "userId", "projectName", "contractAddrs", "createdAt", "updatedAt")
           VALUES ($1, $2, $3, '{}', NOW(), NOW())
           RETURNING *"#,
    )
    .bind(&id)
    .bind(user_id)
    .bind(project_name)
    .fetch_one(&state.db)
    .await?;
    Ok(row)
}
