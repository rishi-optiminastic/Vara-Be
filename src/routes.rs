use axum::{
    routing::{delete, get, patch, post, put},
    Router,
};

use crate::{handlers, state::AppState};

pub fn build() -> Router<AppState> {
    Router::new()
        .route("/health", get(handlers::health::health))
        // Campaigns
        .route(
            "/api/campaigns",
            get(handlers::campaigns::list).post(handlers::campaigns::create),
        )
        .route(
            "/api/campaigns/:id",
            get(handlers::campaigns::get)
                .patch(handlers::campaigns::update)
                .delete(handlers::campaigns::delete),
        )
        .route(
            "/api/campaigns/:id/metrics",
            get(handlers::campaigns::metrics),
        )
        .route(
            "/api/campaigns/:id/targeting",
            put(handlers::campaigns::put_targeting),
        )
        // Ad groups
        .route(
            "/api/ad-groups",
            get(handlers::ad_groups::list).post(handlers::ad_groups::create),
        )
        .route(
            "/api/ad-groups/:id",
            get(handlers::ad_groups::get)
                .patch(handlers::ad_groups::update)
                .delete(handlers::ad_groups::delete),
        )
        // Creatives
        .route("/api/creatives", post(handlers::creatives::create))
        .route("/api/creatives/:id", delete(handlers::creatives::delete))
        // Segments
        .route("/api/segments", get(handlers::segments::list))
        // Onboarding (DSP)
        .route("/api/onboarding", post(handlers::onboarding::submit))
        // Early access
        .route("/api/early-access", post(handlers::early_access::submit))
        // Wallet
        .route("/api/wallet", get(handlers::wallet::get))
        .route("/api/wallet/deposits", post(handlers::wallet::create_deposit))
        // SSP
        .route(
            "/api/ssp/placements",
            get(handlers::ssp_placements::list).post(handlers::ssp_placements::create),
        )
        .route(
            "/api/ssp/placements/:id",
            patch(handlers::ssp_placements::update_status)
                .delete(handlers::ssp_placements::delete),
        )
        .route("/api/ssp/onboarding", post(handlers::ssp_onboarding::submit))
        .route("/api/ssp/payouts", post(handlers::ssp_payouts::withdraw))
        .route(
            "/api/ssp/payouts/address",
            patch(handlers::ssp_payouts::update_address),
        )
        // Page-data endpoints (used by Next.js Server Components)
        .route("/api/page/dsp/dashboard", get(handlers::page_data::dsp_dashboard))
        .route("/api/page/dsp/wallet", get(handlers::page_data::dsp_wallet_page))
        .route("/api/page/ssp/dashboard", get(handlers::page_data::ssp_dashboard))
        .route("/api/page/ssp/payouts", get(handlers::page_data::ssp_payouts_page))
        .route(
            "/api/page/ssp/statements/:id",
            get(handlers::page_data::ssp_statement_detail),
        )
        .route("/api/me/dsp", get(handlers::page_data::me_dsp))
        .route("/api/me/ssp", get(handlers::page_data::me_ssp))
}
