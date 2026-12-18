//! "Copy to Varaads" for an imported Meta campaign: a draft Varaads campaign
//! with its ad sets as ad groups and the ads that can run here. Images and
//! Page pictures are downloaded first (outside the transaction). One-time
//! copy: later changes on Meta don't touch the draft.

use std::collections::HashMap;

use chrono::Utc;
use serde_json::{json, Value};
use sqlx::Row;

use super::copy_map::{self, SourceAd, SourceCampaign};
use crate::{
    ads_import::{
        draft::{self, CopyRequest, Draft, ReadyAd},
        images::{self, Downloaded, ImageFetcher},
    },
    error::{AppError, AppResult},
    helpers::creatives::Dims,
    state::AppState,
};

const MAX_AD_SETS: i64 = 20;
const MAX_ADS: usize = 50;
const FOLDER: &str = "Meta Ads import";

struct Source {
    name: String,
    meta_id: String,
    account: String,
    campaign: SourceCampaign,
    sets: Vec<(String, Vec<SourceAd>)>,
}

async fn load(state: &AppState, advertiser: &str, id: &str) -> AppResult<Source> {
    let r = sqlx::query(
        r#"SELECT mc.name, mc."metaId", a.name, mc.objective, mc."budgetMicros", mc."budgetIsTotal", mc."startDate",
                  mc."endDate", a."currencyCode", mc.locations, mc."excludedDevices", mc."unsupportedTargeting",
                  (SELECT json_build_array(s."billingEvent", s."bidStrategy", s."bidAmountMicros")
                   FROM meta_ads_ad_set s WHERE s."campaignId" = mc.id ORDER BY s.name LIMIT 1)
           FROM meta_ads_campaign mc JOIN meta_ads_account a ON a.id = mc."accountId"
           JOIN meta_ads_connection c ON c.id = a."connectionId"
           WHERE mc.id = $1 AND c."advertiserId" = $2"#,
    )
    .bind(id)
    .bind(advertiser)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    let locations: Value = r.get(9);
    let first: Option<Value> = r.get(12);
    let first_set = first.map(|f| {
        let s = |i: usize| f.get(i).and_then(Value::as_str).map(str::to_string);
        (s(0), s(1), f.get(2).and_then(Value::as_i64))
    });
    let campaign = SourceCampaign {
        objective: r.get(3),
        budget_micros: r.get(4),
        budget_is_total: r.get(5),
        start: r.get(6),
        end: r.get(7),
        currency: r.get(8),
        locations: locations.as_array().cloned().unwrap_or_default(),
        excluded_devices: r.get(10),
        unsupported: r.get(11),
        first_set,
    };
    Ok(Source { name: r.get(0), meta_id: r.get(1), account: r.get(2), campaign, sets: load_sets(state, id).await? })
}

async fn load_sets(state: &AppState, campaign: &str) -> AppResult<Vec<(String, Vec<SourceAd>)>> {
    let sets = sqlx::query(r#"SELECT id, name FROM meta_ads_ad_set WHERE "campaignId" = $1 ORDER BY name LIMIT $2"#)
        .bind(campaign)
        .bind(MAX_AD_SETS)
        .fetch_all(&state.db)
        .await?;
    let mut out = Vec::new();
    for s in sets {
        let sid: String = s.get(0);
        let ads = sqlx::query(
            r#"SELECT "metaId", name, kind, headlines, bodies, descriptions, "linkUrl", "ctaType", "imageUrl",
                      "pageName", "logoUrl", cards
               FROM meta_ads_ad WHERE "adSetId" = $1 ORDER BY "metaId""#,
        )
        .bind(&sid)
        .fetch_all(&state.db)
        .await?
        .iter()
        .map(|a| SourceAd {
            meta_id: a.get(0), name: a.get(1), kind: a.get(2), headlines: a.get(3), bodies: a.get(4),
            descriptions: a.get(5), link: a.get(6), cta: a.get(7), image_url: a.get(8), page_name: a.get(9),
            logo_url: a.get(10), cards: a.get::<Value, _>(11).as_array().cloned().unwrap_or_default(),
        })
        .collect();
        out.push((s.get(1), ads));
    }
    Ok(out)
}

/// Downloads an image once; returns its size, or why it failed.
async fn download(fetcher: &ImageFetcher, files: &mut HashMap<String, Downloaded>, url: &str) -> Result<Dims, String> {
    if !files.contains_key(url) {
        let d = fetcher.fetch(url).await?;
        files.insert(url.to_string(), d);
    }
    let (width, height) = files[url].size;
    Ok(Dims { width, height })
}

async fn prepare_ads(src: &Source, fetcher: &ImageFetcher, notes: &mut Vec<String>) -> (Vec<ReadyAd>, HashMap<String, Downloaded>) {
    let (mut ready, mut files) = (Vec::new(), HashMap::new());
    for (group, (_, ads)) in src.sets.iter().enumerate() {
        for c in ads.iter().flat_map(|a| copy_map::candidates(a, &src.account)) {
            if ready.len() >= MAX_ADS {
                notes.push(format!("Only the first {MAX_ADS} ads were copied."));
                return (ready, files);
            }
            let c = match c {
                Ok(c) => c,
                Err(why) => {
                    notes.push(why);
                    continue;
                }
            };
            let size = match download(fetcher, &mut files, &c.image_url).await {
                Ok(s) => s,
                Err(why) => {
                    notes.push(format!("{}: {why}.", c.name));
                    continue;
                }
            };
            let plan = match copy_map::finish(c, size) {
                Ok(p) => p,
                Err(why) => {
                    notes.push(why);
                    continue;
                }
            };
            if let Some(n) = &plan.native {
                if let Err(why) = download(fetcher, &mut files, &n.logo_url).await {
                    notes.push(format!("{}: the Page picture couldn't be copied ({why}).", plan.name));
                    continue;
                }
            }
            ready.push(ReadyAd { group, plan });
        }
    }
    (ready, files)
}

/// Only the downloaded files an ad uses are saved in the Asset library.
fn used(files: HashMap<String, Downloaded>, ads: &[ReadyAd]) -> HashMap<String, Downloaded> {
    let keep: Vec<&str> = ads
        .iter()
        .flat_map(|r| [Some(r.plan.image_url.as_str()), r.plan.native.as_ref().map(|n| n.logo_url.as_str())])
        .flatten()
        .collect();
    files.into_iter().filter(|(url, _)| keep.contains(&url.as_str())).collect()
}

/// Creates the draft. Returns the new campaign id, counts and notes.
pub async fn copy(state: &AppState, advertiser: &str, (id, req): (&str, CopyRequest)) -> AppResult<Value> {
    let src = load(state, advertiser, id).await?;
    let plan = copy_map::plan_campaign(&src.campaign, req.budget_micros, Utc::now().date_naive());
    let mut notes = plan.notes.clone();
    let (ads, files) = prepare_ads(&src, &ImageFetcher::from_env(&images::META), &mut notes).await;
    let d = Draft {
        advertiser,
        name: &src.name,
        fallback_name: format!("Meta campaign {}", src.meta_id),
        description: format!("Copied from Meta Ads ({}, campaign {}).", src.account, src.meta_id),
        folder: FOLDER,
        plan: &plan,
        groups: src.sets.iter().map(|(name, _)| name.clone()).collect(),
        files: used(files, &ads),
        ads,
    };
    let mut w = draft::write(state, d, &req).await?;
    notes.append(&mut w.notes);
    sqlx::query(r#"UPDATE meta_ads_campaign SET "copiedCampaignId" = $2, "copiedAt" = NOW() WHERE id = $1"#)
        .bind(id)
        .bind(&w.campaign_id)
        .execute(&mut *w.tx)
        .await?;
    w.tx.commit().await?;
    Ok(json!({ "campaignId": w.campaign_id, "adGroups": w.ad_groups, "ads": w.ads, "notes": notes }))
}
