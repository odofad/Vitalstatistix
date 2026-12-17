# Vitalstatistix — Plan

Status: design locked, implementation not started.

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

Using only standard tools (`hostname`, `ip`, `uptime`, `free`, `df`, `zpool status -x`, `systemctl --failed`, `last`/`lastb`, `journalctl`):

- Hostname, timestamp
- Load, memory, root disk %
- ZFS: healthy or not (no further detail)
- Failed systemd units
- Last logins and recent failed logins
- Recent sudo activity (journal snippet, for a quick breach glance)
- Last-known IPv4 addresses

## Dashboard behaviour

Main screen shows only problems:

- Offline servers
- Stale servers
- Drive warnings (ZFS unhealthy, root ≥90%, MDADM degraded)
- Failed units
- Suspicious sudo / failed-login noise

Hub reachability is always shown at the top (scp failure = hub unreachable; hub’s own file age still follows the normal rules).

`i` opens the IP submenu: every server that has a file, its last-known IPs, and its fresh/stale/offline state.

Detail view (`d` / Enter) shows the full vitals for the selected row.

## Key scheme

Copied from magvault:

| Key | Meaning |
|-----|---------|
| Esc | Back / return to main |
| q | Quit (only on the main screen) |
| ↑↓ | Move in a list |
| Enter / d | Open detail |
| r | Refresh (re-scp) |
| i | IP submenu |
| ? / F1 | Help |

## Installs

Three pieces, all ordinary bash + OS tools:

1. **Hub install** — create `/var/server-status`, create the single `vitals` user, set ownership so that user can always overwrite files, optionally install the collector so the hub reports itself.
2. **Server install** — drop `collect_vitals.sh`, install the 10-minute cron job, ensure an SSH key exists, `ssh-copy-id` to the hub’s `vitals` user, do a test scp drop.
3. **Client** — the `stix` binary. Config is hub host / user / path (file or env). First run scps the folder and shows the dashboard.

## Non-goals

- No host database or inventory.
- No custom protocol or agent.
- No reimplementation of things systemd, journalctl, zpool, or scp already do.
- No per-server users. One shared `vitals` account.
- No rsync. Transfers are scp only.
- No alerting beyond the TUI (for now).
- No SMART checks by default (needs root and is machine-specific).

## Next

- Write the collector script.
- Write the three install scripts.
- Write the `stix` client.
- Test on a couple of real boxes.
