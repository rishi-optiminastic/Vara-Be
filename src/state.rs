use std::sync::Arc;

use sqlx::PgPool;

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    /// BETTER_AUTH_SECRET: verifies Better Auth session cookie signatures.
    pub auth_secret: Arc<str>,
    /// INTERNAL_API_TOKEN for server-to-server endpoints; None disables them.
    pub internal_api_token: Option<Arc<str>>,
    /// Razorpay client for wallet top-ups; None when keys are not configured.
    pub razorpay: Option<Arc<crate::razorpay::Razorpay>>,
    /// Safe fetcher for publisher pages (ad-code check, preview).
    pub site_fetch: crate::site_fetch::SiteFetcher,
    /// Public URL of the Varaads ad tag (AD_TAG_URL).
    pub ad_tag_url: Arc<str>,
    /// Google Ads import; None when its settings are missing.
    pub google_ads: Option<Arc<crate::google_ads::GoogleAds>>,
    /// Meta Ads import; None when its settings are missing.
    pub meta_ads: Option<Arc<crate::meta_ads::MetaAds>>,
    /// Ads assistant model (OpenRouter); None when OPENROUTER_API_KEY is missing.
    pub assistant: Option<Arc<crate::assistant::openrouter::OpenRouter>>,
}
