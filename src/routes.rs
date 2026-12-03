use axum::{
    routing::{delete, get, patch, post, put},
    Router,
};

use crate::{handlers, state::AppState};

pub fn build() -> Router<AppState> {
    Router::new()
        // Liveness (process up) and readiness (DB reachable). Keep `/health`
        // as a back-compat alias of liveness.
        .route("/", get(handlers::health::liveness))
        .route("/health", get(handlers::health::liveness))
        // Session probe used by the Next.js server components.
        .route("/api/auth/session", get(handlers::auth_session::get))
        // Advertiser accounts (multi-account-under-one-login switcher)
        .route(
            "/api/advertisers",
            get(handlers::advertisers::list).post(handlers::advertisers::create),
        )
        .route("/api/advertisers/:id/activate", post(handlers::advertisers::activate))
        // Campaigns
        .route("/api/campaigns", get(handlers::campaigns::list).post(handlers::campaigns::create))
        .route(
            "/api/campaigns/:id",
            get(handlers::campaigns::get)
                .patch(handlers::campaigns::update)
                .delete(handlers::campaigns::delete),
        )
        .route("/api/campaigns/:id/metrics", get(handlers::campaigns::metrics))
        .route("/api/campaigns/:id/targeting", put(handlers::campaigns::put_targeting))
        // Ad groups
        .route("/api/ad-groups", get(handlers::ad_groups::list).post(handlers::ad_groups::create))
        .route(
            "/api/ad-groups/:id",
            get(handlers::ad_groups::get)
                .patch(handlers::ad_groups::update)
                .delete(handlers::ad_groups::delete),
        )
        // Creatives (legacy single-asset model)
        .route("/api/creatives", post(handlers::creatives::create))
        .route("/api/creatives/:id", delete(handlers::creatives::delete))
        // Assets (multi-format ads: reusable image/video/text primitives)
        .route("/api/assets", get(handlers::assets::list))
        .route("/api/assets/text", post(handlers::assets::create_text))
        .route("/api/assets/file", post(handlers::assets::create_file))
        .route("/api/assets/presign-upload", post(handlers::assets::presign_upload))
        .route("/api/assets/:id", delete(handlers::assets::delete_asset))
        // Ads (multi-format compositions of Assets, attached to an AdGroup)
        .route("/api/audiences", get(handlers::audiences::list).post(handlers::audiences::create))
        .route(
            "/api/audiences/:id",
            put(handlers::audiences::update).delete(handlers::audiences::delete),
        )

        .route("/api/ads", get(handlers::ads::list).post(handlers::ads::create))
        .route(
            "/api/ads/:id",
            get(handlers::ads::get).patch(handlers::ads::update).delete(handlers::ads::delete_ad),
        )
        // Onboarding (DSP)
        .route("/api/onboarding", post(handlers::onboarding::submit))
        // Early access
        .route("/api/early-access", post(handlers::early_access::submit))
        // Wallet
        .route("/api/wallet", get(handlers::wallet::get))
        // SSP
        .route(
            "/api/ssp/placements",
            get(handlers::ssp_placements::list).post(handlers::ssp_placements::create),
        )
        .route(
            "/api/ssp/placements/:id",
            patch(handlers::ssp_placements::update_status).delete(handlers::ssp_placements::delete),
        )
        .route("/api/ssp/onboarding", post(handlers::ssp_onboarding::submit))
        .route("/api/ssp/payouts", post(handlers::ssp_payouts::withdraw))
        .route("/api/ssp/payouts/:id/confirm", post(handlers::ssp_payouts::confirm))
        .route("/api/ssp/statements/finalize", post(handlers::ssp_payouts::finalize_statement))
        .route("/api/ssp/earnings/credit", post(handlers::ssp_payouts::credit_earning))
        // Page-data endpoints (used by Next.js Server Components)
        .route("/api/page/dsp/dashboard", get(handlers::page_data::dsp_dashboard))
        .route("/api/page/dsp/wallet", get(handlers::page_data::dsp_wallet_page))
        .route("/api/page/ssp/dashboard", get(handlers::page_data::ssp_dashboard))
        .route("/api/page/ssp/payouts", get(handlers::page_data::ssp_payouts_page))
        .route("/api/page/ssp/statements/:id", get(handlers::page_data::ssp_statement_detail))
        .route("/api/me/dsp", get(handlers::page_data::me_dsp))
        .route("/api/me/ssp", get(handlers::page_data::me_ssp))
}
