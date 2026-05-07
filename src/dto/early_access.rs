use serde::Deserialize;

use crate::dto::ensure;
use crate::error::AppResult;
use crate::helpers::validation::is_email;

#[derive(Debug, Deserialize)]
pub struct EarlyAccessInput {
    pub name: String,
    pub email: String,
    #[serde(default)]
    pub company: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

impl EarlyAccessInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(!self.name.is_empty() && self.name.len() <= 200, "Name is required")?;
        ensure(is_email(&self.email), "Enter a valid email")?;
        if let Some(c) = &self.company {
            ensure(c.len() <= 200, "Company too long")?;
        }
        if let Some(m) = &self.message {
            ensure(m.len() <= 2000, "Message too long")?;
        }
        Ok(())
    }
}
