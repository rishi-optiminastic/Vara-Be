//! One Meta ad and its creative, flattened into what a Varaads ad needs.
//! Meta keeps an ad's text and image in several shapes (a link ad, a carousel,
//! a video, a dynamic-creative feed, or an existing Page post); each is read
//! here into the same fields.

use serde_json::Value;

use super::s;

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub headline: Option<String>,
    pub description: Option<String>,
    pub link: Option<String>,
    pub image_url: Option<String>,
    pub image_hash: Option<String>,
}

#[derive(Debug, Default)]
pub struct Ad {
    pub meta_id: String,
    pub ad_set_meta_id: String,
    pub name: String,
    pub status: String,
    /// IMAGE, CAROUSEL, VIDEO, CATALOG or POST (no link or image found).
    pub kind: String,
    pub headlines: Vec<String>,
    pub bodies: Vec<String>,
    pub descriptions: Vec<String>,
    pub link: Option<String>,
    pub cta: Option<String>,
    pub image_url: Option<String>,
    pub image_hash: Option<String>,
    pub page_id: Option<String>,
    pub cards: Vec<Card>,
    /// Video ads: Meta's video id and a still from it. The video is never downloaded.
    pub video_id: Option<String>,
    pub video_thumb: Option<String>,
}

fn texts(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|t| s(t, "text").or_else(|| s(t, "website_url"))).collect())
        .unwrap_or_default()
}

fn push(list: &mut Vec<String>, v: Option<String>) {
    if let Some(x) = v {
        if !list.contains(&x) {
            list.push(x);
        }
    }
}

fn link_data(ad: &mut Ad, d: &Value) {
    push(&mut ad.headlines, s(d, "name"));
    push(&mut ad.bodies, s(d, "message"));
    push(&mut ad.descriptions, s(d, "description"));
    ad.link = s(d, "link").or_else(|| d.pointer("/call_to_action/value/link").and_then(Value::as_str).map(str::to_string));
    ad.cta = d.pointer("/call_to_action/type").and_then(Value::as_str).map(str::to_string).or(ad.cta.take());
    ad.image_hash = s(d, "image_hash").or(ad.image_hash.take());
    ad.image_url = ad.image_url.take().or_else(|| s(d, "picture"));
    ad.cards = d
        .get("child_attachments")
        .and_then(Value::as_array)
        .map(|cards| {
            cards
                .iter()
                .map(|c| Card {
                    headline: s(c, "name"),
                    description: s(c, "description"),
                    link: s(c, "link").or_else(|| ad.link.clone()),
                    image_url: s(c, "picture"),
                    image_hash: s(c, "image_hash"),
                })
                .collect()
        })
        .unwrap_or_default();
    ad.kind = if ad.cards.is_empty() { "IMAGE" } else { "CAROUSEL" }.into();
}

fn feed(ad: &mut Ad, f: &Value) {
    for t in texts(f.get("titles")) {
        push(&mut ad.headlines, Some(t));
    }
    for t in texts(f.get("bodies")) {
        push(&mut ad.bodies, Some(t));
    }
    for t in texts(f.get("descriptions")) {
        push(&mut ad.descriptions, Some(t));
    }
    ad.link = ad.link.take().or_else(|| texts(f.get("link_urls")).into_iter().next());
    ad.cta = ad.cta.take().or_else(|| f.pointer("/call_to_action_types/0").and_then(Value::as_str).map(str::to_string));
    let first_image = f.pointer("/images/0");
    ad.image_hash = ad.image_hash.take().or_else(|| first_image.and_then(|i| s(i, "hash")));
    ad.image_url = ad.image_url.take().or_else(|| first_image.and_then(|i| s(i, "url")));
    let has_video = f.get("videos").and_then(Value::as_array).is_some_and(|v| !v.is_empty());
    if let Some(v) = f.pointer("/videos/0") {
        ad.video_id = ad.video_id.take().or_else(|| s(v, "video_id"));
        ad.video_thumb = ad.video_thumb.take().or_else(|| s(v, "thumbnail_url"));
    }
    ad.kind = if first_image.is_none() && has_video { "VIDEO" } else { "IMAGE" }.into();
}

fn story(ad: &mut Ad, spec: &Value) {
    ad.page_id = s(spec, "page_id");
    if let Some(d) = spec.get("link_data") {
        link_data(ad, d);
    } else if let Some(d) = spec.get("video_data") {
        push(&mut ad.headlines, s(d, "title"));
        push(&mut ad.bodies, s(d, "message"));
        ad.link = d.pointer("/call_to_action/value/link").and_then(Value::as_str).map(str::to_string);
        ad.video_id = s(d, "video_id").or(ad.video_id.take());
        ad.video_thumb = s(d, "image_url").or(ad.video_thumb.take());
        ad.kind = "VIDEO".into();
    } else if let Some(d) = spec.get("photo_data") {
        push(&mut ad.bodies, s(d, "caption"));
        ad.image_hash = s(d, "image_hash");
        ad.image_url = ad.image_url.take().or_else(|| s(d, "url"));
        ad.kind = "IMAGE".into();
    } else if spec.get("template_data").is_some() {
        ad.kind = "CATALOG".into();
    }
}

pub fn ad(v: &Value) -> Option<Ad> {
    let c = v.get("creative").cloned().unwrap_or(Value::Null);
    let mut ad = Ad {
        meta_id: s(v, "id")?,
        ad_set_meta_id: s(v, "adset_id")?,
        name: s(v, "name").unwrap_or_default(),
        status: s(v, "effective_status").unwrap_or_else(|| "UNKNOWN".into()),
        kind: "POST".into(),
        cta: s(&c, "call_to_action_type"),
        image_url: s(&c, "image_url"),
        image_hash: s(&c, "image_hash"),
        ..Ad::default()
    };
    push(&mut ad.headlines, s(&c, "title"));
    push(&mut ad.bodies, s(&c, "body"));
    if let Some(spec) = c.get("object_story_spec") {
        story(&mut ad, spec);
    }
    if let Some(f) = c.get("asset_feed_spec") {
        feed(&mut ad, f);
    }
    ad.link = ad.link.or_else(|| s(&c, "link_url")).or_else(|| s(&c, "object_url"));
    if s(&c, "video_id").is_some() && ad.kind != "CAROUSEL" {
        ad.kind = "VIDEO".into();
    }
    if ad.kind == "VIDEO" {
        ad.video_id = ad.video_id.or_else(|| s(&c, "video_id"));
        ad.video_thumb = ad.video_thumb.or_else(|| s(&c, "thumbnail_url")).or_else(|| ad.image_url.clone());
    }
    if ad.kind == "POST" && (ad.image_url.is_some() || ad.image_hash.is_some()) && ad.link.is_some() {
        ad.kind = "IMAGE".into();
    }
    Some(ad)
}
