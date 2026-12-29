//! Assistant chats. Each chat belongs to one advertising account and to the
//! user who started it: it is listed and opened only in that account, by that
//! user. When the assistant model is set up, each question gets a saved reply
//! (assistant_reply.rs); otherwise only the user's messages are saved.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::{NaiveDateTime, SecondsFormat};
use serde_json::{json, Value};

use crate::{
    auth::AdvertiserCtx,
    dto::assistant::{title_from, MessageInput},
    error::{AppError, AppResult},
    helpers,
    state::AppState,
};

/// Most chats listed in the history panel.
const MAX_LISTED: i64 = 200;

fn iso(at: NaiveDateTime) -> String {
    at.and_utc().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn chat_json(id: &str, title: &str, updated_at: NaiveDateTime) -> Value {
    json!({ "id": id, "title": title, "updatedAt": iso(updated_at) })
}

/// `GET /api/assistant/chats`: this user's chats in this account, newest first.
pub async fn list_chats(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
) -> AppResult<Json<Value>> {
    let rows: Vec<(String, String, NaiveDateTime)> = sqlx::query_as(
        r#"SELECT id, title, "updatedAt" FROM assistant_chat
           WHERE "advertiserId" = $1 AND "userId" = $2
           ORDER BY "updatedAt" DESC, id DESC LIMIT $3"#,
    )
    .bind(&ctx.advertiser.id)
    .bind(&ctx.session.user.id)
    .bind(MAX_LISTED)
    .fetch_all(&state.db)
    .await?;
    let chats: Vec<Value> = rows.iter().map(|(id, t, at)| chat_json(id, t, *at)).collect();
    Ok(Json(json!({ "chats": chats })))
}

/// `POST /api/assistant/chats` `{ content }`: starts a chat with its first message.
pub async fn create_chat(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Json(input): Json<MessageInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let content = input.clean()?;
    let (chat_id, title) = (helpers::cuid(), title_from(&content));
    let mut tx = state.db.begin().await?;
    let at: NaiveDateTime = sqlx::query_scalar(
        r#"INSERT INTO assistant_chat (id, "advertiserId", "userId", title, "createdAt", "updatedAt")
           VALUES ($1, $2, $3, $4, NOW(), NOW()) RETURNING "updatedAt""#,
    )
    .bind(&chat_id)
    .bind(&ctx.advertiser.id)
    .bind(&ctx.session.user.id)
    .bind(&title)
    .fetch_one(&mut *tx)
    .await?;
    let message = insert_message(&mut tx, &chat_id, &content).await?;
    tx.commit().await?;
    let reply = super::assistant_reply::reply(&state, &ctx, &chat_id).await?;
    let body =
        json!({ "chat": chat_json(&chat_id, &title, at), "message": message, "reply": reply });
    Ok((StatusCode::CREATED, Json(body)))
}

/// `GET /api/assistant/chats/:id`: one chat and all its messages, oldest first.
pub async fn get_chat(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let (title, at) = owned_chat(&state, &ctx, &id).await?;
    let rows: Vec<(String, String, String, NaiveDateTime, Option<Value>)> = sqlx::query_as(
        r#"SELECT id, role, content, "createdAt", "toolCalls" FROM assistant_message
           WHERE "chatId" = $1 ORDER BY "createdAt", id"#,
    )
    .bind(&id)
    .fetch_all(&state.db)
    .await?;
    let messages: Vec<Value> = rows
        .iter()
        .map(|(mid, role, content, at, calls)| {
            message_json(mid, role, content, *at, calls.as_ref())
        })
        .collect();
    Ok(Json(json!({ "chat": chat_json(&id, &title, at), "messages": messages })))
}

/// `POST /api/assistant/chats/:id/messages` `{ content }`: adds a message.
pub async fn add_message(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
    Json(input): Json<MessageInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let content = input.clean()?;
    owned_chat(&state, &ctx, &id).await?;
    let mut tx = state.db.begin().await?;
    let message = insert_message(&mut tx, &id, &content).await?;
    sqlx::query(r#"UPDATE assistant_chat SET "updatedAt" = NOW() WHERE id = $1"#)
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let reply = super::assistant_reply::reply(&state, &ctx, &id).await?;
    Ok((StatusCode::CREATED, Json(json!({ "message": message, "reply": reply }))))
}

/// The chat's title and last change, if it is this user's chat in this
/// account. Any other chat is reported as missing, never as forbidden.
async fn owned_chat(
    state: &AppState,
    ctx: &AdvertiserCtx,
    id: &str,
) -> AppResult<(String, NaiveDateTime)> {
    sqlx::query_as(
        r#"SELECT title, "updatedAt" FROM assistant_chat
           WHERE id = $1 AND "advertiserId" = $2 AND "userId" = $3"#,
    )
    .bind(id)
    .bind(&ctx.advertiser.id)
    .bind(&ctx.session.user.id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)
}

async fn insert_message(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    chat_id: &str,
    content: &str,
) -> AppResult<Value> {
    let id = helpers::cuid();
    let at: NaiveDateTime = sqlx::query_scalar(
        r#"INSERT INTO assistant_message (id, "chatId", role, content, "createdAt")
           VALUES ($1, $2, 'user', $3, NOW()) RETURNING "createdAt""#,
    )
    .bind(&id)
    .bind(chat_id)
    .bind(content)
    .fetch_one(&mut **tx)
    .await?;
    Ok(message_json(&id, "user", content, at, None))
}

/// `toolCalls` lists the data an assistant reply was based on.
pub(super) fn message_json(
    id: &str,
    role: &str,
    content: &str,
    at: NaiveDateTime,
    calls: Option<&Value>,
) -> Value {
    json!({ "id": id, "role": role, "content": content, "createdAt": iso(at), "toolCalls": calls })
}
