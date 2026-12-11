use serde::Deserialize;

use crate::dto::geo::check_geos;
use crate::enums::*;
use crate::error::AppResult;

#[derive(Debug, Deserialize)]
pub struct TargetingInput {
    #[serde(default)]
    pub geos: Vec<String>,
    #[serde(default, rename = "deviceTypes")]
    pub device_types: Vec<DeviceType>,
}

impl TargetingInput {
    pub fn validate(&self) -> AppResult<()> {
        check_geos(&self.geos)
    }
}
