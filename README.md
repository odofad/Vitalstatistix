# Vitalstatistix

A simple, exception-only server monitor. Stix for short.

Every server sends a small plain-text vitals file to one hub every 10 minutes. The `stix`
dashboard fetches those files and shows only what needs attention: a healthy server stays
out of the Problems list, but every server is always listed in the Servers pane.

No database, no agents, no list of servers to keep: SSH keys, cron and scp. A server appears
when it sends its first file.

Ubuntu 26.04 (resolute) for the hub and the servers; 26.04 or 26.10 (stonking) for desktops.
Terminal first (ratatui). Open source, Apache 2.0.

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

## Network

stix needs nothing but SSH between the machines, and SSH encrypts every transfer. Running it
over a private WireGuard network is still recommended:

- **SSH stays out of strangers' reach.** When the hub's SSH listens only on its WireGuard
  address, or the firewall allows it only there, nobody outside can try passwords or attack
  SSH itself.
- **It is a second lock.** Reaching the hub then takes a WireGuard key as well as an SSH key.
- **Each address belongs to one machine.** A WireGuard address is tied to a key, so another
  machine can't easily pose as one of your servers.
- **It protects web pages without encryption of their own.** The addresses that `stix web`
  lists are often plain `http://`. A login there is encrypted on its way when you open the page
  at the server's WireGuard address.

stix doesn't set up WireGuard or a firewall; that is up to you. When a server has a WireGuard
interface (`wg0`, for example), stix lists that address first, and `p` pings it.

Keep the SSH keys and the host key check that `stix setup` puts in place: one compromised
machine inside the network can still reach the others.

## Install

There are two places to get the package from. Use one of them, on every machine.

**Our own archive**, for Ubuntu 26.04 and 26.10 (amd64). Needs `curl`:

```bash
curl -fsSL https://ppa.painteddog.tv/painteddog-archive-keyring.gpg \
  | sudo tee /usr/share/keyrings/painteddog-archive-keyring.gpg > /dev/null
sudo chmod 644 /usr/share/keyrings/painteddog-archive-keyring.gpg

sudo tee /etc/apt/sources.list.d/painteddog.sources > /dev/null <<EOF
Types: deb
URIs: https://ppa.painteddog.tv
Suites: $(. /etc/os-release && echo "$VERSION_CODENAME")
Components: main
Signed-By: /usr/share/keyrings/painteddog-archive-keyring.gpg
EOF

sudo apt update
sudo apt install stix
```

**Launchpad:**

```bash
sudo add-apt-repository ppa:odofad/stable
sudo apt install stix
```

A new version can take a little longer to appear there. To move a machine from Launchpad to our
archive, run `sudo add-apt-repository --remove ppa:odofad/stable`, then the lines for the archive.
Its settings, keys and history stay.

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
  ping (p), help (F1), About (`a` in help). At least 120 x 36. `2` opens the page of the desktops,
  when this client reads them, and `1` the servers again.
- `stix status` — the same answer as text. Exit 0: no problems; 1: problems; 3: could not
  check. Handy for cron mail (see the help, "Everyday tasks").
- `stix status --desktops` — the same for the desktops, when this client reads them.
- `stix web [NAME]` — the web pages that the servers and desktops report, with their addresses.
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
