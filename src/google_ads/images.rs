//! Downloads Google Ads images so a copied ad serves from Varaads, not Google.
//! Only https links on Google's own image hosts are fetched, redirects must stay
//! on those hosts, and the bytes must be a real PNG/JPEG/GIF/WebP image.

use std::time::Duration;

use crate::{dto::asset_library::MAX_IMAGE_BYTES, helpers::media};

const HOSTS: [&str; 5] = [".googlesyndication.com", ".googleusercontent.com", ".gstatic.com", ".ggpht.com", ".googleadservices.com"];

pub struct Downloaded {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    pub size: (i32, i32),
}

fn allowed(url: &reqwest::Url) -> bool {
    url.scheme() == "https"
        && url.host_str().is_some_and(|h| HOSTS.iter().any(|s| h.ends_with(s) || format!(".{h}") == *s))
}

pub struct ImageFetcher {
    http: reqwest::Client,
    /// Tests only (GOOGLE_ADS_IMAGE_BASE): fetch "https://host/path" from "{base}/host/path".
    test_base: Option<String>,
}

impl ImageFetcher {
    pub fn from_env() -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::custom(|a| {
                if a.previous().len() < 3 && allowed(a.url()) { a.follow() } else { a.stop() }
            }))
            .build()
            .expect("failed to build HTTP client");
        let test_base = std::env::var("GOOGLE_ADS_IMAGE_BASE").ok().filter(|b| !b.trim().is_empty());
        Self { http, test_base }
    }

    /// The image, or a short reason it couldn't be copied.
    pub async fn fetch(&self, link: &str) -> Result<Downloaded, String> {
        let url = reqwest::Url::parse(link).map_err(|_| "the image link isn't valid".to_string())?;
        if !allowed(&url) {
            return Err("the image isn't hosted by Google".into());
        }
        let target = match &self.test_base {
            Some(base) => format!("{base}/{}{}", url.host_str().unwrap_or(""), url.path()),
            None => url.to_string(),
        };
        let res = self.http.get(target).send().await.map_err(|_| "the image couldn't be downloaded".to_string())?;
        if !res.status().is_success() {
            return Err(format!("Google returned {} for the image", res.status().as_u16()));
        }
        if res.content_length().is_some_and(|n| n > MAX_IMAGE_BYTES as u64) {
            return Err("the image is larger than 10 MB".into());
        }
        let bytes = res.bytes().await.map_err(|_| "the image couldn't be downloaded".to_string())?.to_vec();
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err("the image is larger than 10 MB".into());
        }
        let m = media::sniff(&bytes).filter(|m| m.asset_type == crate::enums::AssetType::Image);
        let m = m.ok_or_else(|| "the file isn't a PNG, JPG, GIF or WebP image".to_string())?;
        let size = media::image_size(m.mime, &bytes).ok_or_else(|| "the image size couldn't be read".to_string())?;
        Ok(Downloaded { bytes, mime: m.mime, size })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_google_image_hosts() {
        let ok = |u: &str| allowed(&reqwest::Url::parse(u).unwrap());
        assert!(ok("https://tpc.googlesyndication.com/simgad/1"));
        assert!(ok("https://lh3.googleusercontent.com/x"));
        assert!(!ok("http://tpc.googlesyndication.com/simgad/1"));
        assert!(!ok("https://evil.example/googlesyndication.com"));
        assert!(!ok("https://googlesyndication.com.evil.example/x"));
        assert!(!ok("https://127.0.0.1/x"));
    }
}
