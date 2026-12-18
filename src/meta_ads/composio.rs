//! Meta sign-in through Composio. Composio runs the Facebook login and keeps
//! the Meta token; Varaads only holds the Composio connected-account id and
//! reaches the Graph API through Composio's proxy. The API key never leaves
//! the backend. Only GET calls (and removing Varaads' own permission) are sent.

use std::time::Duration;

use serde_json::{json, Value};

use super::client::{classify_body, MResult, MetaError};

pub struct ComposioConfig {
    /// e.g. https://backend.composio.dev/api/v3
    pub base: String,
    pub api_key: String,
    /// The Meta Ads auth config (ac_...), set up with ads_read only.
    pub auth_config: String,
}

pub struct Composio {
    http: reqwest::Client,
    cfg: ComposioConfig,
}

fn unreachable() -> MetaError {
    MetaError::Failed("Couldn't reach Composio. Try again.".into())
}

impl Composio {
    pub fn new(cfg: ComposioConfig) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("failed to build HTTP client");
        Self { http, cfg }
    }

    async fn call(&self, req: reqwest::RequestBuilder) -> MResult<(reqwest::StatusCode, Value)> {
        let res = req.header("x-api-key", &self.cfg.api_key).send().await.map_err(|_| unreachable())?;
        let status = res.status();
        Ok((status, res.json().await.unwrap_or(Value::Null)))
    }

    /// Starts a login for this advertiser. Returns (login URL, connected-account id).
    pub async fn link(&self, advertiser: &str, callback_url: &str) -> MResult<(String, String)> {
        let body = json!({ "auth_config_id": self.cfg.auth_config, "user_id": advertiser, "callback_url": callback_url });
        let (status, v) = self.call(self.http.post(format!("{}/connected_accounts/link", self.cfg.base)).json(&body)).await?;
        let url = v.get("redirect_url").and_then(Value::as_str);
        let id = v.get("connected_account_id").and_then(Value::as_str);
        match (status.is_success(), url, id) {
            (true, Some(u), Some(i)) if u.starts_with("https://") => Ok((u.to_string(), i.to_string())),
            _ => {
                tracing::warn!(status = status.as_u16(), "composio link failed");
                Err(MetaError::Failed("Couldn't start the Meta login. Try again.".into()))
            }
        }
    }

    /// True when the connection finished, is enabled and belongs to our auth config.
    pub async fn is_active(&self, id: &str) -> MResult<bool> {
        let (status, v) = self.call(self.http.get(format!("{}/connected_accounts/{id}", self.cfg.base))).await?;
        if !status.is_success() {
            return Ok(false);
        }
        let ours = v.pointer("/auth_config/id").and_then(Value::as_str) == Some(self.cfg.auth_config.as_str());
        let active = v.get("status").and_then(Value::as_str) == Some("ACTIVE");
        let disabled = v.get("is_disabled").and_then(Value::as_bool).unwrap_or(false);
        Ok(ours && active && !disabled)
    }

    /// Forgets the connection on Composio (best effort).
    pub async fn delete(&self, credential: &str) {
        let (id, _) = split(credential);
        match self.call(self.http.delete(format!("{}/connected_accounts/{id}", self.cfg.base))).await {
            Ok((s, _)) if s.is_success() || s == reqwest::StatusCode::NOT_FOUND => {}
            _ => tracing::warn!("composio connection removal failed"),
        }
    }

    /// `method` on a Graph URL through Composio's proxy. Meta's own errors are
    /// classified as for direct calls; a connection Composio can't use any
    /// more means the advertiser must reconnect.
    pub async fn proxy(&self, account: &str, method: &str, (url, params): (&str, &[(&str, &str)])) -> MResult<Value> {
        let parameters: Vec<Value> =
            params.iter().map(|(k, v)| json!({ "name": k, "value": v, "type": "query" })).collect();
        let (account, user) = split(account);
        let mut body = json!({ "connected_account_id": account, "endpoint": url, "method": method, "parameters": parameters });
        // Composio projects with 2FA on refuse proxy calls that don't name the owner.
        if let Some(u) = user {
            body["user_id"] = json!(u);
        }
        let (status, v) = self.call(self.http.post(format!("{}/tools/execute/proxy", self.cfg.base)).json(&body)).await?;
        if !status.is_success() {
            tracing::warn!(status = status.as_u16(), "composio proxy refused");
            return Err(match status.as_u16() {
                400 | 404 | 410 => MetaError::Reconnect,
                _ => MetaError::Failed("Composio refused the request. Try again later.".into()),
            });
        }
        let meta_status = v.get("status").and_then(Value::as_u64).unwrap_or(0) as u16;
        let data = v.get("data").cloned().unwrap_or(Value::Null);
        if (200..300).contains(&meta_status) {
            Ok(data)
        } else {
            Err(classify_body(meta_status, &data))
        }
    }
}

/// What Varaads stores for a Composio connection: the connected account id
/// and the Composio user (our advertiser id) that owns it.
pub fn credential(account: &str, user: &str) -> String {
    format!("{account}|{user}")
}

/// Splits a stored credential back into (account, user). An id saved
/// without a user still works where Composio doesn't ask for one.
pub fn split(credential: &str) -> (&str, Option<&str>) {
    match credential.split_once('|') {
        Some((a, u)) => (a, Some(u)),
        None => (credential, None),
    }
}

#[cfg(test)]
mod tests {
    use super::{credential, split};

    #[test]
    fn credential_round_trips_account_and_owner() {
        let c = credential("ca_abc-1", "cmxadv1");
        assert_eq!(split(&c), ("ca_abc-1", Some("cmxadv1")));
    }

    #[test]
    fn bare_account_id_has_no_owner() {
        assert_eq!(split("ca_abc"), ("ca_abc", None));
    }
}
