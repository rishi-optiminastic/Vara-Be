//! Publisher "Let's get you started": first site, payout country, terms.

use axum::{extract::State, Json};
use serde_json::{json, Value};

use crate::{
    auth::PublisherCtx,
    dto::onboarding::{site_host, SspOnboardingInput},
    entities::Publisher,
    error::{AppError, AppResult},
    handlers::ssp_sites,
    helpers::publisher_wallet,
    state::AppState,
};

pub async fn submit(
    State(state): State<AppState>,
    ctx: PublisherCtx,
    Json(input): Json<SspOnboardingInput>,
) -> AppResult<Json<Value>> {
    let site = input.validate()?;
    let site_name = site.as_deref().map(site_host);
    // Only once: the payout country can't be changed afterwards.
    let mut tx = state.db.begin().await?;
    let publisher = sqlx::query_as::<_, Publisher>(
        r#"UPDATE publisher SET
            "primaryUrl"       = $2,
            "siteName"         = COALESCE($3, "siteName"),
            "paymentCountry"   = $4,
            "wantsSuggestions" = $5,
            "termsVersion"     = $6,
            "termsAcceptedAt"  = NOW(),
            "onboardedAt"      = NOW(),
            "updatedAt"        = NOW()
           WHERE id = $1 AND "onboardedAt" IS NULL
           RETURNING *"#,
    )
    .bind(&ctx.publisher.id)
    .bind(&site)
    .bind(&site_name)
    .bind(&input.payment_country)
    .bind(input.wants_suggestions)
    .bind(&input.terms_version)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::Validation("Your publisher account is already set up".into()))?;
    if let (Some(url), Some(domain)) = (site.as_deref(), site_name.as_deref()) {
        ssp_sites::insert(&mut tx, &publisher.id, (url, domain)).await?;
    }
    tx.commit().await?;

    let wallet = publisher_wallet::get_or_create(&state, &publisher.id).await?;
    Ok(Json(json!({ "publisher": publisher, "wallet": wallet })))
}
