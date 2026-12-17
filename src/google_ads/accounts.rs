//! Finds the Google Ads accounts the signed-in Google user can reach: the ones
//! they access directly, plus client accounts under any manager account.

use std::collections::BTreeMap;

use super::{
    client::{GResult, GoogleAdsClient, GoogleError},
    rows,
    store::FoundAccount,
};

/// Directly accessible accounts checked at most (each costs one API operation).
const MAX_DIRECT: usize = 20;

fn found(c: &rows::Customer, login: Option<&str>) -> FoundAccount {
    FoundAccount {
        customer_id: c.id.clone(),
        login_customer_id: login.map(str::to_string),
        name: c.name.clone(),
        currency: c.currency.clone(),
        time_zone: c.time_zone.clone(),
        test: c.test,
    }
}

/// What discovery found, plus the accounts Google listed but refused to open
/// (e.g. not fully set up yet), each as "123-456-7890: <Google's reason>".
pub struct Discovery {
    pub accounts: Vec<FoundAccount>,
    pub skipped: Vec<String>,
}

fn dashed(id: &str) -> String {
    if id.len() == 10 {
        format!("{}-{}-{}", &id[..3], &id[3..6], &id[6..])
    } else {
        id.to_string()
    }
}

/// Every non-manager account reachable with this access token. Accounts the
/// user can open directly win over the same account seen through a manager.
pub async fn discover(client: &GoogleAdsClient, access: &str) -> GResult<Discovery> {
    let mut direct: BTreeMap<String, FoundAccount> = BTreeMap::new();
    let mut via_manager: BTreeMap<String, FoundAccount> = BTreeMap::new();
    let mut skipped = Vec::new();
    for id in client.list_accessible_customers(access).await?.into_iter().take(MAX_DIRECT) {
        let me = match client.search(access, &id, None, rows::Q_CUSTOMER).await {
            Ok(r) => r.first().and_then(|row| rows::customer(row, "customer")),
            Err(GoogleError::Reconnect) => return Err(GoogleError::Reconnect),
            // Cancelled or not yet set up: skip it, keep the rest, and say why.
            Err(GoogleError::Failed(m)) => {
                tracing::warn!(customer = %id, reason = %m, "google ads account skipped");
                skipped.push(format!("{}: {m}", dashed(&id)));
                None
            }
        };
        let Some(me) = me else { continue };
        if !me.manager {
            direct.insert(me.id.clone(), found(&me, None));
            continue;
        }
        let clients = match client.search(access, &me.id, Some(&me.id), rows::Q_CLIENTS).await {
            Ok(r) => r,
            Err(GoogleError::Reconnect) => return Err(GoogleError::Reconnect),
            Err(GoogleError::Failed(m)) => {
                tracing::warn!(manager = %me.id, reason = %m, "google ads manager clients skipped");
                skipped.push(format!("{} (manager): {m}", dashed(&me.id)));
                continue;
            }
        };
        for c in clients.iter().filter_map(|row| rows::customer(row, "customerClient")) {
            via_manager.entry(c.id.clone()).or_insert_with(|| found(&c, Some(&me.id)));
        }
    }
    for (id, acc) in via_manager {
        direct.entry(id).or_insert(acc);
    }
    Ok(Discovery { accounts: direct.into_values().collect(), skipped })
}
