use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::Local;
use serde::Serialize;

use crate::cli::Format;
use crate::probe::HostResult;

#[derive(Debug, Serialize)]
pub struct IpGroup {
    pub ip: String,
    pub hosts: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub query: String,
    pub generated_at: String,
    pub results: Vec<HostResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groups: Option<Vec<IpGroup>>,
}

pub fn sanitize_for_filename(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub fn resolve_output_path(output: Option<&str>, query: &str, format: Format) -> PathBuf {
    let mut default_name = format!(
        "{}_{}",
        Local::now().format("%d-%m-%Y"),
        sanitize_for_filename(query)
    );
    if let Some(ext) = format.extension() {
        default_name.push('.');
        default_name.push_str(ext);
    }
    match output {
        None => PathBuf::from(default_name),
        Some(raw) => {
            let path = PathBuf::from(raw);
            let is_dir =
                path.is_dir() || raw.ends_with('/') || raw.ends_with(std::path::MAIN_SEPARATOR);
            if is_dir {
                path.join(default_name)
            } else {
                path
            }
        }
    }
}

pub fn nmap_path(output_path: &Path) -> PathBuf {
    let mut name = output_path.file_name().unwrap_or_default().to_os_string();
    name.push(".nmap");
    output_path.with_file_name(name)
}

pub fn sort_results(results: &mut [HostResult]) {
    results.sort_by(|a, b| {
        b.available
            .cmp(&a.available)
            .then_with(|| a.host.cmp(&b.host))
    });
}

pub fn group_by_ip(results: &[HostResult]) -> Vec<IpGroup> {
    let mut map: BTreeMap<IpAddr, Vec<String>> = BTreeMap::new();
    for result in results {
        for ip in &result.ips {
            map.entry(*ip).or_default().push(result.host.clone());
        }
    }
    let mut groups: Vec<IpGroup> = map
        .into_iter()
        .map(|(ip, hosts)| IpGroup {
            ip: ip.to_string(),
            hosts,
        })
        .collect();
    groups.sort_by(|a, b| {
        b.hosts
            .len()
            .cmp(&a.hosts.len())
            .then_with(|| a.ip.cmp(&b.ip))
    });
    groups
}

fn hosts_word(n: usize) -> &'static str {
    if n == 1 {
        "host"
    } else {
        "hosts"
    }
}

fn status_text(available: bool) -> &'static str {
    if available {
        "available"
    } else {
        "not available"
    }
}

fn render_txt(report: &Report) -> String {
    let mut text = String::new();
    match &report.groups {
        None => {
            for r in &report.results {
                text.push_str(&format!("{}: {}\n", r.host, status_text(r.available)));
            }
        }
        Some(groups) => {
            let status: HashMap<&str, bool> = report
                .results
                .iter()
                .map(|r| (r.host.as_str(), r.available))
                .collect();
            for group in groups {
                text.push_str(&format!(
                    "{} ({} {})\n",
                    group.ip,
                    group.hosts.len(),
                    hosts_word(group.hosts.len())
                ));
                for host in &group.hosts {
                    let ok = status.get(host.as_str()).copied().unwrap_or(false);
                    text.push_str(&format!("  {host}: {}\n", status_text(ok)));
                }
                text.push('\n');
            }
            let unresolved: Vec<&HostResult> =
                report.results.iter().filter(|r| r.ips.is_empty()).collect();
            if !unresolved.is_empty() {
                text.push_str(&format!(
                    "unresolved ({} {})\n",
                    unresolved.len(),
                    hosts_word(unresolved.len())
                ));
                for r in unresolved {
                    text.push_str(&format!("  {}: {}\n", r.host, status_text(r.available)));
                }
            }
        }
    }
    while text.ends_with("\n\n") {
        text.pop();
    }
    text
}

fn csv_field(value: &str) -> String {
    let mut v = value.to_string();
    if v.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        v.insert(0, '\'');
    }
    if v.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v
    }
}

fn render_csv(report: &Report) -> String {
    let mut text = String::from("host,available,status,scheme,ips,server,location\n");
    for r in &report.results {
        let ips = r
            .ips
            .iter()
            .map(|ip| ip.to_string())
            .collect::<Vec<_>>()
            .join(";");
        let fields = [
            csv_field(&r.host),
            r.available.to_string(),
            r.status.map(|s| s.to_string()).unwrap_or_default(),
            csv_field(r.scheme.as_deref().unwrap_or("")),
            csv_field(&ips),
            csv_field(r.server.as_deref().unwrap_or("")),
            csv_field(r.location.as_deref().unwrap_or("")),
        ];
        text.push_str(&fields.join(","));
        text.push('\n');
    }
    text
}

fn render(report: &Report, format: Format) -> Result<String> {
    match format {
        Format::Txt => Ok(render_txt(report)),
        Format::Json => {
            let mut text =
                serde_json::to_string_pretty(report).context("error serializing results")?;
            text.push('\n');
            Ok(text)
        }
        Format::Csv => Ok(render_csv(report)),
    }
}

pub fn write_report(path: &Path, report: &Report, format: Format) -> Result<()> {
    let text = render(report, format)?;
    std::fs::write(path, text)
        .with_context(|| format!("error writing to file {}", path.display()))
}

pub fn write_nmap(path: &Path, results: &[HostResult]) -> Result<bool> {
    let list: String = results
        .iter()
        .filter(|r| r.available)
        .map(|r| format!("{}\n", r.host))
        .collect();
    if list.is_empty() {
        return Ok(false);
    }
    std::fs::write(path, list)
        .with_context(|| format!("error writing to file {}", path.display()))?;
    Ok(true)
}
