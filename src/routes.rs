use axum::{
    extract::DefaultBodyLimit,
    routing::{delete, get, patch, post, put},
    Router,
};

use crate::{dto::asset_library::MAX_UPLOAD_BYTES, handlers, state::AppState};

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
        .route("/api/advertisers/:id", patch(handlers::advertisers::rename))
        .route("/api/advertisers/:id/activate", post(handlers::advertisers::activate))
        .route("/api/advertisers/:id/default", post(handlers::advertisers::make_default))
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
        .route(
            "/api/campaigns/:id/assets",
            get(handlers::asset_assignment::get_campaign).put(handlers::asset_assignment::put_campaign),
        )
        .route(
            "/api/campaigns/:id/creatives",
            get(handlers::campaign_creatives::get).put(handlers::campaign_creatives::put),
        )
        .route(
            "/api/ad-groups/:id/assets",
            get(handlers::asset_assignment::get_ad_group).put(handlers::asset_assignment::put_ad_group),
        )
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
        .route("/api/creatives/:id/ad-group", put(handlers::creatives::set_ad_group))
        // Assets (multi-format ads: reusable image/video/text primitives)
        .route("/api/assets", get(handlers::assets::list))
        .route("/api/assets/text", post(handlers::assets::create_text))
        .route("/api/assets/file", post(handlers::assets::create_file))
        .route("/api/assets/presign-upload", post(handlers::assets::presign_upload))
        .route("/api/assets/:id", delete(handlers::assets::delete_asset))
        // Asset library: folders, uploads (raw body), and serving uploaded files
        .route(
            "/api/asset-folders",
            get(handlers::asset_library::list_folders).post(handlers::asset_library::create_folder),
        )
        .route(
            "/api/assets/upload",
            post(handlers::asset_library::upload).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)),
        )
        .route("/api/assets/:id/content", get(handlers::asset_library::content))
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
        // Wallet top-ups (Razorpay). The webhook is called by Razorpay
        // directly and authenticated by its HMAC signature, not a session.
        .route("/api/wallet/topup/order", post(handlers::payments::create_order))
        .route("/api/wallet/topup/verify", post(handlers::payments::verify))
        .route("/api/payments/razorpay/webhook", post(handlers::payments::razorpay_webhook))
        // Ledger: spend batches from the ad server (internal token only), and
        // the consistency check / settlement reconciliation (admin or token).
        .route("/api/internal/spend", post(handlers::ledger::record_spend))
        .route("/api/internal/ledger/check", get(handlers::ledger::check_internal))
        .route("/api/internal/reconcile/razorpay", post(handlers::ledger::reconcile_internal))
        .route("/api/admin/ledger/check", get(handlers::ledger::check_admin))
        .route("/api/admin/reconcile/razorpay", post(handlers::ledger::reconcile_admin))
        // Creative review queue (audit #29), admin only.
        .route("/api/admin/creatives/review", get(handlers::creative_review::queue))
        .route("/api/admin/creatives/:id/review", post(handlers::creative_review::decide))
        .route("/api/admin/assets/:id/content", get(handlers::creative_review::asset_content))
        // SSP
        .route(
            "/api/ssp/placements",
            get(handlers::ssp_placements::list).post(handlers::ssp_placements::create),
        )
        .route(
            "/api/ssp/placements/:id",
            patch(handlers::ssp_placements::update_status).delete(handlers::ssp_placements::delete),
        )
        .route("/api/ssp/placements/:id/code", get(handlers::ssp_placements::code))
        .route("/api/ssp/onboarding", post(handlers::ssp_onboarding::submit))
        .route(
            "/api/ssp/payment-profile",
            get(handlers::ssp_payment_profile::get).put(handlers::ssp_payment_profile::put),
        )
        .route("/api/ssp/sites", get(handlers::ssp_sites::list).post(handlers::ssp_sites::add))
        .route("/api/ssp/sites/:id", patch(handlers::ssp_sites::update).delete(handlers::ssp_sites::remove))
        .route("/api/ssp/sites/:id/verify", post(handlers::ssp_site_ads::verify))
        .route("/api/ssp/sites/:id/preview", get(handlers::ssp_site_ads::preview))
        .route("/api/ssp/sites/:id/ad-settings", put(handlers::ssp_site_ads::save_settings))
        .route("/api/ssp/ad-code", get(handlers::ssp_site_ads::ad_code))
        .route(
            "/api/ssp/brand-safety",
            get(handlers::ssp_brand_safety::get).put(handlers::ssp_brand_safety::put),
        )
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
        .route("/api/me/dsp/profile", patch(handlers::profile::update))
        .route("/api/search", get(handlers::search::search))
        .route("/api/notifications", get(handlers::notifications::list))
        .route(
            "/api/assistant/chats",
            get(handlers::assistant::list_chats).post(handlers::assistant::create_chat),
        )
        .route("/api/assistant/chats/:id", get(handlers::assistant::get_chat))
        .route("/api/assistant/chats/:id/messages", post(handlers::assistant::add_message))
        .route(
            "/api/billing/profile",
            get(handlers::billing::get_profile).put(handlers::billing::put_profile),
        )
        .route("/api/billing/documents", get(handlers::billing::list_documents))
        .route(
            "/api/integrations/google-ads",
            get(handlers::google_ads::status).delete(handlers::google_ads::disconnect),
        )
        .route("/api/integrations/google-ads/connect", post(handlers::google_ads::connect))
        .route("/api/integrations/google-ads/callback", get(handlers::google_ads::callback))
        .route("/api/integrations/google-ads/accounts/refresh", post(handlers::google_ads::refresh_accounts))
        .route("/api/integrations/google-ads/accounts/:id", put(handlers::google_ads::set_import))
        .route("/api/integrations/google-ads/accounts/:id/import", post(handlers::google_ads::import_now))
        .route("/api/integrations/google-ads/campaigns/:id/copy", post(handlers::google_ads::copy_campaign))
        .route(
            "/api/integrations/meta-ads",
            get(handlers::meta_ads::status).delete(handlers::meta_ads::disconnect),
        )
        .route("/api/integrations/meta-ads/connect", post(handlers::meta_ads::connect))
        .route("/api/integrations/meta-ads/callback", get(handlers::meta_ads::callback))
        .route("/api/integrations/meta-ads/accounts/refresh", post(handlers::meta_ads::refresh_accounts))
        .route("/api/integrations/meta-ads/accounts/:id", put(handlers::meta_ads::set_import))
        .route("/api/integrations/meta-ads/accounts/:id/import", post(handlers::meta_ads::import_now))
        .route("/api/integrations/meta-ads/campaigns/:id/copy", post(handlers::meta_ads::copy_campaign))
        .route(
            "/api/campaign-draft",
            get(handlers::campaign_draft::get)
                .put(handlers::campaign_draft::put)
                .delete(handlers::campaign_draft::delete),
        )
        .route("/api/me/ssp", get(handlers::page_data::me_ssp))
}
