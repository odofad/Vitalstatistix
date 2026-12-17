# Vitalstatistix

Simple, exception-only homelab server monitor. Stix for short.

Each server (and the hub) drops a plain text vitals file into a folder on the WireGuard hub every 10 minutes. The client scps that folder and shows only what is broken, stale, or offline. Healthy servers stay quiet.

File presence is discovery. No host list, no database, no agents. Just SSH keys, cron, and scp.

## How it works

```
servers (cron) --scp--> hub:/var/server-status/*.vitals
                                 ↑
                         client (scp + ratatui)
```

- Drop interval: 10 minutes.
- ≤ ~12 min old = fresh
- 2–3 missed drops = stale
- > 3 missed drops = offline

Main dashboard lists only problems (offline, stale, drive warnings, failed units, suspicious sudo/login activity). Hub reachability is always visible.

`i` opens the IP submenu: every server that has ever reported, its last-known IPs, and its fresh/stale/offline state.

## Pieces

- **Hub**: owns `/var/server-status`, has a single `vitals` user that owns the directory. Writes its own file locally.
- **Servers**: run `collect_vitals.sh` from cron. Push via scp as the `vitals` user (one shared account, SSH keys).
- **Client**: `stix` (Rust + ratatui). One scp of the folder, then the TUI.

Keys follow the magvault convention (Esc back, q quit only on main, arrows to move, Enter detail, r refresh, ? help).

## Install and update

Ubuntu fleet. Packaged as a .deb. `apt install` / `apt upgrade` rolls out the collector, the client, and any new features. Postinst handles the `vitals` user, the status directory, and the cron job.

## Status

Planning. Collector, client, and deb packaging still to be written.

See `docs/PLAN.md` for the full design.

## License

Apache License 2.0. See LICENSE.
