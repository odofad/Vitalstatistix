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

Ubuntu 26.04 (resolute) only. One package for every role.

**For now, from git** (the package comes once the code is settled):

```bash
sudo NEEDRESTART_MODE=l apt-get install -y git cargo rustc
git clone https://github.com/odofad/Vitalstatistix.git && cd Vitalstatistix
bash scripts/install-from-git.sh      # as your normal user; uses sudo to install
```

This installs `/usr/bin/stix`, the collector, its cron job and an empty `/etc/default/stix`, the same paths the package will use. Run it again after `git pull` to upgrade.

**Later, from the PPA:**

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

`setup hub` prints the hub's host key fingerprint. `setup node` and `setup client` ask for the hub's address, show the hub's fingerprint for you to confirm, and register their key over SSH as an admin user on the hub. Passwords are typed only into `ssh` and `sudo` prompts; stix never sees or stores them. Every setup command is safe to run again; `stix --help` lists the options.

Once installed from the PPA, updates arrive with `sudo apt update && sudo apt upgrade`.

## Status

Building. Phases 1 and 2 of 6 are done: the collector, the vitals file format and the locked-down hub account passed their tests on 26.04 (`docs/tests/`). Phase 3, the setup commands built from git, is written and waiting for its tests. The dashboard (phases 4–5) and the package (phase 6) are not written yet.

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
