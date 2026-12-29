//! Minimal Meta (Facebook Login + Marketing API) client. Only read-only calls
//! are made: the login code exchange, the long-lived token exchange, reading
//! granted permissions, and GET requests on the Graph API. Disconnect removes
//! Varaads' own permission.
//!
//! Two routes: `Direct` uses Varaads' own Meta app (every call carries
//! appsecret_proof), `Composio` lets Composio hold the token and proxies the
//! same Graph calls. Callers pass a "credential": the token for Direct, the
//! Composio connected-account id for Composio.

use std::time::Duration;

use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::Value;
use sha2::Sha256;

use super::composio::Composio;

pub const SCOPE: &str = "ads_read";
/// Pages followed per list at most (200 rows per page).
const MAX_PAGES: usize = 10;

pub struct Endpoints {
    /// e.g. https://www.facebook.com/v24.0/dialog/oauth
    pub dialog_url: String,
    pub app_id: String,
    pub app_secret: String,
    pub redirect_uri: String,
    /// Facebook Login for Business configuration (asking for ads_read). When set
    /// it's sent instead of a scope list, as Business apps require.
    pub login_config_id: Option<String>,
}

pub enum Via {
    Direct(Endpoints),
    Composio(Composio),
}

pub struct MetaClient {
    http: reqwest::Client,
    /// e.g. https://graph.facebook.com/v24.0
    graph_base: String,
    pub via: Via,
}

/// Why a Meta call failed, in words safe to show the advertiser.
#[derive(Debug)]
pub enum MetaError {
    /// The token expired or was revoked: the advertiser must reconnect.
    Reconnect,
    /// Meta refused or failed; the message is short and has no secrets.
    Failed(String),
}

impl std::fmt::Display for MetaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MetaError::Reconnect => f.write_str("Meta access was removed or expired. Reconnect Meta Ads."),
            MetaError::Failed(m) => f.write_str(m),
        }
    }
}

pub type MResult<T> = Result<T, MetaError>;

#[derive(Debug, Deserialize)]
pub struct Token {
    pub access_token: String,
    /// Seconds until the token expires (about 60 days for a long-lived token).
    #[serde(default)]
    pub expires_in: Option<i64>,
}

/// A short reason from a Meta error body. Code 190 means the token is dead.
pub fn classify_body(status: u16, body: &Value) -> MetaError {
    let err = body.get("error");
    let code = err.and_then(|e| e.get("code")).and_then(Value::as_i64);
    if code == Some(190) {
        return MetaError::Reconnect;
    }
    if matches!(code, Some(4 | 17 | 32 | 613 | 80004)) {
        return MetaError::Failed("Meta is limiting requests right now. Try again in a few minutes.".into());
    }
    let msg = err.and_then(|e| e.get("message")).and_then(Value::as_str).unwrap_or("no details");
    let short: String = msg.chars().take(200).collect();
    MetaError::Failed(format!("Meta returned {status}: {short}"))
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// hex(HMAC-SHA256(app secret, token)), required on every direct call.
fn proof(secret: &str, token: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac takes any key");
    mac.update(token.as_bytes());
    mac.finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

impl Endpoints {
    /// The Facebook Login page URL for this state. `rerequest` asks again for a
    /// permission the person declined last time.
    pub fn authorize_url(&self, state: &str) -> String {
        let access = match &self.login_config_id {
            Some(id) => ("config_id", id.as_str()),
            None => ("scope", SCOPE),
        };
        let params = [
            ("client_id", self.app_id.as_str()),
            ("redirect_uri", self.redirect_uri.as_str()),
            ("response_type", "code"),
            access,
            ("auth_type", "rerequest"),
            ("state", state),
        ];
        let query: Vec<String> = params.iter().map(|(k, v)| format!("{k}={}", urlencode(v))).collect();
        format!("{}?{}", self.dialog_url, query.join("&"))
    }
}

impl MetaClient {
    pub fn new(graph_base: String, via: Via) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("failed to build HTTP client");
        Self { http, graph_base, via }
    }

    fn direct(&self) -> MResult<&Endpoints> {
        match &self.via {
            Via::Direct(ep) => Ok(ep),
            Via::Composio(_) => Err(MetaError::Failed("Meta sign-in runs through Composio on this server.".into())),
        }
    }

    async fn send(&self, req: reqwest::RequestBuilder) -> MResult<Value> {
        let res = req.send().await.map_err(|_| MetaError::Failed("Couldn't reach Meta. Try again.".into()))?;
        let status = res.status();
        let body: Value = res.json().await.unwrap_or(Value::Null);
        if status.is_success() {
            Ok(body)
        } else {
            Err(classify_body(status.as_u16(), &body))
        }
    }

    async fn token_call(&self, extra: &[(&str, &str)]) -> MResult<Token> {
        let ep = self.direct()?;
        let mut form = vec![("client_id", ep.app_id.as_str()), ("client_secret", ep.app_secret.as_str())];
        form.extend_from_slice(extra);
        let body = self.send(self.http.post(format!("{}/oauth/access_token", self.graph_base)).form(&form)).await?;
        serde_json::from_value(body).map_err(|_| MetaError::Failed("Meta sent an unexpected sign-in reply.".into()))
    }

    /// Code -> short-lived token -> long-lived token (about 60 days).
    pub async fn exchange_code(&self, code: &str) -> MResult<Token> {
        let redirect = self.direct()?.redirect_uri.clone();
        let short = self.token_call(&[("redirect_uri", &redirect), ("code", code)]).await?;
        self.token_call(&[("grant_type", "fb_exchange_token"), ("fb_exchange_token", &short.access_token)]).await
    }

    /// GET {graph}/{path}: directly with the token in a header and
    /// appsecret_proof, or through Composio's proxy.
    pub async fn get(&self, credential: &str, path: &str, params: &[(&str, &str)]) -> MResult<Value> {
        let url = format!("{}/{}", self.graph_base, path.trim_start_matches('/'));
        match &self.via {
            Via::Direct(ep) => {
                let mut query: Vec<(&str, String)> = params.iter().map(|(k, v)| (*k, v.to_string())).collect();
                query.push(("appsecret_proof", proof(&ep.app_secret, credential)));
                self.send(self.http.get(url).bearer_auth(credential).query(&query)).await
            }
            Via::Composio(c) => c.proxy(credential, "GET", (&url, params)).await,
        }
    }

    /// Every row of a list edge, following the "after" cursor (never a URL
    /// from the response).
    pub async fn list(&self, token: &str, path: &str, params: &[(&str, &str)]) -> MResult<Vec<Value>> {
        self.list_up_to(token, path, params, MAX_PAGES).await
    }

    /// Like `list`, following at most `max_pages` pages.
    pub async fn list_up_to(&self, token: &str, path: &str, params: &[(&str, &str)], max_pages: usize) -> MResult<Vec<Value>> {
        let mut rows = Vec::new();
        let mut after: Option<String> = None;
        for _ in 0..max_pages {
            let mut p: Vec<(&str, &str)> = params.to_vec();
            if let Some(a) = &after {
                p.push(("after", a));
            }
            let page = self.get(token, path, &p).await?;
            if let Some(d) = page.get("data").and_then(Value::as_array) {
                rows.extend(d.iter().cloned());
            }
            let has_next = page.pointer("/paging/next").is_some();
            after = page.pointer("/paging/cursors/after").and_then(Value::as_str).map(str::to_string);
            if !has_next || after.is_none() {
                break;
            }
        }
        Ok(rows)
    }

    /// The permissions the person granted to Varaads.
    pub async fn granted(&self, token: &str) -> MResult<Vec<String>> {
        let rows = self.list(token, "me/permissions", &[]).await?;
        Ok(rows
            .iter()
            .filter(|r| r.get("status").and_then(Value::as_str) == Some("granted"))
            .filter_map(|r| r.get("permission").and_then(Value::as_str).map(str::to_string))
            .collect())
    }

    /// Removes Varaads' access on Meta, and the Composio connection (best
    /// effort; the imported data is deleted anyway).
    pub async fn revoke(&self, credential: &str) {
        let url = format!("{}/me/permissions", self.graph_base);
        let done = match &self.via {
            Via::Direct(ep) => {
                let q = [("appsecret_proof", proof(&ep.app_secret, credential))];
                self.send(self.http.delete(url).bearer_auth(credential).query(&q)).await
            }
            Via::Composio(c) => {
                let r = c.proxy(credential, "DELETE", (&url, &[])).await;
                c.delete(credential).await;
                r
            }
        };
        if let Err(e) = done {
            tracing::warn!(reason = %e, "meta permission removal failed");
        }
    }
}

#[cfg(test)]
#[path = "client_tests.rs"]
mod tests;
