use std::net::IpAddr;
use std::time::Duration;

use anyhow::{Context, Result};
use reqwest::header::{HeaderMap, HeaderName, LOCATION, SERVER};
use serde::Serialize;
use tokio::sync::Mutex;
use tokio::time::Instant;

#[derive(Debug, Clone, Serialize)]
pub struct HostResult {
    pub host: String,
    pub available: bool,
    pub ips: Vec<IpAddr>,
    pub scheme: Option<String>,
    pub status: Option<u16>,
    pub server: Option<String>,
    pub location: Option<String>,
}

impl HostResult {
    fn empty(host: &str) -> Self {
        Self {
            host: host.to_string(),
            available: false,
            ips: Vec::new(),
            scheme: None,
            status: None,
            server: None,
            location: None,
        }
    }
}

struct RateLimiter {
    interval: Duration,
    next: Mutex<Instant>,
}

impl RateLimiter {
    fn new(per_second: u32) -> Self {
        Self {
            interval: Duration::from_secs_f64(1.0 / f64::from(per_second.max(1))),
            next: Mutex::new(Instant::now()),
        }
    }

    async fn wait(&self) {
        let slot = {
            let mut next = self.next.lock().await;
            let slot = (*next).max(Instant::now());
            *next = slot + self.interval;
            slot
        };
        tokio::time::sleep_until(slot).await;
    }
}

pub struct Prober {
    client: reqwest::Client,
    limiter: Option<RateLimiter>,
    attempts: u32,
    resolve: bool,
    dns_timeout: Duration,
}

impl Prober {
    pub fn new(
        client: reqwest::Client,
        attempts: u32,
        rate: Option<u32>,
        resolve: bool,
        dns_timeout: Duration,
    ) -> Self {
        Self {
            client,
            limiter: rate.map(RateLimiter::new),
            attempts,
            resolve,
            dns_timeout,
        }
    }

    pub async fn probe(&self, host: &str) -> HostResult {
        let mut result = HostResult::empty(host);

        if self.resolve {
            match self.lookup(host).await {
                Some(ips) if !ips.is_empty() => result.ips = ips,
                _ => return result,
            }
        }

        for _ in 0..self.attempts {
            for scheme in ["https", "http"] {
                if let Some(limiter) = &self.limiter {
                    limiter.wait().await;
                }
                let url = format!("{scheme}://{host}");
                if let Ok(response) = self.client.head(&url).send().await {
                    result.available = true;
                    result.scheme = Some(scheme.to_string());
                    result.status = Some(response.status().as_u16());
                    result.server = header_value(response.headers(), &SERVER);
                    result.location = header_value(response.headers(), &LOCATION);
                    return result;
                }
            }
        }
        result
    }

    async fn lookup(&self, host: &str) -> Option<Vec<IpAddr>> {
        let addrs = tokio::time::timeout(self.dns_timeout, tokio::net::lookup_host((host, 80)))
            .await
            .ok()?
            .ok()?;
        let mut ips: Vec<IpAddr> = addrs.map(|a| a.ip()).collect();
        ips.sort();
        ips.dedup();
        Some(ips)
    }
}

fn header_value(headers: &HeaderMap, name: &HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

pub fn proxy_in_use(proxy: Option<&str>) -> bool {
    proxy.is_some()
        || [
            "HTTPS_PROXY",
            "https_proxy",
            "HTTP_PROXY",
            "http_proxy",
            "ALL_PROXY",
            "all_proxy",
        ]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty()))
}

pub fn build_client(timeout_secs: u64, proxy: Option<&str>) -> Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .user_agent(concat!("domp/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(timeout_secs))
        .redirect(reqwest::redirect::Policy::none());
    if let Some(url) = proxy {
        let proxy =
            reqwest::Proxy::all(url).with_context(|| format!("invalid proxy URL {url}"))?;
        builder = builder.proxy(proxy);
    }
    builder.build().context("Error creating HTTP client")
}

pub async fn fetch_public_ip(client: &reqwest::Client) -> Result<String> {
    let ip = client
        .get("https://api.seeip.org")
        .send()
        .await
        .context("error sending request to api.seeip.org")?
        .error_for_status()
        .context("api.seeip.org returned an error")?
        .text()
        .await
        .context("error reading response from api.seeip.org")?;
    Ok(ip.trim().to_string())
}
