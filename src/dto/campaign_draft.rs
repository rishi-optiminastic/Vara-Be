//! The new-campaign wizard draft saved on the server (audit #34).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{dto::ensure, error::AppError};

/// Largest draft accepted, as serialised JSON. A full five-step wizard with
/// several ads is a few kilobytes; this leaves ample room.
pub const MAX_DRAFT_BYTES: usize = 256 * 1024;
const MAX_INVALID_FIELDS: usize = 200;
const MAX_FIELD_NAME_LEN: usize = 120;
const MAX_STEP: u8 = 10;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DraftNav {
    pub step: u8,
    pub furthest: u8,
}

/// What the wizard saves: its form state (opaque to the server), the fields
/// that were invalid when saved (audit #31) and the step it was on (audit #35).
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DraftInput {
    pub state: Value,
    #[serde(default)]
    pub invalid: Vec<String>,
    pub nav: Option<DraftNav>,
}

impl DraftInput {
    /// Checks the shape and size, then returns the JSON to store.
    pub fn validated(self) -> Result<Value, AppError> {
        ensure(self.state.is_object(), "Draft state must be an object")?;
        ensure(self.invalid.len() <= MAX_INVALID_FIELDS, "Too many invalid fields in draft")?;
        ensure(
            self.invalid.iter().all(|f| !f.is_empty() && f.len() <= MAX_FIELD_NAME_LEN),
            "Invalid field name in draft",
        )?;
        if let Some(nav) = &self.nav {
            ensure(
                nav.step <= MAX_STEP && nav.furthest <= MAX_STEP && nav.step <= nav.furthest,
                "Invalid wizard step in draft",
            )?;
        }
        let data = serde_json::to_value(&self).map_err(|e| AppError::BadRequest(e.to_string()))?;
        ensure(data.to_string().len() <= MAX_DRAFT_BYTES, "Draft is too large to save")?;
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn input(v: Value) -> Result<Value, AppError> {
        serde_json::from_value::<DraftInput>(v)
            .map_err(|e| AppError::BadRequest(e.to_string()))?
            .validated()
    }

    #[test]
    fn accepts_a_normal_draft() {
        let ok = input(
            json!({ "state": { "name": "Q4" }, "invalid": ["budget"], "nav": { "step": 1, "furthest": 2 } }),
        );
        assert!(ok.is_ok());
        assert_eq!(ok.unwrap()["state"]["name"], "Q4");
    }

    #[test]
    fn rejects_non_object_state_and_bad_steps() {
        assert!(input(json!({ "state": [1, 2] })).is_err());
        assert!(input(json!({ "state": {}, "nav": { "step": 3, "furthest": 1 } })).is_err());
        assert!(input(json!({ "state": {}, "nav": { "step": 11, "furthest": 11 } })).is_err());
        assert!(input(json!({ "state": {}, "extra": true })).is_err());
    }

    #[test]
    fn rejects_oversized_drafts() {
        let big = "x".repeat(MAX_DRAFT_BYTES);
        assert!(input(json!({ "state": { "description": big } })).is_err());
    }
}
