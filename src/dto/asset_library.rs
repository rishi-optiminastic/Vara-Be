//! Inputs for the asset library: folders and raw file uploads.

use serde::Deserialize;

use crate::dto::ensure;
use crate::error::AppResult;

/// Largest accepted upload. Images and GIFs have a lower cap.
pub const MAX_UPLOAD_BYTES: usize = 25 * 1024 * 1024;
pub const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
const MAX_NAME_CHARS: usize = 200;
const MAX_FOLDER_CHARS: usize = 60;
const MAX_SIDE_PX: i32 = 10_000;
const MAX_DURATION_MS: i32 = 10 * 60 * 1000;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateFolderInput {
    pub name: String,
}

impl CreateFolderInput {
    pub fn clean_name(&self) -> AppResult<String> {
        let name = self.name.trim();
        ensure(!name.is_empty(), "Folder name is required")?;
        ensure(name.chars().count() <= MAX_FOLDER_CHARS, "Folder name must be at most 60 characters")?;
        ensure(!name.chars().any(char::is_control), "Folder name contains invalid characters")?;
        Ok(name.to_string())
    }
}

/// Query string of `POST /api/assets/upload`; the request body is the file.
/// Width, height and duration are what the browser measured; image sizes are
/// re-read from the file on the server.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UploadQuery {
    /// Optional: the campaign wizard uploads without a folder (audit #27).
    #[serde(default, rename = "folderId")]
    pub folder_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub width: Option<i32>,
    #[serde(default)]
    pub height: Option<i32>,
    #[serde(default, rename = "durationMs")]
    pub duration_ms: Option<i32>,
}

impl UploadQuery {
    /// The file name without any directory part, trimmed and length-checked.
    pub fn clean_name(&self) -> AppResult<String> {
        let base = self.name.rsplit(['/', '\\']).next().unwrap_or_default().trim();
        ensure(!base.is_empty(), "File name is required")?;
        ensure(base.chars().count() <= MAX_NAME_CHARS, "File name is too long")?;
        ensure(!base.chars().any(char::is_control), "File name contains invalid characters")?;
        Ok(base.to_string())
    }

    pub fn measured_size(&self) -> Option<(i32, i32)> {
        let ok = |v: i32| (1..=MAX_SIDE_PX).contains(&v);
        match (self.width, self.height) {
            (Some(w), Some(h)) if ok(w) && ok(h) => Some((w, h)),
            _ => None,
        }
    }

    pub fn duration(&self) -> Option<i32> {
        self.duration_ms.filter(|d| (0..=MAX_DURATION_MS).contains(d))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(name: &str) -> UploadQuery {
        UploadQuery { folder_id: Some("f".into()), name: name.into(), width: Some(300), height: Some(0), duration_ms: None }
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(q("C:\\fakepath\\banner 1.png").clean_name().unwrap(), "banner 1.png");
        assert_eq!(q("../../etc/x.gif").clean_name().unwrap(), "x.gif");
        assert!(q("  ").clean_name().is_err());
        assert!(q("a\nb.png").clean_name().is_err());
        assert_eq!(q("x.png").measured_size(), None);
        assert!(CreateFolderInput { name: " ".into() }.clean_name().is_err());
        assert_eq!(CreateFolderInput { name: " Diwali ".into() }.clean_name().unwrap(), "Diwali");
    }
}
