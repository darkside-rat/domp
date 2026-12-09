use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Deserialize;

use crate::cache;
use crate::cli::Args;
use crate::output::{sanitize_for_filename, Report};
use crate::probe::HostResult;

pub struct Baseline {
    pub source: String,
    pub taken_at: Option<String>,
    pub hosts: BTreeMap<String, bool>,
}

#[derive(Debug, Default)]
pub struct Diff {
    pub new: Vec<(String, bool)>,
    pub removed: Vec<(String, bool)>,
    pub changed: Vec<(String, bool)>,
}

impl Diff {
    fn is_empty(&self) -> bool {
        self.new.is_empty() && self.removed.is_empty() && self.changed.is_empty()
    }
}

#[derive(Deserialize)]
struct Stored {
    query: Option<String>,
    generated_at: Option<String>,
    results: Vec<StoredHost>,
}

#[derive(Deserialize)]
struct StoredHost {
    host: String,
    available: bool,
}

impl Stored {
    fn into_baseline(self, source: String) -> Baseline {
        Baseline {
            source,
            taken_at: self.generated_at,
            hosts: self
                .results
                .into_iter()
                .map(|h| (h.host, h.available))
                .collect(),
        }
    }
}

fn snapshot_path(query: &str) -> PathBuf {
    cache::dir()
        .join("snapshots")
        .join(format!("{}.json", sanitize_for_filename(query)))
}

fn load_file(path: &Path) -> Result<Baseline> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("error reading file {}", path.display()))?;
    let source = path.display().to_string();

    if let Ok(stored) = serde_json::from_str::<Stored>(&text) {
        return Ok(stored.into_baseline(source));
    }

    let mut hosts = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(host) = line.strip_suffix(": not available") {
            hosts.insert(host.trim().to_string(), false);
        } else if let Some(host) = line.strip_suffix(": available") {
            hosts.insert(host.trim().to_string(), true);
        }
    }
    if hosts.is_empty() {
        bail!("could not read previous results from {source}: expected a JSON or txt results file");
    }
    Ok(Baseline {
        source,
        taken_at: None,
        hosts,
    })
}

pub fn load_baseline(args: &Args) -> Result<Option<Baseline>> {
    if let Some(path) = &args.diff_from {
        return load_file(path).map(Some);
    }
    if args.diff {
        let stored: Option<Stored> = cache::read_json(&snapshot_path(&args.query));
        return Ok(stored
            .filter(|s| s.query.as_deref() == Some(args.query.as_str()))
            .map(|s| s.into_baseline("previous run".to_string())));
    }
    Ok(None)
}

pub fn save_snapshot(report: &Report) -> Result<()> {
    cache::write_json(&snapshot_path(&report.query), report)
}

pub fn compare(base: &Baseline, current: &[HostResult]) -> Diff {
    let now: BTreeMap<&str, bool> = current
        .iter()
        .map(|r| (r.host.as_str(), r.available))
        .collect();
    let mut diff = Diff::default();

    for (host, &is_available) in &now {
        match base.hosts.get(*host) {
            None => diff.new.push((host.to_string(), is_available)),
            Some(&was_available) if was_available != is_available => {
                diff.changed.push((host.to_string(), is_available))
            }
            Some(_) => {}
        }
    }
    for (host, &was_available) in &base.hosts {
        if !now.contains_key(host.as_str()) {
            diff.removed.push((host.clone(), was_available));
        }
    }
    diff
}

fn status_text(available: bool) -> &'static str {
    if available {
        "available"
    } else {
        "not available"
    }
}

pub fn render(diff: &Diff, base: &Baseline) -> String {
    let from = match &base.taken_at {
        Some(taken_at) => format!("{} ({taken_at})", base.source),
        None => base.source.clone(),
    };
    if diff.is_empty() {
        return format!("No changes since {from}.\n");
    }

    let mut text = format!("Changes since {from}:\n");
    if !diff.new.is_empty() {
        text.push_str(&format!("New ({}):\n", diff.new.len()));
        for (host, ok) in &diff.new {
            text.push_str(&format!("  + {host} ({})\n", status_text(*ok)));
        }
    }
    if !diff.removed.is_empty() {
        text.push_str(&format!("Removed ({}):\n", diff.removed.len()));
        for (host, ok) in &diff.removed {
            text.push_str(&format!("  - {host} (was {})\n", status_text(*ok)));
        }
    }
    if !diff.changed.is_empty() {
        text.push_str(&format!("Changed ({}):\n", diff.changed.len()));
        for (host, now) in &diff.changed {
            text.push_str(&format!(
                "  ~ {host}: {} -> {}\n",
                status_text(!*now),
                status_text(*now)
            ));
        }
    }
    text
}
