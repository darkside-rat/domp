# domp

Find subdomains in public certificate transparency logs and check which of them actually respond.

`domp` takes a query for [crt.sh](https://crt.sh), extracts every hostname from the results, probes them concurrently over HTTPS/HTTP, and writes a plain `host: available` / `host: not available` list to a file.

```
·▄▄▄▄        • ▌ ▄ ·.  ▄▄▄·
██▪ ██ ▪     ·██ ▐███▪▐█ ▄█
▐█· ▐█▌ ▄█▀▄ ▐█ ▌▐▌▐█· ██▀·
██. ██ ▐█▌.▐▌██ ██▌▐█▌▐█▪·•
▀▀▀▀▀•  ▀█▄▀▪▀▀  █▪▀▀▀.▀

External IP: 203.0.113.7
Continue? [y/N]: y
Output file: 06-12-2026_example.com
Domains found: 214
Pinging: staging.example.com
[ 42%] [#####.......] ETA 12s
```

## Features

- **One required argument**: your crt.sh query. Everything else is optional.
- **Asynchronous probing** built on Tokio. Hundreds of hosts are checked at once instead of one by one.
- **Survives a flaky crt.sh.** If the request fails for any reason (502, timeout, dropped connection, malformed response), `domp` waits 15 seconds and tries again until it succeeds.
- **Live terminal UI.** Status lines replace each other in place, the current target is shown, and a compact progress bar with percentage and ETA stays at the bottom, apt-style.
- **Shows your external IP and asks for confirmation** before sending anything, so you always know which address the scan comes from (useful behind a VPN or proxy). Skip the prompt with `--yes`.
- **Clean output.** The result file contains only `host: available` or `host: not available`, one per line, sorted alphabetically.
- **Pipe-friendly.** All messages go to stderr; when stderr is not a terminal the animations are replaced with plain log lines.

## Installation

You need a recent stable [Rust toolchain](https://rustup.rs).

```sh
git clone https://github.com/darksiderat/domp.git
cd domp
cargo build --release
```

The binary is at `target/release/domp`. To install it into your `PATH`:

```sh
cargo install --path .
```

TLS is handled by `rustls`, so OpenSSL is not required.

## Usage

```
domp [OPTIONS] <QUERY>
```

`<QUERY>` is passed to crt.sh as the `q=` parameter, so everything crt.sh accepts works here. `%` is a wildcard.

```sh
# Exact name and its certificates
domp example.com

# All subdomains (quote the wildcard so your shell leaves it alone)
domp '%.example.com'

# Three attempts per host, 100 hosts at a time, skip the confirmation
domp '%.example.com' -c 3 -j 100 -y

# Write into a directory (file name is generated), creating it if needed
domp '%.example.com' -o ~/scans/

# Write to a specific file
domp '%.example.com' -o results.txt
```

### Options

| Option | Default | Description |
| --- | --- | --- |
| `<QUERY>` | required | Value for `q=` in the crt.sh request |
| `-c`, `--count <N>` | `1` | Attempts per host before it is marked `not available` (minimum 1) |
| `-o`, `--output <PATH>` | `DD-MM-YYYY_<query>` | Output file, or a directory (existing, or ending in `/`) to place the default-named file in. Missing directories are created |
| `-t`, `--timeout <SECONDS>` | `5` | Timeout of a single probe request |
| `-j`, `--concurrency <N>` | `50` | How many hosts are probed at the same time |
| `-y`, `--yes` | off | Do not ask for confirmation after showing the external IP |
| `-h`, `--help` | | Print help |
| `-V`, `--version` | | Print version |

### Output file

The default name is the current date plus your query, with every character that is not a letter, digit, `.`, `-` or `_` replaced by `_`. For example, `domp '%.example.com'` on 6 December 2026 writes `06-12-2026__.example.com`.

Contents:

```
api.example.com: available
example.com: available
old.example.com: not available
staging.example.com: available
```

## How it works

1. Parses arguments and prints the banner.
2. Asks `api.seeip.org` for your external IP and prints it. If the lookup fails it says so and still lets you decide.
3. Waits for your confirmation (unless `--yes`).
4. Requests `https://crt.sh/json?q=<query>`. On any failure it retries every 15 seconds, indefinitely.
5. Extracts hostnames from the `name_value` field of every certificate entry. Wildcard prefixes (`*.`) are stripped, names are lowercased and de-duplicated, and e-mail addresses found in certificates are skipped.
6. Probes each host with an HTTP `HEAD` request, first over `https`, then over `http`, up to `--count` times. At most `--concurrency` hosts are in flight at once.
7. Sorts the results, writes the file, and prints `Result: X out of Y are available.`

### What "available" means

A host is `available` if it returned **any** HTTP response over HTTPS or HTTP, including 3xx, 4xx and 5xx. It is `not available` only if every attempt failed at the connection level (DNS failure, refused connection, TLS error or timeout).

This is not an ICMP ping. Redirects are not followed, so a `301` counts as a live host. Hosts that listen only on non-standard ports, or that answer neither on 80 nor 443, will show as `not available`.

## Notes and limitations

- The retry loop never gives up. If crt.sh stays down, `domp` keeps waiting; stop it with `Ctrl+C`.
- crt.sh can be slow on large queries. The request to crt.sh has a fixed 60 second timeout, independent of `--timeout`.
- A very high `--concurrency` can hit your system's open-file limit (`ulimit -n`) or your network's limits.
- The external IP lookup sends one request to a third-party service on every run.
- Without a terminal on stdin and without `--yes`, `domp` treats the missing answer as "no" and exits.

## Responsible use

Hostnames come from public certificate transparency logs, and probing sends one lightweight `HEAD` request per attempt to each listed host. Even so, only scan domains you own or are explicitly authorized to test, and keep concurrency reasonable.

## Project layout

```
.
├── Cargo.toml
└── src
    └── main.rs
```

Main dependencies: `tokio` (async runtime), `reqwest` (HTTP), `clap` (CLI), `serde` (JSON), `indicatif` (progress output), `anyhow` (errors), `chrono` (date in the default file name).
