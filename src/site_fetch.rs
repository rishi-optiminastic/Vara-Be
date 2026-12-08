//! Fetches a publisher's web page from the server (ad-code check, preview).
//!
//! The URL comes from a user, so every hop is checked: http(s) only, default
//! ports, public IP addresses only (DNS is resolved once and pinned so it
//! can't be swapped), at most 3 redirects, 8 s and 1.5 MB per page.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use reqwest::{redirect::Policy, Url};

const MAX_BYTES: usize = 1_500_000;
const MAX_REDIRECTS: usize = 3;
const TIMEOUT: Duration = Duration::from_secs(8);
const USER_AGENT: &str = "Mozilla/5.0 (compatible; VaraadsSiteCheck/1.0; +https://varaads.com)";

pub struct Page {
    pub final_url: Url,
    /// False when X-Frame-Options or CSP frame-ancestors forbids other sites framing it.
    pub frameable: bool,
    pub body: String,
}

#[derive(Clone)]
pub struct SiteFetcher {
    /// Local testing only (SITE_FETCH_ALLOW_PRIVATE=1): allows private IPs and any port.
    allow_private: bool,
}

impl SiteFetcher {
    pub fn from_env() -> Self {
        let allow_private = std::env::var("SITE_FETCH_ALLOW_PRIVATE").as_deref() == Ok("1");
        if allow_private {
            tracing::warn!("SITE_FETCH_ALLOW_PRIVATE=1: site checks may reach private addresses (local testing only)");
        }
        Self { allow_private }
    }

    /// GETs `url`, following safe redirects. Errors are short, user-facing reasons.
    pub async fn fetch(&self, url: &str) -> Result<Page, String> {
        let mut url = Url::parse(url).map_err(|_| "the address isn't a valid URL".to_string())?;
        for _ in 0..=MAX_REDIRECTS {
            let addr = self.resolve(&url).await?;
            let res = request(&url, addr).await?;
            if res.status().is_redirection() {
                let to = res.headers().get("location").and_then(|v| v.to_str().ok()).ok_or("a redirect without a target")?;
                url = url.join(to).map_err(|_| "an invalid redirect".to_string())?;
                continue;
            }
            if !res.status().is_success() {
                return Err(format!("the site answered with HTTP {}", res.status().as_u16()));
            }
            let frameable = frameable(res.headers());
            let body = read_limited(res).await?;
            return Ok(Page { final_url: url, frameable, body });
        }
        Err("too many redirects".into())
    }

    async fn resolve(&self, url: &Url) -> Result<SocketAddr, String> {
        if !matches!(url.scheme(), "http" | "https") {
            return Err("only http and https sites can be checked".into());
        }
        let port = url.port_or_known_default().ok_or("no port")?;
        if !self.allow_private && url.port().is_some_and(|p| p != 80 && p != 443) {
            return Err("only the standard web ports (80 and 443) are allowed".into());
        }
        let host = url.host_str().ok_or("the address has no host")?;
        let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
            .await
            .map_err(|_| format!("{host} could not be found (DNS)"))?
            .collect();
        let addr = *addrs.first().ok_or_else(|| format!("{host} could not be found (DNS)"))?;
        if !self.allow_private && addrs.iter().any(|a| !is_public(a.ip())) {
            return Err(format!("{host} points to a private network address"));
        }
        Ok(addr)
    }
}

async fn request(url: &Url, addr: SocketAddr) -> Result<reqwest::Response, String> {
    let host = url.host_str().unwrap_or_default();
    let client = reqwest::Client::builder()
        .redirect(Policy::none())
        .timeout(TIMEOUT)
        .user_agent(USER_AGENT)
        .resolve(host, addr)
        .build()
        .map_err(|e| format!("client error: {e}"))?;
    client.get(url.clone()).header("accept", "text/html,*/*;q=0.5").send().await.map_err(|e| {
        if e.is_timeout() { "the site took too long to answer".to_string() } else { "the site couldn't be reached".to_string() }
    })
}

async fn read_limited(mut res: reqwest::Response) -> Result<String, String> {
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| "the page stopped loading".to_string())? {
        let room = MAX_BYTES.saturating_sub(buf.len());
        buf.extend_from_slice(&chunk[..chunk.len().min(room)]);
        if buf.len() >= MAX_BYTES {
            break;
        }
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn frameable(headers: &reqwest::header::HeaderMap) -> bool {
    if headers.get("x-frame-options").is_some() {
        return false;
    }
    headers.get_all("content-security-policy").iter().filter_map(|v| v.to_str().ok()).all(|csp| {
        csp.split(';').map(str::trim).find(|d| d.to_ascii_lowercase().starts_with("frame-ancestors"))
            .map_or(true, |d| d.split_whitespace().skip(1).any(|s| s == "*"))
    })
}

/// True for addresses on the public internet.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            !(v4.is_private() || v4.is_loopback() || v4.is_link_local() || v4.is_broadcast()
                || v4.is_documentation() || v4.is_unspecified() || v4.is_multicast()
                || a == 0 || (a == 100 && (64..128).contains(&b)) || (a == 198 && (18..20).contains(&b)) || a >= 240)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public(IpAddr::V4(v4));
            }
            let first = v6.segments()[0];
            !(v6.is_loopback() || v6.is_unspecified() || v6.is_multicast()
                || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_and_special_addresses_are_blocked() {
        for ip in ["127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.169.254", "100.64.0.1",
                   "0.0.0.0", "::1", "fd00::1", "fe80::1", "::ffff:127.0.0.1"] {
            assert!(!is_public(ip.parse().unwrap()), "{ip} should be blocked");
        }
        for ip in ["93.184.216.34", "8.8.8.8", "2606:4700::1111"] {
            assert!(is_public(ip.parse().unwrap()), "{ip} should be allowed");
        }
    }

    #[test]
    fn frame_headers() {
        let mut h = reqwest::header::HeaderMap::new();
        assert!(frameable(&h));
        h.insert("content-security-policy", "default-src 'self'; frame-ancestors *".parse().unwrap());
        assert!(frameable(&h));
        h.insert("content-security-policy", "frame-ancestors 'self'".parse().unwrap());
        assert!(!frameable(&h));
        let mut h = reqwest::header::HeaderMap::new();
        h.insert("x-frame-options", "SAMEORIGIN".parse().unwrap());
        assert!(!frameable(&h));
    }
}
