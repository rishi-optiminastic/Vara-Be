//! Existing creatives a campaign reuses.

use serde::{Deserialize, Serialize};

use crate::dto::ensure;
use crate::error::AppResult;

const MAX_LINKED: usize = 100;

#[derive(Debug, Default, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CreativeSelection {
    #[serde(default, rename = "creativeIds")]
    pub creative_ids: Vec<String>,
}

/// Trimmed, de-duplicated, size-checked ids.
pub fn normalize(ids: &[String]) -> AppResult<Vec<String>> {
    let mut out: Vec<String> = ids.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    out.sort();
    out.dedup();
    ensure(out.len() <= MAX_LINKED, "Choose at most 100 creatives")?;
    ensure(out.iter().all(|id| id.len() <= 64), "Invalid creative id")?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_ids() {
        assert_eq!(normalize(&[" b".into(), "a".into(), "b".into(), "".into()]).unwrap(), vec!["a", "b"]);
        let many: Vec<String> = (0..101).map(|i| i.to_string()).collect();
        assert!(normalize(&many).is_err());
    }
}
