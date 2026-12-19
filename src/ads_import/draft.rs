//! Writes a copied campaign as a draft Varaads campaign: the campaign and its
//! targeting, its ad groups, the downloaded images (into the Asset library,
//! pending review) and the ads. Everything happens in one transaction that the
//! caller commits after recording where the copy came from.

use std::collections::HashMap;

use sha2::{Digest, Sha256};

use super::{
    images::Downloaded,
    plan::{AdPlan, CampaignPlan},
};
use crate::{
    dto::{campaign::WizardAdGroup, creative_content::{CreativeContent, NativeFields}},
    entities::Campaign,
    enums::{CampaignStatus, Pacing, Vertical},
    error::{AppError, AppResult},
    helpers::{self, creative_insert, wizard_ad_group},
    ledger::Tx,
    state::AppState,
};

pub struct CopyRequest {
    pub vertical: Vertical,
    pub budget_micros: i64,
}

/// One ad group to create. `imported` is what it keeps from the source ad
/// set (shown for reference); `daily_cap` overrides the campaign's cap.
pub struct DraftGroup {
    pub name: String,
    pub imported: Option<serde_json::Value>,
    pub daily_cap: Option<i64>,
}

impl DraftGroup {
    pub fn named(name: String) -> Self {
        Self { name, imported: None, daily_cap: None }
    }
}

/// One ad ready to write, with the index of its ad group in `Draft::groups`.
pub struct ReadyAd {
    pub group: usize,
    pub plan: AdPlan,
}

pub struct Draft<'a> {
    pub advertiser: &'a str,
    /// The source campaign's name, and the name to use if it's too short.
    pub name: &'a str,
    pub fallback_name: String,
    pub description: String,
    /// Asset library folder for the downloaded images.
    pub folder: &'static str,
    pub plan: &'a CampaignPlan,
    pub groups: Vec<DraftGroup>,
    pub ads: Vec<ReadyAd>,
    /// Downloaded images by their source URL.
    pub files: HashMap<String, Downloaded>,
}

pub struct Written<'t> {
    pub tx: Tx<'t>,
    pub campaign_id: String,
    pub ad_groups: usize,
    pub ads: usize,
    /// Ads the Varaads checks refused, as notes.
    pub notes: Vec<String>,
}

async fn folder(tx: &mut Tx<'_>, advertiser: &str, name: &str) -> AppResult<String> {
    let id: String = sqlx::query_scalar(
        r#"INSERT INTO asset_folder (id, "advertiserId", name, "createdAt", "updatedAt") VALUES ($1, $2, $3, NOW(), NOW())
           ON CONFLICT ("advertiserId", name) DO UPDATE SET "updatedAt" = NOW() RETURNING id"#,
    )
    .bind(helpers::cuid())
    .bind(advertiser)
    .bind(name)
    .fetch_one(&mut **tx)
    .await?;
    Ok(id)
}

/// Saves the downloaded images in the Asset library; returns url -> asset id.
async fn save_images(tx: &mut Tx<'_>, d: &Draft<'_>, campaign: &str) -> AppResult<HashMap<String, String>> {
    let folder = folder(tx, d.advertiser, d.folder).await?;
    let mut ids = HashMap::new();
    for (n, (url, f)) in d.files.iter().enumerate() {
        let id = helpers::cuid();
        let name: String = format!("{campaign} · image {}", n + 1).chars().take(120).collect();
        sqlx::query(
            r#"INSERT INTO asset (id, "advertiserId", "type", status, name, "folderId", "fileUrl", "fileMimeType",
                                  "fileBytes", width, height, "createdAt", "updatedAt")
               VALUES ($1, $2, 'IMAGE', 'PENDING_REVIEW', $3, $4, $5, $6, $7, $8, $9, NOW(), NOW())"#,
        )
        .bind(&id).bind(d.advertiser).bind(&name).bind(&folder).bind(format!("/api/assets/{id}/content"))
        .bind(f.mime).bind(f.bytes.len() as i32).bind(f.size.0).bind(f.size.1)
        .execute(&mut **tx)
        .await?;
        let digest: String = Sha256::digest(&f.bytes).iter().map(|b| format!("{b:02x}")).collect();
        sqlx::query(r#"INSERT INTO asset_blob ("assetId", data, sha256) VALUES ($1, $2, $3)"#)
            .bind(&id).bind(&f.bytes).bind(digest)
            .execute(&mut **tx)
            .await?;
        ids.insert(url.clone(), id);
    }
    Ok(ids)
}

async fn insert_campaign(tx: &mut Tx<'_>, d: &Draft<'_>, req: &CopyRequest) -> AppResult<Campaign> {
    let name: String = d.name.trim().chars().take(120).collect();
    let name = if name.chars().count() < 2 { d.fallback_name.clone() } else { name };
    let p = d.plan;
    let campaign = sqlx::query_as::<_, Campaign>(
        r#"INSERT INTO campaign (id, "advertiserId", name, description, vertical, objective, status, "pricingModel",
             "bidStrategy", pacing, "budgetMicros", "dailyCapMicros", "bidMicros", "startDate", "endDate",
             "brandSafetyKeywords", "createdAt", "updatedAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, '{}', NOW(), NOW()) RETURNING *"#,
    )
    .bind(helpers::cuid()).bind(d.advertiser).bind(&name).bind(&d.description)
    .bind(req.vertical).bind(p.objective).bind(CampaignStatus::Draft).bind(p.pricing).bind(p.strategy)
    .bind(Pacing::Standard).bind(req.budget_micros).bind(p.daily_cap_micros).bind(p.bid_micros)
    .bind(p.start).bind(p.end)
    .fetch_one(&mut **tx)
    .await?;
    sqlx::query(r#"INSERT INTO targeting (id, "campaignId", geos, "deviceTypes") VALUES ($1, $2, $3, $4)"#)
        .bind(helpers::cuid()).bind(&campaign.id).bind(&p.geos).bind(&p.devices)
        .execute(&mut **tx)
        .await?;
    Ok(campaign)
}

fn content(plan: &AdPlan, assets: &HashMap<String, String>) -> CreativeContent {
    CreativeContent {
        size: Some(format!("{}x{}", plan.slot.width, plan.slot.height)),
        asset_url: String::new(),
        asset_id: assets.get(&plan.image_url).cloned(),
        native: plan.native.as_ref().map(|n| NativeFields {
            headline: n.headline.clone(),
            description: n.description.clone(),
            cta_text: n.cta.clone(),
            brand_name: n.brand.clone(),
            logo_url: String::new(),
            logo_asset_id: assets.get(&n.logo_url).cloned(),
        }),
    }
}

async fn insert_groups(tx: &mut Tx<'_>, campaign: &Campaign, d: &Draft<'_>) -> AppResult<Vec<String>> {
    let mut ids = Vec::new();
    for g in &d.groups {
        let name: String = g.name.trim().chars().take(120).collect();
        let name = if name.chars().count() < 2 { "Ad group".to_string() } else { name };
        let targeting = wizard_ad_group::WizardTargeting { geos: &d.plan.geos, device_types: &d.plan.devices };
        let group = WizardAdGroup { name, audience_id: None };
        let id = wizard_ad_group::create(tx, campaign, &group, targeting).await?;
        // A cap above the whole budget would mean nothing, so it's left at the campaign's.
        let cap = g.daily_cap.filter(|c| *c <= campaign.budget_micros);
        sqlx::query(
            r#"UPDATE ad_group SET "importedSettings" = $2, "dailyCapMicros" = COALESCE($3, "dailyCapMicros") WHERE id = $1"#,
        )
        .bind(&id).bind(&g.imported).bind(cap)
        .execute(&mut **tx)
        .await?;
        ids.push(id);
    }
    Ok(ids)
}

/// Writes the draft. The returned transaction is not committed yet.
pub async fn write<'t>(state: &'t AppState, d: Draft<'_>, req: &CopyRequest) -> AppResult<Written<'t>> {
    let mut tx = state.db.begin().await?;
    let campaign = insert_campaign(&mut tx, &d, req).await?;
    let assets = save_images(&mut tx, &d, &campaign.name).await?;
    let group_ids = insert_groups(&mut tx, &campaign, &d).await?;
    let (mut ads, mut notes) = (0, Vec::new());
    for r in &d.ads {
        let new = creative_insert::NewCreative {
            campaign_id: &campaign.id,
            ad_group_id: group_ids.get(r.group).map(String::as_str),
            name: &r.plan.name,
            format: r.plan.format,
            click_url: &r.plan.click_url,
        };
        match creative_insert::insert(&mut tx, d.advertiser, (new, &content(&r.plan, &assets))).await {
            Ok(_) => ads += 1,
            Err(AppError::Validation(why)) => notes.push(format!("{}: {why}", r.plan.name)),
            Err(e) => return Err(e),
        }
    }
    Ok(Written { tx, campaign_id: campaign.id, ad_groups: group_ids.len(), ads, notes })
}
