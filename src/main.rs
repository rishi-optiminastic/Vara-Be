mod auth;
mod config;
mod dto;
mod entities;
mod enums;
mod error;
mod handlers;
mod helpers;
mod routes;
mod state;

use axum::http::{header, HeaderValue, Method};
use sqlx::postgres::PgPoolOptions;
use std::time::Duration;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

use crate::{config::Config, state::AppState};

#[tokio::main]
async fn main() {
    // Load .env from be/, then fall back to fe/.env.local for shared config.
    let _ = dotenvy::from_filename(".env");
    let _ = dotenvy::from_filename("../fe/.env.local");

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn")),
        )
        .init();

    let config = Config::from_env();
    let db = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(5))
        .connect(&config.database_url)
        .await
        .expect("failed to connect to database");

    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .expect("failed to build http client");

    let bind_addr = config.bind_addr.clone();
    let allowed_origin = config.allowed_origin.clone();

    let state = AppState { db, config, http };

    let cors = CorsLayer::new()
        .allow_origin(
            allowed_origin
                .parse::<HeaderValue>()
                .expect("invalid NEXT_PUBLIC_APP_URL"),
        )
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PATCH,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION, header::COOKIE])
        .allow_credentials(true);

    let app = routes::build()
        .with_state(state)
        .layer(cors)
        .layer(TraceLayer::new_for_http());

    let listener = tokio::net::TcpListener::bind(&bind_addr)
        .await
        .expect("failed to bind");
    tracing::info!(addr = %bind_addr, "vara backend listening");
    axum::serve(listener, app).await.expect("server error");
}
