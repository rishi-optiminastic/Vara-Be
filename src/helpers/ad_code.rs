//! The Varaads site code: what publishers paste into <head>, and how we find it.

use regex::Regex;

/// Public publisher code used in the ad tag, e.g. "pub-cmx123".
pub fn publisher_code(publisher_id: &str) -> String {
    format!("pub-{publisher_id}")
}

pub fn snippet(tag_url: &str, publisher_id: &str) -> String {
    format!(
        r#"<script async src="{tag_url}?pub={}" crossorigin="anonymous"></script>"#,
        publisher_code(publisher_id)
    )
}

/// One ad unit, for its code.
pub struct UnitCode<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub format: crate::enums::AdFormat,
    pub size: Option<(i32, i32)>,
}

/// Code for one ad unit: the site tag, the slot, and the call that fills it.
/// `name` only contains letters, numbers, `_` and `-` (checked on create).
pub fn unit_snippet(tag_url: &str, publisher_id: &str, unit: &UnitCode) -> String {
    use crate::enums::AdFormat;
    let client = publisher_code(publisher_id);
    let slot = match (unit.format, unit.size) {
        (AdFormat::InArticle, _) => r#"style="display:block; text-align:center;"
     data-ad-layout="in-article"
     data-ad-format="fluid""#.to_string(),
        (_, Some((w, h))) => format!(r#"style="display:inline-block;width:{w}px;height:{h}px""#),
        _ => r#"style="display:block"
     data-ad-format="auto"
     data-full-width-responsive="true""#.to_string(),
    };
    format!(
        "{}\n<!-- {} -->\n<ins class=\"varaads\"\n     {slot}\n     data-ad-client=\"{client}\"\n     data-ad-slot=\"{}\"></ins>\n<script>\n     (window.varaads = window.varaads || []).push({{}});\n</script>",
        snippet(tag_url, publisher_id),
        unit.name,
        unit.id,
    )
}

/// True when `html` loads the Varaads tag with this publisher's code.
/// Accepts http, https or protocol-relative URLs, quoted or not, and other
/// query parameters before `pub=`.
pub fn page_has_code(html: &str, tag_url: &str, publisher_id: &str) -> bool {
    let host_path = tag_url.trim_start_matches("https:").trim_start_matches("http:").trim_start_matches("//");
    let pattern = format!(
        r#"(?i)<script\b[^>]*\bsrc\s*=\s*["']?(?:https?:)?//{}\?(?:[^"'\s>]*?&(?:amp;)?)?pub={}(?:[&"'\s>]|$)"#,
        regex::escape(host_path),
        regex::escape(&publisher_code(publisher_id)),
    );
    Regex::new(&pattern).map(|re| re.is_match(html)).unwrap_or(false)
}

/// Adds <base href> so a page copy loads its images and styles from the real site.
pub fn with_base_href(html: &str, base: &str) -> String {
    let tag = format!(r#"<base href="{}">"#, base.replace('"', "%22"));
    let head = Regex::new(r"(?i)<head\b[^>]*>").expect("static regex");
    match head.find(html) {
        Some(m) => format!("{}{tag}{}", &html[..m.end()], &html[m.end()..]),
        None => format!("{tag}{html}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const TAG: &str = "https://ads.varaads.com/tag.js";

    #[test]
    fn finds_the_pasted_snippet() {
        let html = format!("<html><head>{}</head></html>", snippet(TAG, "abc"));
        assert!(page_has_code(&html, TAG, "abc"));
    }

    #[test]
    fn accepts_variants() {
        assert!(page_has_code("<script src='//ads.varaads.com/tag.js?pub=pub-abc'></script>", TAG, "abc"));
        assert!(page_has_code("<SCRIPT async SRC=http://ads.varaads.com/tag.js?v=2&amp;pub=pub-abc>", TAG, "abc"));
    }

    #[test]
    fn rejects_other_publishers_and_lookalikes() {
        assert!(!page_has_code(&snippet(TAG, "other"), TAG, "abc"));
        assert!(!page_has_code(&snippet(TAG, "abcd"), TAG, "abc"));
        assert!(!page_has_code("<p>ads.varaads.com/tag.js?pub=pub-abc</p>", TAG, "abc"));
        assert!(!page_has_code("<script src='https://evil.test/ads.varaads.com/tag.js?pub=pub-abc'>", TAG, "abc"));
    }

    #[test]
    fn unit_snippets() {
        use crate::enums::AdFormat;
        let r = unit_snippet(TAG, "abc", &UnitCode { id: "u1", name: "side", format: AdFormat::Banner, size: None });
        assert!(r.starts_with(&snippet(TAG, "abc")));
        assert!(r.contains(r#"data-ad-format="auto""#) && r.contains(r#"data-ad-slot="u1""#) && r.contains(r#"data-ad-client="pub-abc""#));
        let f = unit_snippet(TAG, "abc", &UnitCode { id: "u2", name: "box", format: AdFormat::Banner, size: Some((300, 250)) });
        assert!(f.contains("width:300px;height:250px"));
        let a = unit_snippet(TAG, "abc", &UnitCode { id: "u3", name: "mid", format: AdFormat::InArticle, size: None });
        assert!(a.contains(r#"data-ad-layout="in-article""#) && a.contains("<!-- mid -->"));
    }

    #[test]
    fn base_href_goes_inside_head() {
        assert_eq!(with_base_href("<html><HEAD class=x><title>t</title>", "https://a.com/"),
            r#"<html><HEAD class=x><base href="https://a.com/"><title>t</title>"#);
        assert_eq!(with_base_href("<p>hi</p>", "https://a.com/"), r#"<base href="https://a.com/"><p>hi</p>"#);
    }
}
