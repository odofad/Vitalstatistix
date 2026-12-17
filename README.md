# Vitalstatistix

Simple, exception-only homelab server monitor. Stix for short.

Each server (and the hub) drops a plain text vitals file into a folder on the WireGuard hub every 10 minutes. The client scps that folder and shows only what is broken, stale, or offline. Healthy servers stay quiet in the problems list but remain visible in the Servers pane.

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

Main dashboard:

- Left: current problems only (offline, stale, drive/ZFS warnings, failed units, suspicious activity, SMART, prolonged high CPU/GPU/memory).
- Right: Servers inventory of every server that has a file (fresh → stale → offline), with hostname, last-known IPs, state + last seen, uptime, last login (stix/vitals filtered), and update status. Separated by full-width `=` lines. ↑↓ selects a server; `p` pings its primary IP.
- Hub status block always visible.
- Detail (`d` / Enter) and full log (`L`) screens.

No separate IP submenu — the right pane is the inventory.

## Pieces

- **Hub**: owns `/var/server-status`, has a single `vitals` user that owns the directory. Writes its own file locally.
- **Servers**: run `collect_vitals.sh` from cron. Push via scp as the `vitals` user (one shared account, SSH keys).
- **Client**: `stix` (Rust + ratatui). One scp of the folder, then the TUI.

Keys follow the magvault convention (Esc back, q quit only on main, arrows to move, Tab to switch panes, Enter/d detail, p ping selected server, L log, r refresh, ? help).

## Install and update

Ubuntu fleet. Packaged as a .deb. `apt install` / `apt upgrade` rolls out the collector, the client, and any new features. Postinst handles the `vitals` user, the status directory, and the cron job.

## Status

Planning. Collector, client, and deb packaging still to be written.

See `docs/PLAN.md` for the full design. Mockups in `docs/mockups/stix.md`.

## License

Apache License 2.0. See LICENSE.
