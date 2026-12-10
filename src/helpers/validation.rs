use once_cell::sync::Lazy;
use regex::Regex;

static EMAIL_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}$").unwrap());
static URL_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^https?://[^\s]+$").unwrap());

pub fn is_email(s: &str) -> bool {
    EMAIL_RE.is_match(s)
}

pub fn is_url(s: &str) -> bool {
    URL_RE.is_match(s)
}

/// Longest click URL we store. Browsers and ad servers handle far more, but
/// a longer one is almost always a mistake or an attack.
pub const MAX_CLICK_URL_LEN: usize = 2048;

// https only, a dotted host name (letters, digits, hyphens), optional port,
// then a path/query/fragment with no whitespace, quotes or angle brackets.
// No user:password@ part, which is used to disguise the real destination.
static CLICK_URL_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r#"^https://[A-Za-z0-9](?:[A-Za-z0-9-]*[A-Za-z0-9])?(?:\.[A-Za-z0-9](?:[A-Za-z0-9-]*[A-Za-z0-9])?)+(?::[0-9]{1,5})?(?:[/?#][^\s"'<>\\]*)?$"#,
    )
    .unwrap()
});

/// Where an ad sends people when clicked. Only `https://` web addresses, so a
/// `javascript:`, `data:` or other scheme can never be stored or served.
pub fn is_click_url(s: &str) -> bool {
    s.len() <= MAX_CLICK_URL_LEN && CLICK_URL_RE.is_match(s)
}

pub const CLICK_URL_ERROR: &str = "Click URL must be a web address starting with https://, e.g. https://example.com";

#[cfg(test)]
mod click_url_tests {
    use super::*;

    #[test]
    fn accepts_https_web_addresses() {
        for ok in [
            "https://example.com",
            "https://shop.example.co.in/sale?utm_source=varaads&x=1#top",
            "https://example.test:8443/a/b",
            "https://a.example",
        ] {
            assert!(is_click_url(ok), "{ok}");
        }
    }

    #[test]
    fn rejects_unsafe_or_malformed() {
        for bad in [
            "javascript:alert(1)",
            "JavaScript:alert(document.cookie)",
            " javascript:alert(1)",
            "javascript://example.com/%0Aalert(1)",
            "data:text/html,<script>alert(1)</script>",
            "vbscript:msgbox(1)",
            "http://example.com",
            "//example.com",
            "https://",
            "https://localhost",
            "https://user:pw@example.com",
            "https://example.com/\"onmouseover=\"alert(1)",
            "https://example.com/<script>",
            "https://exa mple.com",
            "",
        ] {
            assert!(!is_click_url(bad), "{bad}");
        }
        assert!(!is_click_url(&format!("https://example.com/{}", "a".repeat(MAX_CLICK_URL_LEN))));
    }
}
