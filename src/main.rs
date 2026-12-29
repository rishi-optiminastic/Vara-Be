mod auth;
mod site_fetch;
mod config;
mod dto;
mod entities;
mod enums;
mod error;
mod ads_import;
mod assistant;
mod google_ads;
mod handlers;
mod helpers;
mod jobs;
mod ledger;
mod meta_ads;
mod razorpay;
mod recon;
mod routes;
mod session_cookie;
mod state;

use axum::http::{header, HeaderName, HeaderValue, Method};
use sqlx::postgres::PgPoolOptions;
use std::time::Duration;
use tokio::signal;
use tower_http::cors::CorsLayer;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::trace::{DefaultOnResponse, TraceLayer};
use tower_http::LatencyUnit;
use tracing::Level;
use tracing_subscriber::EnvFilter;

use crate::{config::Config, state::AppState};

const REQUEST_ID_HEADER: HeaderName = HeaderName::from_static("x-request-id");

#[tokio::main]
async fn main() {
    // Load .env from be/, then fall back to fe/.env.local for shared dev config.
    let _ = dotenvy::from_filename(".env");
    let _ = dotenvy::from_filename("../fe/.env.local");

    init_tracing();

    let config = Config::from_env();
    let db = PgPoolOptions::new()
        .max_connections(25)
        // Avoid eagerly warming connections — Neon cold-starts and the pooler
        // can stall the first handshake past our acquire timeout, leaving the
        // whole pool dead. Lazy is fine for a dev/serverless DB.
        .min_connections(0)
        .acquire_timeout(Duration::from_secs(15))
        .idle_timeout(Some(Duration::from_secs(600)))
        .max_lifetime(Some(Duration::from_secs(1800)))
        .test_before_acquire(false)
        .connect_lazy(&config.database_url)
        .expect("failed to build database pool");

    let bind_addr = config.bind_addr.clone();
    let allowed_origins: Vec<HeaderValue> = config
        .allowed_origins
        .iter()
        .map(|o| o.parse::<HeaderValue>().expect("invalid allowed origin"))
        .collect();
    tracing::info!(origins = ?config.allowed_origins, "cors allowed origins");
    let state = AppState {
        db,
        auth_secret: config.better_auth_secret.clone().into(),
        internal_api_token: config.internal_api_token.clone().map(Into::into),
        razorpay: razorpay::Razorpay::from_env().map(std::sync::Arc::new),
        site_fetch: site_fetch::SiteFetcher::from_env(),
        ad_tag_url: std::env::var("AD_TAG_URL")
            .ok()
            .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
            .unwrap_or_else(|| "https://ads.varaads.com/tag.js".to_string())
            .into(),
        google_ads: google_ads::GoogleAds::from_env(),
        meta_ads: meta_ads::MetaAds::from_env(),
        assistant: assistant::openrouter::OpenRouter::from_env(),
    };
    match state.razorpay.as_deref() {
        Some(r) => tracing::info!(webhook_secret = r.has_webhook_secret(), "razorpay top-ups enabled"),
        None => tracing::warn!("RAZORPAY_KEY_ID/RAZORPAY_KEY_SECRET not set; wallet top-ups disabled"),
    }
    match state.assistant.as_deref() {
        Some(a) => tracing::info!(model = %a.model, "ads assistant enabled"),
        None => tracing::warn!("OPENROUTER_API_KEY not set; ads assistant replies disabled"),
    }
    jobs::spawn(state.clone());
    match state.google_ads.clone() {
        Some(g) => {
            tracing::info!("google ads import enabled");
            google_ads::job::spawn(state.db.clone(), g);
        }
        None => tracing::warn!("GOOGLE_ADS_* or INTEGRATIONS_ENCRYPTION_KEY not set; google ads import disabled"),
    }
    match state.meta_ads.clone() {
        Some(m) => {
            tracing::info!(via = if m.uses_composio() { "composio" } else { "meta app" }, "meta ads import enabled");
            meta_ads::job::spawn(state.db.clone(), m);
        }
        None => tracing::warn!("META_ADS_REDIRECT_URI, INTEGRATIONS_ENCRYPTION_KEY and COMPOSIO_* or META_APP_* not set; meta ads import disabled"),
    }

    let cors = CorsLayer::new()
        .allow_origin(allowed_origins)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PATCH,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            header::COOKIE,
            HeaderName::from_static("x-vara-advertiser-id"),
        ])
        .allow_credentials(true);

    let trace = TraceLayer::new_for_http()
        // Path only: query strings can carry one-time secrets (the Google Ads OAuth
        // callback's `code` and `state`), which must never reach the logs.
        .make_span_with(|req: &axum::http::Request<axum::body::Body>| {
            tracing::info_span!("request", method = %req.method(), path = %req.uri().path())
        })
        .on_response(DefaultOnResponse::new().level(Level::INFO).latency_unit(LatencyUnit::Millis));

    let app = routes::build()
        .with_state(state)
        // Layers compose outer-to-inner. SetRequestId runs first so the id is
        // available to TraceLayer's spans, then Propagate copies it onto the
        // response headers.
        .layer(PropagateRequestIdLayer::new(REQUEST_ID_HEADER))
        .layer(trace)
        .layer(SetRequestIdLayer::new(REQUEST_ID_HEADER, MakeRequestUuid))
        .layer(cors);

    let listener = tokio::net::TcpListener::bind(&bind_addr).await.expect("failed to bind");
    tracing::info!(addr = %bind_addr, "vara backend listening");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("server error");

    tracing::info!("shutdown complete");
}

fn init_tracing() {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn"));
    let json = std::env::var("LOG_FORMAT").as_deref() == Ok("json");
    let builder = tracing_subscriber::fmt().with_env_filter(filter).with_target(true);
    if json {
        builder.json().init();
    } else {
        builder.init();
    }
}

/// Wait for Ctrl-C (local dev) OR SIGTERM (k8s, docker). Either triggers
/// `with_graceful_shutdown` which stops accepting new connections and waits
/// for in-flight requests to finish.
async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c().await.expect("failed to install Ctrl-C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => tracing::info!("shutdown: Ctrl-C received"),
        _ = terminate => tracing::info!("shutdown: SIGTERM received"),
    }
}
