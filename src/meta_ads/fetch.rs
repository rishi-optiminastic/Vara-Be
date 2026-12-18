//! Reads one Meta ad account: campaigns, ad sets, ads, 30-day metrics, the
//! images behind image hashes, and each Page's name and picture (the logo of
//! a copied native ad). Only GET requests.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::{
    client::{MResult, MetaClient, MetaError},
    rows,
};

/// Image hashes looked up per request, and Pages looked up per import.
const HASHES_PER_CALL: usize = 50;
const MAX_PAGES: usize = 25;

#[derive(Clone)]
pub struct Image {
    pub url: String,
    pub width: Option<i32>,
    pub height: Option<i32>,
}

pub struct Fetched {
    pub campaigns: Vec<rows::Campaign>,
    pub metrics: HashMap<String, rows::Metrics>,
    pub ad_sets: Vec<rows::AdSet>,
    pub ads: Vec<rows::Ad>,
    /// Image hash -> image.
    pub images: HashMap<String, Image>,
    /// Page id -> (name, picture URL).
    pub pages: HashMap<String, (Option<String>, Option<String>)>,
}

async fn images(client: &MetaClient, token: &str, account: &str, ads: &[rows::Ad]) -> MResult<HashMap<String, Image>> {
    let mut hashes: Vec<String> = Vec::new();
    for a in ads {
        let card_hashes = a.cards.iter().filter_map(|c| c.image_hash.clone());
        for h in a.image_hash.clone().into_iter().chain(card_hashes) {
            if !hashes.contains(&h) {
                hashes.push(h);
            }
        }
    }
    let mut out = HashMap::new();
    for chunk in hashes.chunks(HASHES_PER_CALL) {
        let list = serde_json::to_string(chunk).unwrap_or_else(|_| "[]".into());
        let path = format!("act_{account}/adimages");
        let rows = client.list(token, &path, &[("hashes", &list), ("fields", "hash,url,width,height")]).await?;
        for r in rows {
            let (Some(hash), Some(url)) = (r.get("hash").and_then(Value::as_str), r.get("url").and_then(Value::as_str)) else { continue };
            let dim = |k: &str| r.get(k).and_then(Value::as_i64).and_then(|n| i32::try_from(n).ok());
            out.insert(hash.to_string(), Image { url: url.to_string(), width: dim("width"), height: dim("height") });
        }
    }
    Ok(out)
}

/// A Page's name and a large picture. Pages the person can't read are skipped.
async fn page(client: &MetaClient, token: &str, id: &str) -> MResult<(Option<String>, Option<String>)> {
    let name = match client.get(token, id, &[("fields", "name")]).await {
        Ok(v) => v.get("name").and_then(Value::as_str).map(str::to_string),
        Err(MetaError::Reconnect) => return Err(MetaError::Reconnect),
        Err(MetaError::Failed(_)) => None,
    };
    let pic = match client.get(token, &format!("{id}/picture"), &[("redirect", "false"), ("width", "600"), ("height", "600")]).await {
        Ok(v) => v.pointer("/data/url").and_then(Value::as_str).map(str::to_string),
        Err(MetaError::Reconnect) => return Err(MetaError::Reconnect),
        Err(MetaError::Failed(_)) => None,
    };
    Ok((name, pic))
}

pub async fn fetch(client: &MetaClient, token: &str, account: &str) -> MResult<Fetched> {
    let act = format!("act_{account}");
    let list = |edge: &'static str, fields: &'static str, limit: &'static str| {
        let path = format!("{act}/{edge}");
        async move { client.list(token, &path, &[("fields", fields), ("limit", limit)]).await }
    };
    let campaigns = list("campaigns", rows::F_CAMPAIGNS, "200").await?.iter().filter_map(rows::campaign).collect();
    let ad_sets = list("adsets", rows::F_AD_SETS, "200").await?.iter().filter_map(rows::ad_set).collect();
    let ads: Vec<rows::Ad> = list("ads", rows::F_ADS, "100").await?.iter().filter_map(rows::ad).collect();
    let insights = client
        .list(token, &format!("{act}/insights"), &[("level", "campaign"), ("date_preset", "last_30d"), ("fields", rows::F_INSIGHTS), ("limit", "500")])
        .await?;
    let metrics = insights.iter().filter_map(rows::metrics).collect();
    let images = images(client, token, account, &ads).await?;
    let mut pages = HashMap::new();
    let ids: HashSet<String> =
        ads.iter().filter_map(|a| a.page_id.clone()).filter(|id| id.chars().all(|c| c.is_ascii_digit())).collect();
    for id in ids.into_iter().take(MAX_PAGES) {
        let p = page(client, token, &id).await?;
        pages.insert(id, p);
    }
    Ok(Fetched { campaigns, metrics, ad_sets, ads, images, pages })
}
