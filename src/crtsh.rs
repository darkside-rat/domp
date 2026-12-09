use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::cache;
use crate::output::sanitize_for_filename;
use crate::ui::Ui;

const RETRY_INTERVAL: Duration = Duration::from_secs(15);

#[derive(Debug, Deserialize)]
struct CrtEntry {
    name_value: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct CachedHosts {
    query: String,
    fetched_at: u64,
    hosts: Vec<String>,
}

fn cache_path(query: &str) -> PathBuf {
    cache::dir()
        .join("crtsh")
        .join(format!("{}.json", sanitize_for_filename(query)))
}

fn short_error(e: &anyhow::Error) -> String {
    let top = e.to_string();
    let root = e.root_cause().to_string();
    if root == top {
        top
    } else {
        format!("{top} ({root})")
    }
}

async fn fetch_subdomains(
    client: &reqwest::Client,
    ui: &Ui,
    query: &str,
) -> Result<BTreeSet<String>> {
    ui.status(format!("Requesting crt.sh for q={query}"));

    let hint = {
        let ui = ui.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(1)).await;
            ui.status("Request sent, waiting for response");
        })
    };

    let response = client
        .get("https://crt.sh/json")
        .query(&[("q", query)])
        .timeout(Duration::from_secs(60))
        .send()
        .await;
    hint.abort();
    let response = response.context("Error sending request to crt.sh")?;

    let status = response.status();
    if !status.is_success() {
        bail!("crt.sh returned HTTP {status}");
    }

    ui.status("Response received, reading data");
    let entries: Vec<CrtEntry> = response
        .json()
        .await
        .context("Error parsing JSON from crt.sh")?;

    let mut hosts = BTreeSet::new();
    for entry in entries {
        for raw in entry.name_value.lines() {
            let name = raw.trim().trim_start_matches("*.").to_lowercase();
            if name.is_empty() || name.contains('@') {
                continue;
            }
            hosts.insert(name);
        }
    }
    Ok(hosts)
}

async fn fetch_subdomains_with_retry(
    client: &reqwest::Client,
    ui: &Ui,
    query: &str,
) -> BTreeSet<String> {
    let mut attempt: u32 = 1;
    loop {
        match fetch_subdomains(client, ui, query).await {
            Ok(hosts) => return hosts,
            Err(e) => {
                ui.status(format!(
                    "Attempt {attempt} failed: {}. Retrying in {}s",
                    short_error(&e),
                    RETRY_INTERVAL.as_secs()
                ));
                tokio::time::sleep(RETRY_INTERVAL).await;
                attempt += 1;
            }
        }
    }
}

pub async fn load_subdomains(
    client: &reqwest::Client,
    ui: &Ui,
    query: &str,
    ttl_minutes: u64,
    read_cache: bool,
) -> BTreeSet<String> {
    let path = cache_path(query);
    let ttl_secs = ttl_minutes.saturating_mul(60);

    if read_cache && ttl_secs > 0 {
        if let Some(cached) = cache::read_json::<CachedHosts>(&path) {
            let age = cache::now_secs().saturating_sub(cached.fetched_at);
            if cached.query == query && age < ttl_secs && !cached.hosts.is_empty() {
                ui.line(&format!(
                    "Using cached crt.sh response ({} min old)",
                    age / 60
                ));
                return cached.hosts.into_iter().collect();
            }
        }
    }

    let hosts = fetch_subdomains_with_retry(client, ui, query).await;

    if ttl_secs > 0 && !hosts.is_empty() {
        let entry = CachedHosts {
            query: query.to_string(),
            fetched_at: cache::now_secs(),
            hosts: hosts.iter().cloned().collect(),
        };
        if let Err(e) = cache::write_json(&path, &entry) {
            ui.line(&format!("Could not write cache: {}", short_error(&e)));
        }
    }
    hosts
}
