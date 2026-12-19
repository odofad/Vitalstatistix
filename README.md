# Vitalstatistix

Simple, exception-only server monitor. Stix for short.

Every server (node), the hub included, drops a plain-text vitals file on a hub over WireGuard every 10 minutes. The `stix` client copies that folder and shows only what is broken, stale or offline. Healthy servers stay out of the problems list but are always visible in the Servers pane.

File presence is discovery. No host list, no database, no agents: SSH keys, cron and scp.

## How it works

```
nodes (cron, as root) --scp as vitals--> hub:/var/server-status/files/*.vitals
                                                    |
                                     stix client <--scp -p as vitals
```

- Each vitals file carries the current values plus the last 12 samples, so the hub stays a plain folder and a client is right the moment it starts.
- The hub's `vitals` account is limited to SFTP: a key can copy files but never get a shell.
- State comes from the file's age on the hub: under 15 min fresh, 15–35 min stale, over 35 min offline.
- High CPU, memory or GPU is a problem only when it lasts three drops in a row (about 30 minutes).

## The dashboard

- **Problems** (left): current problems only. Offline, stale, ZFS, SMART, failed units, failed logins, fail2ban bans, prolonged high CPU/memory/GPU, unreadable files. Each appearance and resolution is logged.
- **Servers** (right): every server with a file, fresh → stale → offline, with IPs (WireGuard first), last seen, uptime, last login and update status. ↑↓ selects; `p` pings it.
- **Hub block**: hub reachable or not, and when the folder was last fetched.
- Detail view (`d` / Enter) and the full log (`L`, with clear and export).

Keys follow Magvault's: Esc back, q quit (main screen only), ↑↓ move, Tab / ←→ switch panes, Enter / d detail, p ping, r refresh, L log, F1 or ? help (and `a` there for About). The help text is `share/help.txt`; `stix about` prints the version, licence and third-party software.

`stix status` prints the current problems and exits non-zero if there are any.

## Install

Ubuntu 26.04 (resolute) only. One package for every role, published to `ppa:odofad/stable`.

```bash
sudo add-apt-repository ppa:odofad/stable
sudo apt update
sudo apt install stix
```

Then run the matching setup command on each machine:

| Command | Run on | Does |
|---------|--------|------|
| `sudo stix setup hub` | hub | creates `vitals` user, `/var/server-status`, SFTP lock-down (chroot, root-owned key list) |
| `sudo stix setup node` | each node | registers key with hub, sets cron |
| `sudo stix hub forget <name>` | hub | removes a retired server's file and key |
| `stix setup client` | each client | configures pull from hub |

Passwords are only ever typed into `ssh` and `sudo` prompts, never into stix.

Until the package is published, install from git with `scripts/install-from-git.sh`.

## Status

Phases 1–5 done: collector, hub lock-down, setup commands from git (with a 24-hour soak), `stix status`, and the dashboard (`stix`, F1 for help). App health is tested, and the fixes from an independent security audit have passed on the testbed. The package (phase 6) is still to come; until then, install from git with `scripts/install-from-git.sh`.

See `docs/PLAN.md` for the full design. Mockups in `docs/mockups/stix.md`. How other programs report their health to stix: `docs/app-health.md`.

## License

Apache License 2.0. See LICENSE.

Copyright 2026 Painted Dog TV (Pty) Ltd
