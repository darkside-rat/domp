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
- **Clean output.** The result file contains only `host: available` or `host: not available`, one per line. Available hosts come first, then unavailable ones, each group sorted alphabetically.
- **Rich output formats.** Plain text, JSON or CSV with the full set of fields (status code, scheme, IPs, `Server` and `Location` headers).
- **Grouping by IP.** See at a glance that 40 subdomains sit behind one CDN or load balancer.
- **Diff mode.** Compare with the previous run and see new, removed and status-changed hosts. Combined with cron it becomes lightweight monitoring.
- **crt.sh cache.** Responses are cached for an hour, so repeated runs are instant and a flaky crt.sh matters less.
- **Rate limit and proxy.** Cap requests per second and route everything through an HTTP or SOCKS5 proxy.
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

# JSON with full details, grouped by IP in the console summary
domp '%.example.com' -f json -g -y

# At most 10 requests per second through a SOCKS5 proxy (e.g. Tor)
domp '%.example.com' -r 10 -p socks5h://127.0.0.1:9050 -y

# Monitoring: compare with the previous run, e.g. from cron
domp '%.example.com' -y -d
```

### Options

| Option | Default | Description |
| --- | --- | --- |
| `<QUERY>` | required | Value for `q=` in the crt.sh request |
| `-c`, `--count <N>` | `1` | Attempts per host before it is marked `not available` (minimum 1) |
| `-o`, `--output <PATH>` | `DD-MM-YYYY_<query>` | Output file, or a directory (existing, or ending in `/`) to place the default-named file in. Missing directories are created |
| `-t`, `--timeout <SECONDS>` | `5` | Timeout of a single probe request |
| `-j`, `--concurrency <N>` | `50` | How many hosts are probed at the same time |
| `-n`, `--nmap` | off | Also write `<output file>.nmap` with the available hosts only, one per line, ready for `nmap -iL` |
| `-f`, `--format <FORMAT>` | `txt` | Output format: `txt`, `json` or `csv`. The default file name gets a `.json` / `.csv` extension |
| `-r`, `--rate <N>` | unlimited | Maximum HTTP requests per second, shared by all hosts (minimum 1) |
| `-p`, `--proxy <URL>` | none | Send all requests through a proxy: `http://`, `https://`, `socks5://` or `socks5h://` |
| `-g`, `--group-by-ip` | off | Group hosts by IP address (see below) |
| `-d`, `--diff` | off | Compare with the previous run of the same query and save the current results as the new baseline |
| `--diff-from <FILE>` | none | Compare with a previous results file (JSON or txt) instead; does not touch the saved baseline |
| `--cache-ttl <MINUTES>` | `60` | How long a crt.sh response stays valid; `0` disables the cache completely |
| `--no-cache` | off | Ignore the cached crt.sh response and fetch a fresh one (the cache is still updated) |
| `-y`, `--yes` | off | Do not ask for confirmation after showing the external IP |
| `-h`, `--help` | | Print help |
| `-V`, `--version` | | Print version |

### Output file

The default name is the current date plus your query, with every character that is not a letter, digit, `.`, `-` or `_` replaced by `_`. For example, `domp '%.example.com'` on 6 December 2026 writes `06-12-2026__.example.com`.

Contents:

```
api.example.com: available
example.com: available
staging.example.com: available
old.example.com: not available
```

### JSON and CSV

`--format json` writes one object:

```json
{
  "query": "example.com",
  "generated_at": "2026-12-09T10:52:19+00:00",
  "results": [
    {
      "host": "api.example.com",
      "available": true,
      "ips": ["93.184.216.34"],
      "scheme": "https",
      "status": 200,
      "server": "nginx",
      "location": null
    }
  ]
}
```

`--format csv` has the columns `host,available,status,scheme,ips,server,location`; multiple IPs are separated by `;`. Fields that start with `=`, `+`, `-` or `@` are prefixed with `'` so spreadsheets do not treat them as formulas.

### Grouping by IP

With `--group-by-ip`, the text output is split into blocks, largest group first:

```
93.184.216.34 (3 hosts)
  api.example.com: available
  example.com: available
  www.example.com: available

198.51.100.9 (1 host)
  old.example.com: not available

unresolved (1 host)
  gone.example.com: not available
```

A host with several IPs appears in each of its groups. In JSON a `groups` array is added. The console prints the number of groups and the largest one.

### Diff mode

`--diff` keeps a baseline for every query in the cache directory. The first run only saves it; every later run prints what changed since the previous one to **stdout** (everything else goes to stderr):

```
Changes since previous run (2026-12-09T10:52:19+00:00):
New (1):
  + new.example.com (available)
Removed (1):
  - old.example.com (was available)
Changed (1):
  ~ api.example.com: not available -> available
```

If nothing changed, it prints `No changes since ...`. For a cron job that only mails you when something happens, filter on the output:

```sh
0 * * * * domp '%.example.com' -y -d 2>/dev/null | grep -v '^No changes'
```

`--diff-from FILE` compares with any earlier results file written in `json` or `txt` format. The grouped txt layout is understood too.

### Cache

The parsed crt.sh response is stored per query in the cache directory (`$XDG_CACHE_HOME/domp`, otherwise `~/.cache/domp`, `%LOCALAPPDATA%\domp` on Windows) and reused for `--cache-ttl` minutes. Diff baselines live in the `snapshots` folder next to it.

### Nmap file

With `--nmap`, a second file named `<output file>.nmap` is written next to the results, containing only available hosts, one per line. Scan them all with one command:

```
nmap -iL 06-12-2026_example.com.nmap
```

If no host is available, the file is not created.

## How it works

1. Parses arguments and prints the banner.
2. Asks `api.seeip.org` for your external IP and prints it. If the lookup fails it says so and still lets you decide.
3. Waits for your confirmation (unless `--yes`).
4. Requests `https://crt.sh/json?q=<query>`. On any failure it retries every 15 seconds, indefinitely.
5. Extracts hostnames from the `name_value` field of every certificate entry. Wildcard prefixes (`*.`) are stripped, names are lowercased and de-duplicated, and e-mail addresses found in certificates are skipped.
   Before that, a fresh cached response (see `--cache-ttl`) is used instead of the request.
6. Resolves each host's IP addresses. A host that does not resolve is marked `not available` without any HTTP request.
7. Probes each host with an HTTP `HEAD` request, first over `https`, then over `http`, up to `--count` times, honouring `--rate`. At most `--concurrency` hosts are in flight at once.
8. Sorts the results (available first), writes the file (and the `.nmap` file with `--nmap`), prints `Result: X out of Y are available.`, and shows the diff if requested.

### What "available" means

A host is `available` if it returned **any** HTTP response over HTTPS or HTTP, including 3xx, 4xx and 5xx. It is `not available` only if every attempt failed at the connection level (DNS failure, refused connection, TLS error or timeout).

This is not an ICMP ping. Redirects are not followed, so a `301` counts as a live host. Hosts that listen only on non-standard ports, or that answer neither on 80 nor 443, will show as `not available`.

## Notes and limitations

- The retry loop never gives up. If crt.sh stays down, `domp` keeps waiting; stop it with `Ctrl+C`.
- crt.sh can be slow on large queries. The request to crt.sh has a fixed 60 second timeout, independent of `--timeout`.
- A very high `--concurrency` can hit your system's open-file limit (`ulimit -n`) or your network's limits.
- With `--proxy` (or `HTTP_PROXY` / `HTTPS_PROXY` / `ALL_PROXY` set in the environment) local DNS resolution is skipped so lookups do not leak around the proxy. In that case IPs are not collected and `--group-by-ip` has nothing to group. Use `socks5h://` to resolve names on the proxy side.
- `--rate` limits HTTP requests only, not DNS lookups.
- The external IP lookup sends one request to a third-party service on every run.
- Without a terminal on stdin and without `--yes`, `domp` treats the missing answer as "no" and exits.

## Responsible use

Hostnames come from public certificate transparency logs, and probing sends one lightweight `HEAD` request per attempt to each listed host. Even so, only scan domains you own or are explicitly authorized to test, and keep concurrency reasonable.

## Project layout

```
.
├── Cargo.toml
└── src
    ├── main.rs     entry point and the overall flow
    ├── cli.rs      command-line arguments
    ├── crtsh.rs    crt.sh requests, retries and cache
    ├── probe.rs    DNS and HTTP probing, rate limiter, HTTP client
    ├── ui.rs       banner, status lines, progress bar, confirmation
    ├── output.rs   output paths, txt/json/csv, grouping, nmap file
    ├── diff.rs     comparison with a previous run
    └── cache.rs    cache directory and JSON files
```

Main dependencies: `tokio` (async runtime), `reqwest` (HTTP), `clap` (CLI), `serde` / `serde_json` (JSON), `indicatif` (progress output), `anyhow` (errors), `chrono` (date in the default file name).
