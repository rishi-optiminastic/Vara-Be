//! Saves a creative after resolving its size, its image or video (a link,
//! or a file from the advertiser's Asset library) and its native text parts.

use sqlx::PgConnection;

use crate::dto::creative_content::{CreativeContent, NativeFields};
use crate::dto::ensure;
use crate::entities::Creative;
use crate::enums::CreativeFormat;
use crate::error::{AppError, AppResult};
use crate::helpers::{self, creatives::{fits, size_for, Dims}, validation::is_url};

pub struct NewCreative<'a> {
    pub campaign_id: &'a str,
    /// The ad group it belongs to, or `None` to serve in every ad group of the campaign (audit #23).
    pub ad_group_id: Option<&'a str>,
    pub name: &'a str,
    pub format: CreativeFormat,
    pub click_url: &'a str,
}

struct LibraryFile {
    kind: String,
    url: String,
    size: Option<Dims>,
}

async fn library_file(conn: &mut PgConnection, advertiser_id: &str, id: &str) -> AppResult<LibraryFile> {
    let row: Option<(String, Option<String>, Option<i32>, Option<i32>)> = sqlx::query_as(
        r#"SELECT "type"::text, "fileUrl", width, height FROM asset
           WHERE id = $1 AND "advertiserId" = $2 AND status <> 'ARCHIVED'"#,
    )
    .bind(id)
    .bind(advertiser_id)
    .fetch_optional(&mut *conn)
    .await?;
    let (kind, url, w, h) = row.ok_or_else(|| AppError::Validation("File not found in your Asset library".into()))?;
    let url = url.ok_or_else(|| AppError::Validation("That library item isn't a file".into()))?;
    let size = w.zip(h).map(|(width, height)| Dims { width, height });
    Ok(LibraryFile { kind, url, size })
}

fn picked_id(id: Option<&String>) -> Option<&str> {
    id.map(String::as_str).filter(|s| !s.is_empty())
}

/// The ad's image or video URL; a library file must have the slot's shape (audit #25).
async fn media_url(conn: &mut PgConnection, advertiser_id: &str, (format, content, slot): (CreativeFormat, &CreativeContent, Dims)) -> AppResult<String> {
    let Some(id) = picked_id(content.asset_id.as_ref()) else {
        ensure(is_url(content.asset_url.trim()), "Add the ad's image: upload a file or paste a link")?;
        return Ok(content.asset_url.trim().to_string());
    };
    ensure(format != CreativeFormat::Html5, "HTML5 ads need a link to the ad")?;
    let file = library_file(conn, advertiser_id, id).await?;
    let video = format == CreativeFormat::Video;
    ensure(file.kind == if video { "VIDEO" } else { "IMAGE" }, if video { "Pick a video file" } else { "Pick an image file" })?;
    let size = file.size.ok_or_else(|| AppError::Validation("We couldn't read this file's size; upload it again".into()))?;
    if !fits(size, slot) {
        return Err(AppError::Validation(format!(
            "The file is {}×{}. A {}×{} ad needs a file of that shape, at that size or larger.",
            size.width, size.height, slot.width, slot.height
        )));
    }
    Ok(file.url)
}

async fn logo_url(conn: &mut PgConnection, advertiser_id: &str, native: &NativeFields) -> AppResult<String> {
    let Some(id) = picked_id(native.logo_asset_id.as_ref()) else {
        ensure(is_url(native.logo_url.trim()), "The logo link must be a valid URL")?;
        return Ok(native.logo_url.trim().to_string());
    };
    let file = library_file(conn, advertiser_id, id).await?;
    ensure(file.kind == "IMAGE", "The logo must be an image")?;
    Ok(file.url)
}

/// An ad may only be placed in an ad group of its own campaign (audit #23).
pub async fn ensure_ad_group_in_campaign(conn: &mut PgConnection, ad_group_id: &str, campaign_id: &str) -> AppResult<()> {
    let found: Option<String> =
        sqlx::query_scalar(r#"SELECT id FROM ad_group WHERE id = $1 AND "campaignId" = $2"#)
            .bind(ad_group_id)
            .bind(campaign_id)
            .fetch_optional(&mut *conn)
            .await?;
    found.map(|_| ()).ok_or_else(|| AppError::Validation("Pick an ad group from this ad's campaign".into()))
}

pub async fn insert(conn: &mut PgConnection, advertiser_id: &str, (c, content): (NewCreative<'_>, &CreativeContent)) -> AppResult<Creative> {
    content.validate(c.format)?;
    if let Some(group) = c.ad_group_id {
        ensure_ad_group_in_campaign(conn, group, c.campaign_id).await?;
    }
    let slot = size_for(c.format, content.size.as_deref())?;
    let asset_url = media_url(conn, advertiser_id, (c.format, content, slot)).await?;
    let native = content.native.as_ref().filter(|_| c.format == CreativeFormat::Native);
    let logo = match native {
        Some(n) => Some(logo_url(conn, advertiser_id, n).await?),
        None => None,
    };
    let trimmed = |f: fn(&NativeFields) -> &String| native.map(|n| f(n).trim().to_string());
    let creative = sqlx::query_as::<_, Creative>(
        r#"INSERT INTO creative (id, "campaignId", "adGroupId", name, format, width, height, "assetUrl", "clickUrl",
                                 headline, description, "ctaText", "brandName", "logoUrl", "createdAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, NOW()) RETURNING *"#,
    )
    .bind(helpers::cuid())
    .bind(c.campaign_id)
    .bind(c.ad_group_id)
    .bind(c.name)
    .bind(c.format)
    .bind(slot.width)
    .bind(slot.height)
    .bind(asset_url)
    .bind(c.click_url)
    .bind(trimmed(|n| &n.headline))
    .bind(trimmed(|n| &n.description))
    .bind(trimmed(|n| &n.cta_text))
    .bind(trimmed(|n| &n.brand_name))
    .bind(logo)
    .fetch_one(&mut *conn)
    .await?;
    Ok(creative)
}
