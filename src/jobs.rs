//! Daily background jobs: at 04:00 IST reconcile yesterday's Razorpay
//! settlements and run the ledger consistency check. Both are idempotent,
//! so a second instance running them too is harmless. LEDGER_JOBS=off
//! disables them (e.g. for local test runs).

use chrono::{Duration, FixedOffset, NaiveTime, Utc};

use crate::{ledger::check, recon, state::AppState};

fn ist() -> FixedOffset {
    FixedOffset::east_opt(5 * 3600 + 1800).expect("valid IST offset")
}

fn until_next_run() -> std::time::Duration {
    let now = Utc::now().with_timezone(&ist());
    let at = NaiveTime::from_hms_opt(4, 0, 0).expect("valid time");
    let mut next = now.date_naive().and_time(at);
    if next <= now.naive_local() {
        next += Duration::days(1);
    }
    (next - now.naive_local()).to_std().unwrap_or(std::time::Duration::from_secs(3600))
}

pub fn spawn(state: AppState) {
    if std::env::var("LEDGER_JOBS").map(|v| v == "off").unwrap_or(false) {
        tracing::info!("daily ledger jobs disabled (LEDGER_JOBS=off)");
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(until_next_run()).await;
            run_once(&state).await;
        }
    });
}

async fn run_once(state: &AppState) {
    let yesterday = Utc::now().with_timezone(&ist()).date_naive() - Duration::days(1);
    if state.razorpay.is_some() {
        if let Err(e) = recon::run(state, yesterday).await {
            tracing::error!(error = %e, day = %yesterday, "daily settlement reconciliation failed");
        }
    }
    match check::run(&state.db).await {
        Ok(report) if report.ok => tracing::info!("daily ledger check passed"),
        Ok(report) => tracing::error!(report = ?report, "daily ledger check FOUND MISMATCHES"),
        Err(e) => tracing::error!(error = %e, "daily ledger check failed to run"),
    }
}
