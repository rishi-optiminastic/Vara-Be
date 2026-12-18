//! Finds the Meta ad accounts the signed-in person can reach.

use super::{
    client::{MResult, MetaClient},
    rows::{self, Account},
};

pub async fn discover(client: &MetaClient, token: &str) -> MResult<Vec<Account>> {
    let rows = client.list(token, "me/adaccounts", &[("fields", rows::F_ACCOUNTS), ("limit", "200")]).await?;
    Ok(rows.iter().filter_map(rows::account).collect())
}

/// The person's Meta id and name, for the settings page.
pub async fn me(client: &MetaClient, token: &str) -> (Option<String>, Option<String>) {
    match client.get(token, "me", &[("fields", "id,name")]).await {
        Ok(v) => {
            let get = |k: &str| v.get(k).and_then(serde_json::Value::as_str).map(str::to_string);
            (get("id"), get("name"))
        }
        Err(_) => (None, None),
    }
}
