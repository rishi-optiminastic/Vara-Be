//! Minimal Google OAuth + Google Ads REST client. Only read-only calls are
//! made: token exchange/refresh/revoke, listAccessibleCustomers and
//! googleAds:search (GAQL). Secrets and tokens never leave this process.

use std::time::Duration;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use serde::Deserialize;
use serde_json::{json, Value};

pub const SCOPE: &str = "https://www.googleapis.com/auth/adwords";
/// Pages fetched per query at most (Google returns 10,000 rows per page).
const MAX_PAGES: usize = 5;

pub struct Endpoints {
    pub api_base: String,
    pub auth_url: String,
    pub token_url: String,
    pub revoke_url: String,
    pub client_id: String,
    pub client_secret: String,
    pub redirect_uri: String,
    /// Only for projects that still use a developer token; Explorer access via the
    /// Google Cloud project doesn't need one.
    pub developer_token: Option<String>,
}

pub struct GoogleAdsClient {
    http: reqwest::Client,
    ep: Endpoints,
}

/// Why a Google call failed, in words safe to show the advertiser.
#[derive(Debug)]
pub enum GoogleError {
    /// The refresh token was revoked or expired: the advertiser must reconnect.
    Reconnect,
    /// Google refused or failed; the message is short and has no secrets.
    Failed(String),
}

impl std::fmt::Display for GoogleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GoogleError::Reconnect => f.write_str("Google access was revoked or expired. Reconnect Google Ads."),
            GoogleError::Failed(m) => f.write_str(m),
        }
    }
}

pub type GResult<T> = Result<T, GoogleError>;

#[derive(Debug, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub id_token: Option<String>,
}

/// The email in an ID token received directly from Google's token endpoint
/// over TLS (so its signature needn't be re-checked here).
pub fn email_from_id_token(id_token: &str) -> Option<String> {
    let payload = id_token.split('.').nth(1)?;
    let claims: Value = serde_json::from_slice(&B64.decode(payload.trim_end_matches('=')).ok()?).ok()?;
    claims.get("email")?.as_str().map(str::to_string)
}

/// A short reason from a Google error body, without echoing anything sensitive.
fn reason(status: reqwest::StatusCode, body: &Value) -> String {
    let msg = body
        .pointer("/error/details/0/errors/0/message")
        .or_else(|| body.pointer("/error/message"))
        .or_else(|| body.get("error_description"))
        .and_then(Value::as_str)
        .unwrap_or("no details");
    let short: String = msg.chars().take(200).collect();
    format!("Google returned {}: {short}", status.as_u16())
}

impl GoogleAdsClient {
    pub fn new(ep: Endpoints) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .expect("failed to build HTTP client");
        Self { http, ep }
    }

    /// The Google consent page URL for this state and PKCE challenge.
    pub fn authorize_url(&self, state: &str, code_challenge: &str) -> String {
        let scope = format!("{SCOPE} openid email");
        let params = [
            ("client_id", self.ep.client_id.as_str()),
            ("redirect_uri", self.ep.redirect_uri.as_str()),
            ("response_type", "code"),
            ("scope", scope.as_str()),
            ("access_type", "offline"),
            ("prompt", "consent"),
            ("state", state),
            ("code_challenge", code_challenge),
            ("code_challenge_method", "S256"),
        ];
        let query: Vec<String> =
            params.iter().map(|(k, v)| format!("{k}={}", urlencode(v))).collect();
        format!("{}?{}", self.ep.auth_url, query.join("&"))
    }

    async fn token_call(&self, form: &[(&str, &str)]) -> GResult<TokenResponse> {
        let res = self
            .http
            .post(&self.ep.token_url)
            .form(form)
            .send()
            .await
            .map_err(|_| GoogleError::Failed("Couldn't reach Google. Try again.".into()))?;
        let status = res.status();
        let body: Value = res.json().await.unwrap_or(Value::Null);
        if status.is_success() {
            return serde_json::from_value(body)
                .map_err(|_| GoogleError::Failed("Google sent an unexpected sign-in reply.".into()));
        }
        if body.get("error").and_then(Value::as_str) == Some("invalid_grant") {
            return Err(GoogleError::Reconnect);
        }
        Err(GoogleError::Failed(reason(status, &body)))
    }

    pub async fn exchange_code(&self, code: &str, verifier: &str) -> GResult<TokenResponse> {
        self.token_call(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("code_verifier", verifier),
            ("client_id", &self.ep.client_id),
            ("client_secret", &self.ep.client_secret),
            ("redirect_uri", &self.ep.redirect_uri),
        ])
        .await
    }

    pub async fn access_token(&self, refresh_token: &str) -> GResult<String> {
        let t = self
            .token_call(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token),
                ("client_id", &self.ep.client_id),
                ("client_secret", &self.ep.client_secret),
            ])
            .await?;
        Ok(t.access_token)
    }

    /// Best effort: tell Google to drop the grant when an advertiser disconnects.
    pub async fn revoke(&self, refresh_token: &str) {
        let _ = self.http.post(&self.ep.revoke_url).form(&[("token", refresh_token)]).send().await;
    }

    /// Adds the developer-token header when one is configured.
    fn with_token(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.ep.developer_token {
            Some(t) => req.header("developer-token", t),
            None => req,
        }
    }

    async fn call(&self, req: reqwest::RequestBuilder) -> GResult<Value> {
        let res = req
            .send()
            .await
            .map_err(|_| GoogleError::Failed("Couldn't reach Google Ads. Try again later.".into()))?;
        let status = res.status();
        let body: Value = res.json().await.unwrap_or(Value::Null);
        if status.is_success() {
            Ok(body)
        } else if status == reqwest::StatusCode::UNAUTHORIZED {
            Err(GoogleError::Reconnect)
        } else {
            Err(GoogleError::Failed(reason(status, &body)))
        }
    }

    /// Customer ids (digits only) the signed-in Google user can access directly.
    pub async fn list_accessible_customers(&self, access: &str) -> GResult<Vec<String>> {
        let url = format!("{}/customers:listAccessibleCustomers", self.ep.api_base);
        let body = self.call(self.with_token(self.http.get(url).bearer_auth(access))).await?;
        let names = body.get("resourceNames").and_then(Value::as_array).cloned().unwrap_or_default();
        Ok(names
            .iter()
            .filter_map(Value::as_str)
            .filter_map(|n| n.strip_prefix("customers/"))
            .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
            .map(str::to_string)
            .collect())
    }

    /// Runs a GAQL query and returns every row (following page tokens).
    pub async fn search(&self, access: &str, customer: &str, login: Option<&str>, query: &str) -> GResult<Vec<Value>> {
        let url = format!("{}/customers/{customer}/googleAds:search", self.ep.api_base);
        let mut rows = Vec::new();
        let mut page_token: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let mut body = json!({ "query": query });
            if let Some(t) = &page_token {
                body["pageToken"] = json!(t);
            }
            let mut req = self.with_token(self.http.post(&url).bearer_auth(access).json(&body));
            if let Some(l) = login {
                req = req.header("login-customer-id", l);
            }
            let page = self.call(req).await?;
            if let Some(r) = page.get("results").and_then(Value::as_array) {
                rows.extend(r.iter().cloned());
            }
            page_token = page.get("nextPageToken").and_then(Value::as_str).map(str::to_string);
            if page_token.is_none() {
                break;
            }
        }
        Ok(rows)
    }
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client() -> GoogleAdsClient {
        GoogleAdsClient::new(Endpoints {
            api_base: "https://ads.test/v26".into(),
            auth_url: "https://accounts.test/auth".into(),
            token_url: "https://accounts.test/token".into(),
            revoke_url: "https://accounts.test/revoke".into(),
            client_id: "cid.apps.googleusercontent.com".into(),
            client_secret: "never-in-url".into(),
            redirect_uri: "https://dsp.varaads.com/api/integrations/google-ads/callback".into(),
            developer_token: None,
        })
    }

    #[test]
    fn authorize_url_has_offline_pkce_and_no_secret() {
        let u = client().authorize_url("st", "ch");
        assert!(u.starts_with("https://accounts.test/auth?"));
        for part in [
            "access_type=offline",
            "prompt=consent",
            "code_challenge=ch",
            "code_challenge_method=S256",
            "state=st",
            "scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fadwords%20openid%20email",
            "redirect_uri=https%3A%2F%2Fdsp.varaads.com%2Fapi%2Fintegrations%2Fgoogle-ads%2Fcallback",
        ] {
            assert!(u.contains(part), "missing {part} in {u}");
        }
        assert!(!u.contains("never-in-url"));
    }

    #[test]
    fn reads_email_from_id_token() {
        let payload = B64.encode(br#"{"email":"ads@example.com","email_verified":true}"#);
        assert_eq!(email_from_id_token(&format!("h.{payload}.s")).as_deref(), Some("ads@example.com"));
        assert_eq!(email_from_id_token("garbage"), None);
    }
}
