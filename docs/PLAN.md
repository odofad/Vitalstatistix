# Vitalstatistix — Plan

Status: design locked. Collector critical bugs fixed.

## Goal

A minimal, exception-only monitor for a WireGuard homelab. Show only what is broken. Stay quiet otherwise. Use only ordinary OS tools and SSH keys. Keep it as simple as possible.

## Architecture

- Every server (including the hub) runs a collector every 10 minutes.
- Collector writes a plain-text `.vitals` file and scps it into `/var/server-status/` on the hub.
- Hub writes its own file locally into the same directory.
- Single shared `vitals` user on the hub. All servers push as that user; it owns the directory and every file, so overwrite is always possible.
- Client scps the whole directory. Presence of a file = that server exists. No host list, no database.
- Client is a ratatui TUI (`stix`).

Fresh / stale / offline (based on file age):

- ≤ ~12 minutes → fresh
- 2–3 missed drops → stale
- > 3 missed drops → offline

## What the collector records

## Vitals file format

Plain `key=value` text, one field per line. Written to a temp file then renamed.
File name: `{hostname}.vitals`.

```text
hostname=dl385
timestamp=2026-12-17T15:30:00Z
load=0.42
nproc=4
cpu_pct=11
mem_used_pct=38
root_pct=61
uptime=14d 3h
ips=10.8.0.12 192.168.1.50
zfs=healthy
failed_units=none
last_login=odofad 2026-12-17 14:22
failed_logins=0
sudo_recent=none
last_upgrade=2026-12-14T08:00:00Z
updates_available=no
gpu_util=not_present
fail2ban=not_present
smart=healthy
```

Rules:
- One `key=value` per line. No quoting.
- Values never contain `=` or raw newlines (newlines collapsed to space).
- Multi-value fields (`ips`, `failed_units`) are space-separated.
- `sudo_recent` uses `|` as a record separator when there are multiple entries.
- Optional tools that are absent produce `not_present` or `none`.
- Client treats every `*.vitals` file in the scp’d folder as one server.

## History in the vitals file

Each drop also carries the previous 12 samples so the client can average load and see recent state without any extra files or hub logic.

After the current keys:

```text
history_count=12

history_1_timestamp=2026-12-17T17:20:00Z
history_1_load=0.38
history_1_cpu_pct=9
history_1_mem_used_pct=37
history_1_root_pct=61
history_1_zfs=healthy
history_1_failed_units=none
history_1_failed_logins=0
history_1_gpu_util=not_present
history_1_smart=healthy

... up to history_12_* ...
```

- Newest history is `history_1`, oldest is `history_12`.
- Collector keeps a small local ring, shifts it, and writes the new file.
- Client vacuums the whole file and builds averages / trends / downtime from the history block.
- First 12 drops after install simply have a shorter history.



Fast checks (every 10 min), using only standard tools:

- Hostname, timestamp
- Load, memory, root disk %
- ZFS: healthy or not (`zpool status -x` — quick)
- Failed systemd units
- Last logins (most recent non-stix login) and recent failed logins
- Recent sudo activity (journal snippet, for a quick breach glance)
- Last-known IPv4 addresses
- Uptime
- Last apt upgrade time and whether updates are available
- CPU load / % (for prolonged-high detection)
- Memory used % (for prolonged-high detection)
- GPU utilisation if a tool is present (`rocm-smi` or `nvidia-smi`; skip silently otherwise)
- Failed-login count in the recent window (for threshold)
- fail2ban status if installed (`fail2ban-client status` — banned IPs / recent bans; skip if not present)

Logins from the stix / vitals user (or the collector’s own SSH sessions) are filtered out so the “last login” shown is a real person or other service, not the monitor itself.

Slow checks (once a day):

- SMART summary (`smartctl` — drives fail over months, not minutes). Simple healthy / warning flag only. Needs root; skipped or marked unknown if not available.

No MDADM.

## Dashboard behaviour

Header row across the top:

- Top-left small box: current date and time
- Center (between the time box and the right pane): program name and version (Vitalstatistix / stix x.y.z)

Hub status block (always visible, small):

- Reachable or not
- Hub’s own file age / state (fresh/stale/offline)
- Any problems from the hub itself

Below the header:

- Left of the right pane, under the time/center boxes: scrollable log / failure list (Problems). Shows current problems only (offline, stale, drive warnings, failed units, suspicious activity, SMART warnings, prolonged high CPU/GPU/memory). An error disappears from this list as soon as it is resolved. Every appearance and resolution is appended to a local log file with timestamps so the history is kept.

Suspicious activity thresholds:

- ≥5 failed logins in the recent window (last 10–60 min) → flag
- fail2ban present and reporting banned IPs or recent bans → show in the list (or detail)

Prolonged high resource use (client-side, over successive reports):

- CPU: load > 2× cores or >80 % for 3 consecutive drops (~30 min)
- Memory: used >90 % for 3 consecutive drops
- GPU: utilisation >80 % for 3 consecutive drops (only if the tool reported a value)

A single spike does not appear. When it falls back under the threshold the entry is removed and the resolution is logged.

Right pane — scrollable inventory of every server that has a file (Servers pane). Sorted fresh → stale → offline (freshest first within each group). This is the permanent inventory; there is no separate IP submenu. Each server is separated by a line of `=` that spans the full width of the pane:

```
========================================
 dl385          fresh   2m ago
 10.8.0.12  192.168.1.50
 up 14d 3h   last login: odofad  2026-12-17 14:22
 updates: 2026-12-10   (red if pending)
========================================
```

Fields shown for every server:

- Hostname
- Last-known IPs
- State + last seen (timestamp and age)
- Uptime
- Last login (user + time, stix/vitals sessions filtered out)
- Last time updates were installed
- Turns red if updates are available

In the Servers pane, ↑↓ selects a server. Pressing `p` pings the selected server’s primary IP (first listed, usually the WireGuard address) using the system `ping` tool (short run, e.g. 4 packets). Results appear in a small overlay or status area (reachable / latency / packet loss). Esc dismisses the overlay.

Hub reachability is always shown in its own block (scp failure = hub unreachable; hub’s own file age still follows the normal rules).

Tab (or ←→) switches focus between the Problems log and the Servers inventory pane. Detail view (`d` / Enter) shows the full vitals for the selected server.

`L` opens the full log screen: the complete history from the log file (appearances and resolutions with dates). It has a Clear button (empties the on-disk log) and an Export button (writes a timestamped `.txt` into the home directory of the user running stix).

Visual reference: `docs/mockups/stix.md` (150x42 and 120x36 grids).

## Key scheme

Copied from magvault, with `p` added for ping:

| Key | Meaning |
|-----|---------|
| Esc | Back / close detail, log, or ping overlay |
| q | Quit (only on the main screen) |
| ↑↓ | Move in the focused list (selects server in Servers pane) |
| Tab / ←→ | Switch panes |
| Enter / d | Open detail |
| p | Ping selected server (Servers pane only; primary IP) |
| r | Refresh (re-scp) |
| L | Full log screen (clear / export) |
| ? / F1 | Help |

## Packaging and installs

One .deb for every role. After install, `stix setup` (or the first run) auto-configures:

It asks for:
- hub username + password
- server username + password (for the first node)

Then it:
- sets up the hub (vitals user, /var/server-status sticky + restricted key, PPA)
- sets up the client
- sets up the first server as a **node** (installs deb, adds PPA, copies key to hub, writes /etc/default/stix, drops cron)

Adding more later:
```
stix install node
```
Asks for that node’s username + password (and hub details if not already known), then does the same remote install.

Adding another client to an existing hub:
```
apt install stix
stix setup client
```
On the new machine. It asks for hub IP, username and password, copies its own key, and writes its config. Hub and nodes do not change. Multiple clients can pull at the same time.

```
Asks for that node’s username + password (and hub details if not already known), then does the same remote install.

“Node” is the name for a monitored server so it does not collide with setup commands.

Every machine ends up with the PPA so `apt upgrade` pulls updates.



- `stix setup hub` — on the hub. Creates the `vitals` user, `/var/server-status` (sticky), and a restricted authorized_keys skeleton.
- `stix setup server` — on a server. Asks for hub IP and SSH username (default `vitals`). Generates a key if needed, copies it, writes `/etc/default/stix`, drops the cron job.
- `stix setup client` — on the TUI machine. Asks for hub IP and username, copies the key, writes a small config so `stix` knows where to pull from.



From the client you can push the install to other servers over SSH:






The remote machine ends up with the PPA so future updates are just `apt upgrade` there too.




Fleet is Ubuntu. Install and update by .deb so a new feature rolls out with `apt upgrade`.


## Non-goals

- No host database or inventory.
- No custom protocol or agent.
- No reimplementation of things systemd, journalctl, zpool, or scp already do.
- No per-server users. One shared `vitals` account.
- No rsync. Transfers are scp only.
- No alerting beyond the TUI (for now).
- No MDADM.
- No separate IP submenu (inventory lives on the main dashboard Servers pane).

## Next

- Write the collector script. (initial version in scripts/collect_vitals.sh)
- Write the `stix` client.
- Package as a .deb (with postinst for user/dir/cron).
- Test on a couple of real boxes.
