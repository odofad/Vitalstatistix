# Vitalstatistix

A simple, exception-only server monitor. Stix for short.

Every server sends a small plain-text vitals file to one hub every 10 minutes. The `stix`
dashboard fetches those files and shows only what needs attention: a healthy server stays
out of the Problems list, but every server is always listed in the Servers pane.

No database, no agents, no list of servers to keep: SSH keys, cron and scp. A server appears
when it sends its first file.

Ubuntu 26.04 (resolute). Terminal first (ratatui). Open source, Apache 2.0.

## How it works

```text
servers (cron, as root) --scp as vitals--> hub:/var/server-status/files/*.vitals
                                                         |
                                   stix (your laptop) <--sftp as vitals
```

- Each file carries the current values and the last 12 samples, so the hub is a plain
  folder and a client is right the moment it starts.
- A server is fresh (reported in the last 15 minutes), stale (15 to 35) or offline (over 35).
- It reports problems such as failed services, full disks, ZFS and SMART trouble, failed
  logins, a wrong clock, and load, memory or GPU busy for 20 minutes. Other programs can
  report their own problems through a health file (`docs/app-health.md`).
- List the servers you expect in the client's config, if you like, and stix also tells you
  when one of them has no file on the hub (see the help, "Troubleshooting").
- The hub's `vitals` account can only copy files in one folder: no shell, no forwarding, and
  it can't change its own keys. Desktops report to an account of their own, `vitals-desktops`,
  so a desktop's key opens nothing of the servers'. stix never handles a password.

## Install

```bash
sudo add-apt-repository ppa:odofad/stable
sudo apt install stix
```

One package for every role. Then set the machines up, hub first:

| On | Run | Does |
| --- | --- | --- |
| the hub, once | `sudo stix setup hub` | creates the locked-down accounts for servers and desktops, and prints the hub's fingerprint |
| each server | `sudo stix setup node --hub ADDR` | confirms the hub's fingerprint, makes a key, registers it on the hub |
| each desktop to watch | `sudo stix setup desktop --hub ADDR` | the same, for the desktops' side of the hub |
| each machine you watch from | `stix setup client --hub ADDR` | the same steps, for your user, then a test fetch |
| the hub, later | `sudo stix hub forget NAME` | retires a server or a desktop: its file and key go |

Then run `stix`. Press F1 for the full guide: every screen, every problem and what to do
about it, everyday tasks, and troubleshooting.

To build from source instead (developers, or before the package reaches you):
`bash scripts/install-from-git.sh` in a checkout, as your normal user (needs `cargo`).

## Using it

- `stix` — the dashboard: hub, Problems, Servers, details (Enter), the problem log (l),
  ping (p), help (F1), About (`a` in help). At least 120 x 36.
- `stix status` — the same answer as text. Exit 0: no problems; 1: problems; 3: could not
  check. Handy for cron mail (see the help, "Everyday tasks").
- `stix web [SERVER]` — the web pages that the servers report, with their addresses.
- `stix about` — version, licence and third-party software.

Keys follow Magvault's: Esc back, q quit, ↑↓ move, Tab switch panes, F1 help.

## Documentation

Installed with the package, in `/usr/share/doc/stix/`:

- `help.txt` — the operations guide (the same text as F1 in the dashboard)
- `CHANGELOG.md` — what is in each release
- `app-health.md` and `examples/` — for programs that report their own health
- `README.Debian` — removing stix completely

In the source (https://github.com/odofad/Vitalstatistix), `docs/README.md` indexes the rest:
design, architecture, file formats, the app health specification, the glossary and the
dashboard's screens.

Built with Rust edition 2021; minimum Rust version 1.89, the same as Magvault.

## License

Apache License 2.0. See `LICENSE`.

Copyright 2026 Painted Dog TV (Pty) Ltd
