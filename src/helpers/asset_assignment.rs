//! Stores and reads the library folders/files assigned to a campaign or ad group.

use sqlx::{Postgres, Transaction};

use crate::{
    dto::asset_assignment::AssetSelection,
    error::{AppError, AppResult},
    helpers,
};

#[derive(Debug, Clone, Copy)]
pub enum Target<'a> {
    Campaign(&'a str),
    AdGroup(&'a str),
}

impl Target<'_> {
    fn column(&self) -> &'static str {
        match self {
            Target::Campaign(_) => r#""campaignId""#,
            Target::AdGroup(_) => r#""adGroupId""#,
        }
    }

    fn id(&self) -> &str {
        match self {
            Target::Campaign(id) | Target::AdGroup(id) => id,
        }
    }
}

/// Every id must be an owned folder / an owned, live image or video file.
async fn check_owned(tx: &mut Transaction<'_, Postgres>, advertiser_id: &str, sel: &AssetSelection) -> AppResult<()> {
    let folders: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM asset_folder WHERE id = ANY($1) AND "advertiserId" = $2"#,
    )
    .bind(&sel.folder_ids)
    .bind(advertiser_id)
    .fetch_one(&mut **tx)
    .await?;
    let files: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM asset WHERE id = ANY($1) AND "advertiserId" = $2
             AND "type" IN ('IMAGE', 'VIDEO') AND status <> 'ARCHIVED' AND "fileUrl" IS NOT NULL"#,
    )
    .bind(&sel.asset_ids)
    .bind(advertiser_id)
    .fetch_one(&mut **tx)
    .await?;
    let want = |v: &Vec<String>| i64::try_from(v.len()).unwrap_or(i64::MAX);
    if folders != want(&sel.folder_ids) || files != want(&sel.asset_ids) {
        return Err(AppError::Validation("Some selected assets were not found in your library".into()));
    }
    Ok(())
}

/// Replaces the target's whole selection. The caller has checked that the
/// advertiser owns the target.
pub async fn replace(
    tx: &mut Transaction<'_, Postgres>,
    advertiser_id: &str,
    (target, sel): (Target<'_>, &AssetSelection),
) -> AppResult<AssetSelection> {
    let sel = sel.normalized()?;
    check_owned(tx, advertiser_id, &sel).await?;
    let col = target.column();
    sqlx::query(&format!(r#"DELETE FROM asset_assignment WHERE {col} = $1"#))
        .bind(target.id())
        .execute(&mut **tx)
        .await?;
    let sources = sel.folder_ids.iter().map(|f| (Some(f), None)).chain(sel.asset_ids.iter().map(|a| (None, Some(a))));
    for (folder, asset) in sources {
        sqlx::query(&format!(
            r#"INSERT INTO asset_assignment (id, "advertiserId", {col}, "folderId", "assetId") VALUES ($1, $2, $3, $4, $5)"#
        ))
        .bind(helpers::cuid())
        .bind(advertiser_id)
        .bind(target.id())
        .bind(folder)
        .bind(asset)
        .execute(&mut **tx)
        .await?;
    }
    Ok(sel)
}

/// Current selection, skipping files that were removed from the library.
pub async fn load(db: &sqlx::PgPool, target: Target<'_>) -> AppResult<AssetSelection> {
    let col = target.column();
    let rows: Vec<(Option<String>, Option<String>)> = sqlx::query_as(&format!(
        r#"SELECT aa."folderId", aa."assetId" FROM asset_assignment aa
           LEFT JOIN asset a ON a.id = aa."assetId"
           WHERE aa.{col} = $1 AND (aa."assetId" IS NULL OR a.status <> 'ARCHIVED')
           ORDER BY aa."createdAt""#
    ))
    .bind(target.id())
    .fetch_all(db)
    .await?;
    let mut sel = AssetSelection::default();
    for (folder, asset) in rows {
        sel.folder_ids.extend(folder);
        sel.asset_ids.extend(asset);
    }
    Ok(sel)
}
