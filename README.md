# Vitalstatistix

Simple, exception-only server monitor. Stix for short.

Every server, the hub included, drops a plain-text vitals file on a hub over WireGuard every 10 minutes. The `stix` client copies that folder and shows only what is broken, stale or offline. Healthy servers stay out of the problems list but are always visible in the Servers pane.

File presence is discovery. No host list, no database, no agents: SSH keys, cron and scp.

## How it works

```
nodes (cron, as root) --scp as vitals--> hub:/var/server-status/*.vitals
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

Keys follow Magvault's: Esc back, q quit (main screen only), ↑↓ move, Tab / ←→ switch panes, Enter / d detail, p ping, r refresh, L log, ? help.

`stix status` prints the current problems and exits non-zero if there are any.

## Install

Ubuntu 26.04 (resolute) only. One package for every role, from the PPA:

```bash
sudo add-apt-repository ppa:odofad/stable
sudo apt update
sudo apt install stix
```

Then, on each machine:

| Machine | Command |
| --- | --- |
| Hub (once) | `sudo stix setup hub` |
| Each server | `sudo stix setup node` |
| Each client | `stix setup client` |

`setup node` and `setup client` ask for the hub's address and an admin user on it, then register their key over SSH. Passwords are typed only into `ssh` and `sudo` prompts; stix never sees or stores them.

Updates arrive with `sudo apt update && sudo apt upgrade`.

## Status

Building. Phases 1 and 2 of 6 are done: the collector, the vitals file format and the locked-down hub account passed their tests on 26.04 (`docs/tests/`). Phase 3, the package and the setup commands, is next. The client and the package are not written yet, so the install steps above describe the planned release.

## Documentation

- `docs/PLAN.md`: the build plan, file format, rules and phases
- `docs/coding-rulebook.md`: coding rules, laid out like Magvault's
- `docs/mockups/stix.md`: TUI mockups
- `docs/test-plan.md`: what each phase gate tests
- `docs/test-bot.md`: step-by-step instructions for the test bot
- `docs/technical-review.md`: the review behind the plan

Built with Rust (edition 2021, minimum version 1.89) and ratatui 0.30.

## License

Apache License 2.0. See LICENSE.
