//! Downloads imported ad images so a copied ad serves from Varaads, not from
//! Google or Meta. Only https links on that platform's own image hosts are
//! fetched, redirects must stay on those hosts, and the bytes must be a real
//! PNG/JPEG/GIF/WebP image.

use std::time::Duration;

use crate::{dto::asset_library::MAX_IMAGE_BYTES, helpers::media};

/// Where Google Ads serves ad images from.
pub const GOOGLE_HOSTS: &[&str] =
    &[".googlesyndication.com", ".googleusercontent.com", ".gstatic.com", ".ggpht.com", ".googleadservices.com"];
/// Where Meta serves ad images and Page pictures from.
pub const META_HOSTS: &[&str] = &[".fbcdn.net", ".fbsbx.com"];

pub struct Downloaded {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    pub size: (i32, i32),
}

fn allowed(hosts: &[&str], url: &reqwest::Url) -> bool {
    url.scheme() == "https"
        && url.host_str().is_some_and(|h| hosts.iter().any(|s| h.ends_with(s) || format!(".{h}") == *s))
}

/// Which platform the images come from.
pub struct Source {
    pub name: &'static str,
    pub hosts: &'static [&'static str],
    /// Tests only: an env var holding a local base URL to fetch from instead.
    pub test_env: &'static str,
}

pub const GOOGLE: Source = Source { name: "Google", hosts: GOOGLE_HOSTS, test_env: "GOOGLE_ADS_IMAGE_BASE" };
pub const META: Source = Source { name: "Meta", hosts: META_HOSTS, test_env: "META_ADS_IMAGE_BASE" };

pub struct ImageFetcher {
    http: reqwest::Client,
    source: &'static Source,
    /// Tests only: fetch "https://host/path" from "{base}/host/path".
    test_base: Option<String>,
}

impl ImageFetcher {
    pub fn from_env(source: &'static Source) -> Self {
        let hosts = source.hosts;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::custom(move |a| {
                if a.previous().len() < 3 && allowed(hosts, a.url()) { a.follow() } else { a.stop() }
            }))
            .build()
            .expect("failed to build HTTP client");
        let test_base = std::env::var(source.test_env).ok().filter(|b| !b.trim().is_empty());
        Self { http, source, test_base }
    }

    /// The image, or a short reason it couldn't be copied.
    pub async fn fetch(&self, link: &str) -> Result<Downloaded, String> {
        let url = reqwest::Url::parse(link).map_err(|_| "the image link isn't valid".to_string())?;
        if !allowed(self.source.hosts, &url) {
            return Err(format!("the image isn't hosted by {}", self.source.name));
        }
        let target = match &self.test_base {
            Some(base) => format!("{base}/{}{}", url.host_str().unwrap_or(""), url.path()),
            None => url.to_string(),
        };
        let res = self.http.get(target).send().await.map_err(|_| "the image couldn't be downloaded".to_string())?;
        if !res.status().is_success() {
            return Err(format!("{} returned {} for the image", self.source.name, res.status().as_u16()));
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
        let ok = |u: &str| allowed(GOOGLE_HOSTS, &reqwest::Url::parse(u).unwrap());
        assert!(ok("https://tpc.googlesyndication.com/simgad/1"));
        assert!(ok("https://lh3.googleusercontent.com/x"));
        assert!(!ok("http://tpc.googlesyndication.com/simgad/1"));
        assert!(!ok("https://evil.example/googlesyndication.com"));
        assert!(!ok("https://googlesyndication.com.evil.example/x"));
        assert!(!ok("https://127.0.0.1/x"));
        assert!(!ok("https://scontent.xx.fbcdn.net/x"));
    }

    #[test]
    fn only_https_meta_image_hosts() {
        let ok = |u: &str| allowed(META_HOSTS, &reqwest::Url::parse(u).unwrap());
        assert!(ok("https://scontent-bom1-1.xx.fbcdn.net/v/t45/abc.jpg"));
        assert!(ok("https://platform-lookaside.fbsbx.com/platform/profilepic/?psid=1"));
        assert!(!ok("http://scontent.xx.fbcdn.net/x"));
        assert!(!ok("https://fbcdn.net.evil.example/x"));
        assert!(!ok("https://tpc.googlesyndication.com/simgad/1"));
    }
}
