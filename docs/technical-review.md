# Vitalstatistix technical review

Reviewed 2026-12-17 against commit `484bc64`.

## Summary

Vitalstatistix (“stix”) is a planned exception-only homelab monitor. The design is sound and refreshingly small, but the only code so far, `scripts/collect_vitals.sh`, has several bugs that would make broken servers look healthy or make healthy servers look offline.

- **Repository state** (commit `484bc64`): 6 files, 923 lines. One 170-line bash collector, a plan, a coding rulebook, TUI mockups, README and LICENSE (Apache 2.0). The Rust `stix` client and the .deb packaging do not exist yet.
- **Verdict:** fix the collector before writing the client. Four bugs are critical: ZFS can never report unhealthy, the SMART check is inverted, `set -e` kills the whole report when an optional tool fails, and the hub never writes its own file.
- **Biggest design gap:** “prolonged high CPU for 3 drops” and the appeared/resolved log need history, but the hub keeps only the latest file per server.
- **Biggest security gap:** one shared `vitals` account lets any server overwrite or delete every other server’s report.

Findings come from reading every file and testing the suspect shell constructs in isolation. The collector itself was not run end to end against real servers.

## Architecture

The system is three roles joined by scp over WireGuard: servers push a text file, the hub stores the latest copy, and the client pulls the folder and decides what is broken.

```
servers (cron, every 10 min)          hub (WireGuard)                     stix client (planned)
collect_vitals.sh            --scp-->  /var/server-status/*.vitals  <--scp--  scp whole folder
writes {hostname}.vitals     push      latest file per host only      pull   file age sets state
scp as shared vitals user              owned by shared vitals user           problems + history log
                                       own vitals written locally            Rust + ratatui TUI
```

The hub runs no logic. File presence is discovery: any `*.vitals` file in the folder is a server. All health judgement (state, thresholds, the problem list and its history) is planned for the client.

### Vitals file contract

Plain `key=value`, one per line, written to a temp file then renamed, named `{hostname}.vitals`. The contract says values never contain `=` or raw newlines.

| Key | Source in the collector | Planned use |
| --- | --- | --- |
| hostname, timestamp | `hostname -s`, `date -u` | identity, age |
| load, nproc, cpu\_pct | `/proc/loadavg`, `nproc` | prolonged-high CPU |
| mem\_used\_pct | `/proc/meminfo` (MemAvailable) | prolonged-high memory |
| root\_pct | `df -P /` | shown in detail |
| uptime | `uptime -p` | Servers pane |
| ips | `ip -4 -o addr` | Servers pane, ping target |
| zfs | `zpool status -x` | ZFS problem |
| failed\_units | `systemctl --failed` | UNIT problem |
| last\_login | `last -n 20 -w` | Servers pane |
| failed\_logins | `journalctl -u ssh`, last 60 min | LOGINS problem (≥ 5) |
| sudo\_recent | `journalctl -t sudo -n 5` | detail view |
| last\_upgrade, updates\_available | apt stamp file, `apt list --upgradable` | red when updates pending |
| gpu\_util | `rocm-smi` or `nvidia-smi` | prolonged-high GPU |
| fail2ban | `fail2ban-client status` | FAIL2BAN problem |
| smart | `smartctl -H`, once a day | SMART problem |

### State rules

Drops are every 10 minutes. A file up to about 12 minutes old is fresh, 2–3 missed drops is stale, and more than 3 missed drops is offline. Prolonged-high alerts need 3 consecutive drops over threshold: CPU load above 2× cores or above 80 %, memory above 90 %, GPU above 80 %.

## Collector script

`collect_vitals.sh` runs in five stages under `set -euo pipefail`. It needs only stock Ubuntu tools, and the optional probes (ZFS, GPU, fail2ban, SMART) are meant to fall back to `not_present`.

1. **Config from environment:** `STIX_HUB_HOST` (empty means local only), `STIX_HUB_USER` (default `vitals`), `STIX_HUB_DIR` (default `/var/server-status`), `STIX_HOSTNAME`, `STIX_SMART_FORCE`.
2. **Gather:** one probe per key (see the contract table). Multi-value results are flattened with `tr '\n' ' '`; `sudo_recent` uses `|` between records.
3. **SMART gate:** runs `smartctl` only when `/var/tmp/stix-smart-stamp` is missing or old, then touches the stamp. On skipped runs it reports `healthy`.
4. **Write:** every key goes through `kv()`, which only collapses newlines, into `mktemp /tmp/vitals.XXXXXX`, then `mv` to `/tmp/{host}.vitals`.
5. **Deliver:** if `STIX_HUB_HOST` is empty it prints a note to stderr and exits 0. Otherwise it runs `scp -q -o StrictHostKeyChecking=accept-new -o BatchMode=yes` to `{user}@{hub}:{dir}/{host}.vitals` and removes the local copy.

shellcheck reports two warnings (SC2337, `grep -q` exit status racing under pipefail, lines 89 and 119). The larger problems are logic errors it cannot see; they are listed under Collector bugs.

## Client and packaging (planned)

Neither exists yet; this is the design from `docs/PLAN.md`, `docs/coding-rulebook.md` and `docs/mockups/stix.md`.

**stix client.** Rust with ratatui and crossterm, standard-library errors only, four flat modules: `main.rs`, `error.rs`, `status.rs` (parsing, age rules, problem detection, unit-tested), `tui.rs`. It shells out to `scp` to fetch the folder, then draws:

- a header with time, name and version, and an always-visible hub block (reachable, hub file age, hub problems);
- a left Problems list, current problems only, each appearance and resolution appended to a local log file;
- a right Servers pane sorted fresh, stale, offline, with IPs, uptime, last login and update status; `p` pings the first listed IP;
- detail view (`d` / Enter) and full log screen (`L`) with Clear and Export.

Keys follow an earlier TUI project's scheme: Esc back, q quit on main only, Tab or arrows to switch panes, r refresh, ? help. Mockups are drawn at 150×42 and 120×36.

**Packaging.** One .deb for every role. Postinst is meant to create the `vitals` user and `/var/server-status` on the hub and drop the cron job on servers; the operator runs `ssh-copy-id` once per server. Updates ship by `apt upgrade`.

## Collector bugs

Twenty problems in `scripts/collect_vitals.sh`; the four critical ones each make the monitor report the wrong state for a server. Rows marked *verified* were reproduced with a small shell test; the rest come from reading the code against tool behaviour.

| # | Severity | Problem | Effect | Fix |
| --- | --- | --- | --- | --- |
| 1 | Critical | ZFS check tests the exit code of `zpool status -x`, which is 0 even when a pool is degraded | `zfs=healthy` always; a failing pool never shows | Compare the output to `all pools are healthy` |
| 2 | Critical | SMART loop: the `while` exit status is the last drive’s `grep` only; zero drives gives `warning` (*verified*); without root `smartctl -H` fails and reads as healthy; skipped days print `healthy` regardless | False warnings, missed failures, a failed drive hidden on the days the check is skipped | Track a flag across all drives, save the last result next to the stamp, report `unknown` without root |
| 3 | Critical | `set -euo pipefail`: a failing command inside `$(...)` aborts the script. `fail2ban-client status` as non-root exits 255 (*verified* pattern); same for `systemctl` or `last` failing | No file is sent, so the server shows OFFLINE for an optional-tool error | Give every probe a fallback (`\|\| echo unknown`) or drop `-e` for the gather stage |
| 4 | Critical | With `STIX_HUB_HOST` empty the file stays in `/tmp`; nothing writes into `/var/server-status` | The hub’s own file never appears, so the hub block always shows offline | Add a local mode that moves the file into `HUB_DIR` |
| 5 | High | Temp-then-rename happens in `/tmp`, but `scp` writes straight to the final name on the hub | The client can fetch a half-written file | Client rejects files missing required keys and keeps the last good copy |
| 6 | High | Values break the contract: `fail2ban=present banned_jails=3` and `sudo_recent` (`COMMAND=...`) contain `=`; `kv()` strips only newlines despite its comment about quoting | Naive parsers mis-split; `\|` or control characters can also leak through | Sanitise in `kv()`; the client splits on the first `=` only |
| 7 | High | fail2ban reads `Number of jail` (jail count), not banned IPs, and needs root | FAIL2BAN problem reports the wrong number, or blank | Sum `Currently banned` per jail |
| 8 | High | Run-as user is undefined. `smartctl` and `fail2ban-client` need root; `journalctl` needs `adm` or `systemd-journal` | Unprivileged: silent healthy and 0 counts. Root: root’s SSH key opens the hub | Dedicated user plus narrow sudoers entries |
| 9 | Medium | No `ConnectTimeout`, no `flock`, no `timeout` | Hub outage stacks up cron runs every 10 min | `-o ConnectTimeout=10`, `flock -n`, `timeout 60` |
| 10 | Medium | `LC_ALL=C` is set but not exported (*verified*) | Child tools (`last`, `uptime`, `date`) still use the user’s locale | `export LC_ALL=C` |
| 11 | Medium | `cpu_pct` is load ÷ cores × 100, not CPU use; includes I/O wait and can pass 100 | False CPU alerts on ZFS or NFS hosts; duplicates the load rule | Rename to `load_pct` or sample `/proc/stat` |
| 12 | Medium | `last_upgrade` reads `update-success-stamp`, the last `apt update`, not the last upgrade; a missing stamp prints 1970-01-01 because `date -d @0` succeeds | “Updates installed” date is wrong | Read `/var/log/apt/history.log`; treat 0 as `unknown` |
| 13 | Medium | `last_login` prints `user Dec 17 14:22` (no year, not the ISO form in the plan); fields shift for console logins; the filter regex matches anywhere in the line | Wrong or garbled login; a host or user containing “stix” is hidden | `last --time-format iso`, filter on the user field exactly |
| 14 | Medium | Failed logins match only `Failed password`, use a 60-min window | Misses `Invalid user` and key failures; mockup says 30 min | Match more patterns; pick one window and document it |
| 15 | Medium | `ips` lists every IPv4 in interface order, including Docker bridges | `p` pings the first IP, usually the LAN address, not WireGuard as the plan assumes | Put the `wg*` address first, skip bridges |
| 16 | Low | `find -mtime +1` matches files 2+ days old | SMART runs every two days, not daily | `-mmin +1440` |
| 17 | Low | `uptime -p` gives `2 weeks, 3 days, 4 hours` | Doesn’t match the `14d 3h` in the plan and mockups | Compute from `/proc/uptime` |
| 18 | Low | No `trap` for the temp file; the local-only path writes to stderr | Stale files in `/tmp`; on the hub, cron emails every 10 min | `trap` cleanup; stay silent in local mode |
| 19 | Low | `smartctl --scan` drops the `-d` type and `head -5` caps at five drives | Some NVMe/SAT drives or drive six onwards are never checked | Pass the full scan line; no cap |
| 20 | Low | `apt list` has an unstable CLI; `nvidia-smi` reads GPU 0 only | Possible breakage after upgrades; multi-GPU hosts under-report | `/usr/lib/update-notifier/apt-check`; take the max across GPUs |

## Design and security issues

Ten problems sit in the design itself, so they will reach the client unless the plan changes first. The most serious is that features needing history have nowhere to keep it.

| # | Severity | Problem | Effect | Fix |
| --- | --- | --- | --- | --- |
| D1 | Critical | “3 consecutive drops” alerts and the appeared/resolved log need history, but the hub keeps only the latest file and the client only refreshes on `r` | Prolonged-high CPU, memory and GPU can’t be detected; “since” times reflect when you opened stix | Client polls every 10 min while open and keeps per-host samples on disk, or the collector sends the last 3 samples |
| D2 | High | One shared `vitals` account for all servers (and likely the client) | A compromised server can overwrite or delete every report, e.g. mark a broken host healthy; the key may also give a shell on the hub | `restrict` keys, `ForceCommand internal-sftp` with a chroot; ideally a per-host key or subdirectory |
| D3 | High | Which age counts is unstated. A client `scp` without `-p` stamps every file “now”; the `timestamp` field depends on each server’s clock | Everything looks fresh, or skewed clocks look stale | `scp -p` and use hub mtime; flag clock skew against `timestamp` |
| D4 | High | File contents go straight into a terminal UI: hostnames, unit names, sudo lines, file names | Escape sequences from a hostile file can repaint or spoof the TUI | Strip control characters; validate hostnames and file names |
| D5 | Medium | The hub is a single point, and alerting is out of scope | Hub down means every server reads offline; nothing is noticed until someone opens stix | Accept for v1, or add one hub-side cron that pushes criticals to email or ntfy |
| D6 | Medium | Discovery by file presence | Retired or renamed hosts stay offline forever; two hosts with the same short name overwrite each other silently | A “forget server” action; add `machine_id` and flag collisions |
| D7 | Medium | State thresholds leave a gap: fresh up to \~12 min, stale at 2–3 missed drops (20–30 min) | A file 12–20 min old has no state; mockups say offline at 3 drops, the plan says more than 3 | Define in minutes, e.g. fresh < 15, stale 15–35, offline > 35 |
| D8 | Medium | `sudo_recent` copies raw sudo command lines to the hub | Secrets passed on a command line become readable by every server’s key | Send user, time and count only |
| D9 | Medium | One .deb for every role; no config file; role detection undefined | Cron can’t see `STIX_HUB_HOST`, so every server stays local-only after install | `/etc/default/stix` sourced by the script; split packages or a debconf role question |
| D10 | Low | `StrictHostKeyChecking=accept-new` trusts the hub on first contact | A spoofed hub at install time is accepted | Ship the hub’s host key in the package config |

## Documentation inconsistencies

The docs disagree with each other and with the script in ten places, mostly left over from removing the IP submenu.

- **Rulebook §13 is out of date.** It still lists `i — IP submenu` and “one main screen and one submenu”. It also omits `p`, `L` and Tab, which README and PLAN now define.
- **Status disagrees.** PLAN says “design locked, collector script started”; README says the collector is still to be written.
- **PLAN structure.** The heading “What the collector records” is empty: the file-format section was inserted under it, pushing the check list below.
- **“Inventory” contradiction.** The non-goals say “no host database or inventory”, while the Servers pane is described as “the permanent inventory”.
- **Example file doesn’t match the script.** PLAN shows `uptime=14d 3h` and `last_login=<user> 2026-12-17 14:22`; the script produces `2 weeks, 3 days...` and `<user> Dec 17 14:22`.
- **Detail mockup shows data nobody collects.** “Recent failed logins” lists source IPs, users and counts; the collector sends only a total.
- **Failed-login window.** Mockups say last 30 min, the plan 10–60 min, the script 60 min.
- **Offline threshold.** Mockup log reads “offline, no vitals for 3 drops”; PLAN says more than 3.
- **Status line.** The rulebook asks for “last scp time” at the top; no mockup shows it.
- **Mockup drawing errors.** The 150-column Problems row for `backup02` runs over the right border; the 120-column log footer text is cut off.

The git history also carries duplicate commits (four identical “remove temporary mockups” commits and paired doc/mockup commits). Harmless, but squashing before the first release would tidy it.

## Recommended order of work

Fix the collector and settle the contract before any Rust is written, because the client’s parser and tests are built on that contract.

1. **Fix collector criticals** #1–#4 and decide the run-as user (#8). Without these the monitor gives wrong answers.
2. **Freeze the vitals contract.** Sanitise in `kv()`, add `schema=1` and `machine_id`, settle formats for uptime, login time and failed-login window. Keep a folder of sample `.vitals` files, good and malformed, as parser test fixtures.
3. **Lock down the hub account.** `restrict` keys plus `internal-sftp` in a chroot so a server can only drop files.
4. **Decide where history lives** (D1). Simplest: stix polls every 10 min while open and keeps a small per-host sample file beside its log.
5. **Define timing in minutes** (D7) and use hub mtime fetched with `scp -p` (D3).
6. **Make the collector cron-safe:** `/etc/default/stix` config, `flock`, `timeout`, `ConnectTimeout`.
7. **Package**, then test on two real boxes as PLAN already lists.
8. **Tidy the docs** listed above, and add CI running shellcheck and a few bats tests for the collector.

Source reviewed: this repository at commit `484bc64`.
