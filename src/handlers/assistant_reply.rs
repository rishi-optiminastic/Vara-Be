//! The assistant's reply to a new question, saved in the same chat. Replies are
//! limited per advertising account per day (ASSISTANT_DAILY_LIMIT, default 100).

use chrono::NaiveDateTime;
use serde_json::Value;

use crate::{
    assistant::{agent, tools::Ctx},
    auth::AdvertiserCtx,
    error::AppResult,
    helpers,
    state::AppState,
};

/// Messages of the chat sent to the model, the newest last.
const HISTORY: i64 = 20;

fn daily_limit() -> i64 {
    std::env::var("ASSISTANT_DAILY_LIMIT")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .filter(|n: &i64| *n > 0)
        .unwrap_or(100)
}

async fn replies_today(state: &AppState, advertiser: &str) -> AppResult<i64> {
    Ok(sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM assistant_message m JOIN assistant_chat c ON c.id = m."chatId"
           WHERE c."advertiserId" = $1 AND m.role = 'assistant' AND m."inputTokens" IS NOT NULL
             AND m."createdAt" > NOW() - INTERVAL '24 hours'"#,
    )
    .bind(advertiser)
    .fetch_one(&state.db)
    .await?)
}

async fn history(state: &AppState, chat: &str) -> AppResult<Vec<(String, String)>> {
    let mut rows: Vec<(String, String)> = sqlx::query_as(
        r#"SELECT role, content FROM assistant_message WHERE "chatId" = $1 ORDER BY "createdAt" DESC, id DESC LIMIT $2"#,
    )
    .bind(chat)
    .bind(HISTORY)
    .fetch_all(&state.db)
    .await?;
    rows.reverse();
    // The model expects the conversation to start with a question.
    while rows.first().is_some_and(|(r, _)| r != "user") {
        rows.remove(0);
    }
    Ok(rows)
}

async fn save(state: &AppState, chat: &str, a: &agent::Answer, counted: bool) -> AppResult<Value> {
    let id = helpers::cuid();
    let tokens = |n: i64| counted.then_some(n.min(i32::MAX as i64) as i32);
    let mut tx = state.db.begin().await?;
    let at: NaiveDateTime = sqlx::query_scalar(
        r#"INSERT INTO assistant_message (id, "chatId", role, content, "toolCalls", "inputTokens", "outputTokens", "createdAt")
           VALUES ($1, $2, 'assistant', $3, $4, $5, $6, NOW()) RETURNING "createdAt""#,
    )
    .bind(&id)
    .bind(chat)
    .bind(&a.text)
    .bind(counted.then(|| a.tool_calls.clone()))
    .bind(tokens(a.input_tokens))
    .bind(tokens(a.output_tokens))
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(r#"UPDATE assistant_chat SET "updatedAt" = NOW() WHERE id = $1"#)
        .bind(chat)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(super::assistant::message_json(
        &id,
        "assistant",
        &a.text,
        at,
        counted.then_some(&a.tool_calls),
    ))
}

fn note(text: &str) -> agent::Answer {
    agent::Answer {
        text: text.into(),
        tool_calls: Value::Array(vec![]),
        input_tokens: 0,
        output_tokens: 0,
    }
}

/// Answers the chat's latest question. None when no model is set up.
pub async fn reply(state: &AppState, ctx: &AdvertiserCtx, chat: &str) -> AppResult<Option<Value>> {
    let Some(model) = state.assistant.as_deref() else { return Ok(None) };
    if replies_today(state, &ctx.advertiser.id).await? >= daily_limit() {
        let msg = note("This ad account has reached today's limit of assistant replies. Please try again tomorrow.");
        return save(state, chat, &msg, false).await.map(Some);
    }
    let tools = Ctx {
        db: &state.db,
        advertiser: &ctx.advertiser.id,
        today: chrono::Utc::now().date_naive(),
    };
    let history = history(state, chat).await?;
    match agent::answer(model, &tools, &ctx.advertiser.project_name, &history).await {
        Ok(a) => save(state, chat, &a, true).await.map(Some),
        Err(e) => {
            tracing::warn!(error = %e, "assistant reply failed");
            let msg = note("Sorry, I couldn't answer just now. Please try again in a minute.");
            save(state, chat, &msg, false).await.map(Some)
        }
    }
}
