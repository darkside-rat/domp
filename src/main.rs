mod cache;
mod cli;
mod crtsh;
mod diff;
mod output;
mod probe;
mod ui;

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::Local;
use clap::Parser;
use futures::stream::{self, StreamExt};

use cli::Args;
use output::Report;
use probe::{HostResult, Prober};
use ui::{confirm, Ui, BANNER};

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    eprintln!("{BANNER}\n");

    let output_path = output::resolve_output_path(args.output.as_deref(), &args.query, args.format);
    let nmap_path = output::nmap_path(&output_path);
    let baseline = diff::load_baseline(&args)?;

    let client = probe::build_client(args.timeout, args.proxy.as_deref())?;

    match probe::fetch_public_ip(&client).await {
        Ok(ip) => eprintln!("External IP: {ip}"),
        Err(e) => eprintln!("Error enumerating external IP: {e:#}"),
    }
    if !args.yes && !confirm("Continue?")? {
        eprintln!("Cancelled.");
        return Ok(());
    }

    eprintln!("Output file: {}", output_path.display());
    if args.nmap {
        eprintln!("Nmap file: {}", nmap_path.display());
    }
    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("error creating directory {}", parent.display()))?;
        }
    }

    let ui = Ui::new()?;
    let subdomains = crtsh::load_subdomains(
        &client,
        &ui,
        &args.query,
        args.cache_ttl,
        !args.no_cache,
    )
    .await;
    if subdomains.is_empty() {
        ui.status_bar.finish_and_clear();
        ui.line("crt.sh hasn't returned anything.");
        return Ok(());
    }
    ui.line(&format!("Domains found: {}", subdomains.len()));
    ui.status_bar.finish_and_clear();

    let resolve = !probe::proxy_in_use(args.proxy.as_deref());
    if !resolve {
        ui.line("Proxy in use: local DNS resolution is skipped, IP addresses are not collected.");
    }

    let (target, bar) = ui.add_probe_bars(subdomains.len() as u64)?;
    let prober = Arc::new(Prober::new(
        client.clone(),
        args.count,
        args.rate,
        resolve,
        Duration::from_secs(args.timeout),
    ));
    let mut results: Vec<HostResult> = stream::iter(subdomains)
        .map(|host| {
            let prober = prober.clone();
            let target = target.clone();
            let bar = bar.clone();
            async move {
                target.set_message(format!("Pinging: {host}"));
                let result = prober.probe(&host).await;
                bar.inc(1);
                result
            }
        })
        .buffer_unordered(args.concurrency.max(1))
        .collect()
        .await;

    output::sort_results(&mut results);
    let groups = args.group_by_ip.then(|| output::group_by_ip(&results));
    let report = Report {
        query: args.query.clone(),
        generated_at: Local::now().to_rfc3339(),
        results,
        groups,
    };

    let write_result = output::write_report(&output_path, &report, args.format);
    let nmap_result = args
        .nmap
        .then(|| output::write_nmap(&nmap_path, &report.results));

    target.finish_and_clear();
    bar.finish_and_clear();
    write_result?;
    let nmap_created = nmap_result.transpose()?;

    let alive = report.results.iter().filter(|r| r.available).count();
    ui.line(&format!(
        "Result: {alive} out of {} are available.",
        report.results.len()
    ));
    if nmap_created == Some(false) {
        ui.line("Nmap file not created: no available hosts.");
    }
    if let Some(groups) = &report.groups {
        match groups.first() {
            Some(top) => ui.line(&format!(
                "IP groups: {} (largest: {} with {} {})",
                groups.len(),
                top.ip,
                top.hosts.len(),
                if top.hosts.len() == 1 { "host" } else { "hosts" }
            )),
            None => ui.line("IP groups: none (no host resolved)."),
        }
    }

    if args.diff || args.diff_from.is_some() {
        match &baseline {
            Some(base) => {
                let changes = diff::compare(base, &report.results);
                print!("{}", diff::render(&changes, base));
            }
            None => ui.line("No previous snapshot for this query; saving the current results as the baseline."),
        }
    }
    if args.diff {
        diff::save_snapshot(&report).context("error saving the diff snapshot")?;
    }
    Ok(())
}
