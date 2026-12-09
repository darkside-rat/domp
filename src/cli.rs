use std::path::PathBuf;

use clap::{Parser, ValueEnum};

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Format {
    Txt,
    Json,
    Csv,
}

impl Format {
    pub fn extension(self) -> Option<&'static str> {
        match self {
            Format::Txt => None,
            Format::Json => Some("json"),
            Format::Csv => Some("csv"),
        }
    }
}

#[derive(Parser, Debug)]
#[command(name = "domp", version)]
pub struct Args {
    pub query: String,

    #[arg(short, long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
    pub count: u32,

    #[arg(short, long)]
    pub output: Option<String>,

    #[arg(short, long, default_value_t = 5)]
    pub timeout: u64,

    #[arg(short = 'j', long, default_value_t = 50)]
    pub concurrency: usize,

    #[arg(short, long)]
    pub yes: bool,

    #[arg(short, long)]
    pub nmap: bool,

    #[arg(short, long, value_enum, default_value_t = Format::Txt)]
    pub format: Format,

    #[arg(short, long, value_parser = clap::value_parser!(u32).range(1..))]
    pub rate: Option<u32>,

    #[arg(short, long)]
    pub proxy: Option<String>,

    #[arg(short, long)]
    pub diff: bool,

    #[arg(long)]
    pub diff_from: Option<PathBuf>,

    #[arg(short, long)]
    pub group_by_ip: bool,

    #[arg(long, default_value_t = 60)]
    pub cache_ttl: u64,

    #[arg(long)]
    pub no_cache: bool,
}
