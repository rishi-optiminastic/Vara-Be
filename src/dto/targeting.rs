use serde::Deserialize;

use crate::enums::*;

#[derive(Debug, Deserialize)]
pub struct TargetingInput {
    #[serde(default)]
    pub geos: Vec<String>,
    #[serde(default, rename = "deviceTypes")]
    pub device_types: Vec<DeviceType>,
}
