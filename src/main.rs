use std::collections::BTreeSet;
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use chrono::Local;
use clap::Parser;
use futures::stream::{self, StreamExt};
use indicatif::{MultiProgress, ProgressBar, ProgressStyle};
use serde::Deserialize;

const RETRY_INTERVAL: Duration = Duration::from_secs(15);

const BANNER: &str = r"
·▄▄▄▄        • ▌ ▄ ·.  ▄▄▄·
██▪ ██ ▪     ·██ ▐███▪▐█ ▄█
▐█· ▐█▌ ▄█▀▄ ▐█ ▌▐▌▐█· ██▀·
██. ██ ▐█▌.▐▌██ ██▌▐█▌▐█▪·•
▀▀▀▀▀•  ▀█▄▀▪▀▀  █▪▀▀▀.▀";

#[derive(Parser, Debug)]
#[command(name = "domp", version)]
struct Args {
    query: String,

    #[arg(short, long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
    count: u32,

    #[arg(short, long)]
    output: Option<String>,

    #[arg(short, long, default_value_t = 5)]
    timeout: u64,

    #[arg(short = 'j', long, default_value_t = 50)]
    concurrency: usize,

    #[arg(short, long)]
    yes: bool,
}

#[derive(Debug, Deserialize)]
struct CrtEntry {
    name_value: String,
}

#[derive(Clone)]
struct Ui {
    mp: MultiProgress,
    status_bar: ProgressBar,
    interactive: bool,
}

impl Ui {
    fn new() -> Result<Self> {
        let dots = ProgressStyle::with_template("{msg} {spinner}")
            .context("invalid status template")?
            .tick_strings(&[".  ", ".. ", "...", "   ", "..."]);
        let mp = MultiProgress::new();
        let status_bar = mp.add(ProgressBar::new_spinner().with_style(dots));
        status_bar.enable_steady_tick(Duration::from_millis(300));
        Ok(Self {
            mp,
            status_bar,
            interactive: io::stderr().is_terminal(),
        })
    }

    fn status(&self, msg: impl Into<String>) {
        let msg = msg.into();
        if self.interactive {
            self.status_bar.set_message(msg);
        } else {
            eprintln!("{msg}");
        }
    }

    fn line(&self, msg: &str) {
        if self.interactive {
            let _ = self.mp.println(msg);
        } else {
            eprintln!("{msg}");
        }
    }

    fn add_probe_bars(&self, total: u64) -> Result<(ProgressBar, ProgressBar)> {
        let line_style = ProgressStyle::with_template("{msg}").context("invalid line template")?;
        let bar_style = ProgressStyle::with_template("[{percent:>3}%] [{bar:12}] ETA {eta}")
            .context("invalid bar template")?
            .progress_chars("##.");
        let target = self
            .mp
            .add(ProgressBar::new_spinner().with_style(line_style));
        let bar = self.mp.add(ProgressBar::new(total).with_style(bar_style));
        Ok((target, bar))
    }
}

fn sanitize_for_filename(s: &str) -> String {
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

fn resolve_output_path(output: Option<&str>, query: &str) -> PathBuf {
    let default_name = format!(
        "{}_{}",
        Local::now().format("%d-%m-%Y"),
        sanitize_for_filename(query)
    );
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

async fn is_available(client: &reqwest::Client, host: &str, attempts: u32) -> bool {
    for _ in 0..attempts {
        for scheme in ["https", "http"] {
            let url = format!("{scheme}://{host}");
            if client.head(&url).send().await.is_ok() {
                return true;
            }
        }
    }
    false
}

async fn fetch_public_ip(client: &reqwest::Client) -> Result<String> {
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

fn confirm(question: &str) -> Result<bool> {
    eprint!("{question} [y/N]: ");
    io::stderr().flush()?;

    let mut answer = String::new();
    let bytes = io::stdin()
        .read_line(&mut answer)
        .context("error reading the response.")?;
    if bytes == 0 {
        eprintln!("\nNo interactive input. Use --yes to skip the question.");
        return Ok(false);
    }
    Ok(matches!(answer.trim().to_lowercase().as_str(), "y" | "yes"))
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    eprintln!("{BANNER}\n");

    let output_path = resolve_output_path(args.output.as_deref(), &args.query);

    let client = reqwest::Client::builder()
        .user_agent(concat!("domp/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(args.timeout))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .context("Error creating HTTP client")?;

    match fetch_public_ip(&client).await {
        Ok(ip) => eprintln!("External IP: {ip}"),
        Err(e) => eprintln!("Error enumerating external IP: {e:#}"),
    }
    if !args.yes && !confirm("Continue?")? {
        eprintln!("Cancelled.");
        return Ok(());
    }

    eprintln!("Output file: {}", output_path.display());
    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("error creating directory {}", parent.display()))?;
        }
    }

    let ui = Ui::new()?;
    let subdomains = fetch_subdomains_with_retry(&client, &ui, &args.query).await;
    if subdomains.is_empty() {
        ui.status_bar.finish_and_clear();
        ui.line("crt.sh hasn't returned anything.");
        return Ok(());
    }
    ui.line(&format!("Domains found: {}", subdomains.len()));
    ui.status_bar.finish_and_clear();

    let (target, bar) = ui.add_probe_bars(subdomains.len() as u64)?;
    let attempts = args.count;
    let mut results: Vec<(String, bool)> = stream::iter(subdomains)
        .map(|host| {
            let client = client.clone();
            let target = target.clone();
            let bar = bar.clone();
            async move {
                target.set_message(format!("Pinging: {host}"));
                let ok = is_available(&client, &host, attempts).await;
                bar.inc(1);
                (host, ok)
            }
        })
        .buffer_unordered(args.concurrency.max(1))
        .collect()
        .await;

    results.sort();

    let mut text = String::new();
    for (host, ok) in &results {
        let status = if *ok { "available" } else { "not available" };
        text.push_str(&format!("{host}: {status}\n"));
    }
    let write_result = std::fs::write(&output_path, text);

    target.finish_and_clear();
    bar.finish_and_clear();
    write_result.with_context(|| format!("error writing to file {}", output_path.display()))?;

    let alive = results.iter().filter(|(_, ok)| *ok).count();
    ui.line(&format!(
        "Result: {alive} out of {} are available.",
        results.len()
    ));
    Ok(())
}
