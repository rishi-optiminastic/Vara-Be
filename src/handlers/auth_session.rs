//! `GET /api/auth/session`: tells the frontend who is signed in.
//!
//! The Next.js app (`Vara/lib/auth.ts`) calls this from server components to
//! decide whether to render a dashboard or redirect to sign-in. It always
//! answers 200: `{ "user": null }` when there is no valid session, otherwise
//! the user row plus the session expiry. Sign-up / sign-in / sign-out are not
//! implemented here yet.

use axum::{extract::State, Json};
use axum_extra::extract::CookieJar;
use serde_json::{json, Value};

use crate::{auth::load_session, entities::User, error::AppResult, state::AppState};

pub async fn get(State(state): State<AppState>, jar: CookieJar) -> AppResult<Json<Value>> {
    let Some(session) = load_session(&state, &jar).await else {
        return Ok(Json(json!({ "user": null })));
    };
    let user = sqlx::query_as::<_, User>(
        r#"SELECT id, name, email, "emailVerified", image, "defaultAdvertiserId",
                  "createdAt", "updatedAt"
           FROM "user" WHERE id = $1"#,
    )
    .bind(&session.user.id)
    .fetch_optional(&state.db)
    .await?;
    Ok(Json(match user {
        Some(user) => json!({
            "user": user,
            "session": { "expiresAt": session.expires_at.and_utc().to_rfc3339() },
        }),
        None => json!({ "user": null }),
    }))
}
