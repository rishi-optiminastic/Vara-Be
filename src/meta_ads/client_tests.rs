use super::*;

fn endpoints() -> Endpoints {
    Endpoints {
        dialog_url: "https://www.fb.test/v24.0/dialog/oauth".into(),
        app_id: "1234".into(),
        app_secret: "never-in-url".into(),
        redirect_uri: "https://dsp.varaads.com/api/integrations/meta-ads/callback".into(),
        login_config_id: None,
    }
}

#[test]
fn authorize_url_asks_only_for_ads_read_and_has_no_secret() {
    let u = endpoints().authorize_url("st");
    assert!(u.starts_with("https://www.fb.test/v24.0/dialog/oauth?"));
    for part in [
        "client_id=1234",
        "scope=ads_read",
        "response_type=code",
        "state=st",
        "redirect_uri=https%3A%2F%2Fdsp.varaads.com%2Fapi%2Fintegrations%2Fmeta-ads%2Fcallback",
    ] {
        assert!(u.contains(part), "missing {part} in {u}");
    }
    assert!(!u.contains("never-in-url"));
}

#[test]
fn login_for_business_sends_config_id_instead_of_scope() {
    let mut c = endpoints();
    c.login_config_id = Some("987".into());
    let u = c.authorize_url("st");
    assert!(u.contains("config_id=987") && !u.contains("scope="), "{u}");
}

#[test]
fn appsecret_proof_is_hex_hmac_sha256() {
    // Expected value computed independently with Python's hmac + hashlib.
    assert_eq!(proof("never-in-url", "token"), "a2c6e3e97ecd350e47ff90b7c8471c143f5f752ee5e781b8e040923884ec7a56");
}

#[test]
fn expired_token_means_reconnect_and_rate_limits_are_friendly() {
    let s = 400;
    let dead = serde_json::json!({ "error": { "code": 190, "message": "Session has expired" } });
    assert!(matches!(classify_body(s, &dead), MetaError::Reconnect));
    let busy = serde_json::json!({ "error": { "code": 17, "message": "User request limit reached" } });
    assert!(classify_body(s, &busy).to_string().contains("limiting requests"));
    let other = serde_json::json!({ "error": { "code": 100, "message": "Unsupported get request" } });
    assert_eq!(classify_body(s, &other).to_string(), "Meta returned 400: Unsupported get request");
}
