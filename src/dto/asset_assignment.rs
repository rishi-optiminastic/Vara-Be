//! Which library folders and files a campaign or ad group uses.

use serde::{Deserialize, Serialize};

use crate::dto::ensure;
use crate::error::AppResult;

const MAX_FOLDERS: usize = 50;
const MAX_FILES: usize = 500;

#[derive(Debug, Default, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AssetSelection {
    #[serde(default, rename = "folderIds")]
    pub folder_ids: Vec<String>,
    #[serde(default, rename = "assetIds")]
    pub asset_ids: Vec<String>,
}

fn dedupe(ids: &[String]) -> Vec<String> {
    let mut out: Vec<String> = ids.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    out.sort();
    out.dedup();
    out
}

impl AssetSelection {
    /// Trimmed, de-duplicated and size-checked copy.
    pub fn normalized(&self) -> AppResult<AssetSelection> {
        let sel = AssetSelection { folder_ids: dedupe(&self.folder_ids), asset_ids: dedupe(&self.asset_ids) };
        ensure(sel.folder_ids.len() <= MAX_FOLDERS, "Choose at most 50 folders")?;
        ensure(sel.asset_ids.len() <= MAX_FILES, "Choose at most 500 files")?;
        ensure(sel.folder_ids.iter().chain(&sel.asset_ids).all(|id| id.len() <= 64), "Invalid asset id")?;
        Ok(sel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes() {
        let s = AssetSelection { folder_ids: vec![" b".into(), "a".into(), "b".into(), "".into()], asset_ids: vec![] };
        assert_eq!(s.normalized().unwrap().folder_ids, vec!["a", "b"]);
        let many = AssetSelection { folder_ids: (0..51).map(|i| i.to_string()).collect(), asset_ids: vec![] };
        assert!(many.normalized().is_err());
    }
}
