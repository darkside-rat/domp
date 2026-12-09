use std::io::{self, IsTerminal, Write};
use std::time::Duration;

use anyhow::{Context, Result};
use indicatif::{MultiProgress, ProgressBar, ProgressStyle};

pub const BANNER: &str = r"
·▄▄▄▄        • ▌ ▄ ·.  ▄▄▄·
██▪ ██ ▪     ·██ ▐███▪▐█ ▄█
▐█· ▐█▌ ▄█▀▄ ▐█ ▌▐▌▐█· ██▀·
██. ██ ▐█▌.▐▌██ ██▌▐█▌▐█▪·•
▀▀▀▀▀•  ▀█▄▀▪▀▀  █▪▀▀▀.▀";

#[derive(Clone)]
pub struct Ui {
    mp: MultiProgress,
    pub status_bar: ProgressBar,
    interactive: bool,
}

impl Ui {
    pub fn new() -> Result<Self> {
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

    pub fn status(&self, msg: impl Into<String>) {
        let msg = msg.into();
        if self.interactive {
            self.status_bar.set_message(msg);
        } else {
            eprintln!("{msg}");
        }
    }

    pub fn line(&self, msg: &str) {
        if self.interactive {
            let _ = self.mp.println(msg);
        } else {
            eprintln!("{msg}");
        }
    }

    pub fn add_probe_bars(&self, total: u64) -> Result<(ProgressBar, ProgressBar)> {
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

pub fn confirm(question: &str) -> Result<bool> {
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
