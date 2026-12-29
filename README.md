# Vitalstatistix

A simple server monitor for the terminal. Stix for short. It looks at all your servers and tells
you only what needs attention: a full disk, a failing drive, a service that stopped, a server
that went quiet.

It is for people who look after their own servers, at home or in a small company, and want to
know what is wrong without running a monitoring system for it.

This is the dashboard, `stix`: every server on the right, and on the left only what is wrong with
them.

```text
 stix   Servers ✖ 5 ! 10                                      laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Hub ────────────────────────────────────────────────────────╮╭─ Servers 9 ──────────────────────────────────────────╮
│ hub01 file     ✓ fresh   1 min ago                           ││ ▶ hub01        ✓ fresh    17:31   1 min ago          │
│ Hub problems   none                                          ││   Address      10.8.0.1                              │
╰──────────────────────────────────────────────────────────────╯│   Up           41d 2h    Login  admin  17 Dec 09:05  │
╭─ Problems 15 ────────────────────────────────────────────────╮│   Upgraded     14 Dec 2026                           │
│     KIND      SERVER    PROBLEM                        SINCE ││                                                      │
│   ✖ OFFLINE   backup02  no vitals for 15 h            16 Dec ││   gw02         ✓ fresh    17:30   2 min ago          │
│   ✖ OFFLINE   nas01     no vitals for 47 min           16:58 ││   Address      10.8.0.20  203.0.113.7                │
│   ✖ ZFS       store01   a ZFS pool is not healthy      16:50 ││   Up           62d 9h    Login  admin  17 Dec 16:10  │
│ ▶ ✖ SMART     store01   a drive reports a SMART failu… 16:50 ││   Upgraded     14 Dec 2026                           │
│   ✖ DISK      media01   root disk 93% full            <16:40 ││                                                      │
│   ! MISSING   web03     no file on the hub             17:00 ││   store01      ✓ fresh    17:30   2 min ago          │
│   ! STALE     pve02     no vitals for 26 min           17:22 ││   Address      10.8.0.12  192.168.1.50               │
│   ! UNIT      media01   jellyfin.service failed       <16:40 ││   Up           14d 3h    Login  admin  17 Dec 14:22  │
│   ! MAGVAULT  store01   pool-02 drive EXAMPLE0001 fai… 17:10 ││   Upgraded     14 Dec 2026   ! updates waiting       │
│   ! LOGINS    gw02      14 failed SSH logins in the l… 17:05 ││                                                      │
│   ! FAIL2BAN  gw02      3 addresses banned             17:05 ││   build01      ✓ fresh    17:29   3 min ago          │
│   ! CLOCK     build01   clock 7 min ahead of the hub's 17:00 ││   Address      10.8.0.31                             │
│   ! CPU       build01   load 19.5 on 8 cores           17:00 ││   Up           5d 1h     Login  ci     17 Dec 17:02  │
│   ! MEM       build01   memory 93% used                17:00 ││   Upgraded     14 Dec 2026                           │
│   ! GPU       ai01      GPU 91% busy                   17:00 ││                                                      │
│                                                              ││   media01      ✓ fresh    17:29   3 min ago          │
│                                                              ││   Address      10.8.0.40  192.168.1.60               │
│                                                              ││   Up           41d 2h    Login  admin  16 Dec 21:48  │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││   ai01         ✓ fresh    17:28   4 min ago          │
│                                                              ││   Address      10.8.0.55                             │
│                                                              ││   Up           3d 20h    Login  admin  17 Dec 13:40  │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││   4 more below                                       │
│ Current problems only. Resolved ones are in the log.         ││                                                      │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 Enter details   Tab servers   l log   r check now   F1 all keys   q quit
```

`stix status` gives the problems as text. Here it is on a smaller setup with four things wrong:

```text
ZFS     db01     a ZFS pool is not healthy
DISK    media01  root disk 93% full
UNIT    media01  jellyfin.service failed
LOGINS  gw02     14 failed SSH logins in the last hour
4 problems (5 servers)
```

When all is well it prints `no problems (5 servers)`.

The hub and the servers run Ubuntu 26.04 (resolute); desktops run 26.04 or 26.10 (stonking).
Open source, Apache 2.0.

## How it works

```text
servers (cron, as root) --scp as vitals--> hub:/var/server-status/files/*.vitals
                                                         |
                                   stix (your laptop) <--sftp as vitals
```

1. **Every server writes a small text file about itself, every 10 minutes:** load, memory,
   disks, drive health, failed services, logins, updates and more. It copies that file to one
   machine, the hub.
2. **The hub keeps the files in a folder.** It does nothing else with them, except that it
   reports on itself in the same way.
3. **stix on your laptop copies the files from the hub and judges them.** It does so when you
   start it, every 10 minutes while it is open, and when you press `r`. What is wrong goes on
   the Problems list and stays there until it is fixed. Every change goes into a log.

**Each file carries its own history.** Beside the present values it holds the last 12 reports,
two hours in all. So stix can tell a busy minute from 20 busy minutes, and since when a disk is
full, even when your laptop was off all night.

**The age of a file says how a server is.** It is *fresh* when it reported in the last 15
minutes. It is *stale* from 15 to 35 minutes, often just a reboot. After that it is *offline*,
and stix shows only that, because its old values can no longer be trusted. A new problem can
take up to 20 minutes to show: 10 for the server to report and 10 for the next look.

**What counts as a problem:** failed services, full disks, ZFS and drive trouble, failed logins,
a wrong clock, a tool that gives no answer, and a processor, memory or graphics card that is
busy for 20 minutes. Other programs can report their own through a small text file ([app
health](docs/app-health.md)). There is no list of servers to keep: one appears when it sends its
first file. If you like, name the servers you expect, and stix also says when one has no file on
the hub.

Enter opens the page of a server, with all that it reported. This one has two problems:

```text
 stix   Servers > gw02                                        laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ State ──────────────────────────────────────────────────╮╭─ Logins ─────────────────────────────────────────────────╮
│ State           ✓ fresh                                  ││ Last login      admin   17 Dec 2026 16:10                │
│ Last report     17 Dec 2026 17:30   2 min ago            ││ Failed logins   ! 14 in the last hour                    │
│ Hostname        gw02                                     ││ fail2ban        ! 3 addresses banned                     │
│ Uptime          62d 9h                                   │╰──────────────────────────────────────────────────────────╯
│ Addresses       10.8.0.20   203.0.113.7                  │╭─ Recent sudo ────────────────────────────────────────────╮
╰──────────────────────────────────────────────────────────╯│ WHEN               WHO                                   │
╭─ Resources ──────────────────────────────────────────────╮│ 17 Dec 2026 16:11  admin                                 │
│ Load            0.76   1 core                            ││ 17 Dec 2026 16:14  admin                                 │
│ Load %          76 %                                     │╰──────────────────────────────────────────────────────────╯
│ Memory used     22 %                                     │╭─ Problems 2 ─────────────────────────────────────────────╮
│ Root disk       26 %                                     ││   KIND      PROBLEM                                SINCE │
│ Home disk       48 %                                     ││ ! LOGINS    14 failed SSH logins in    17 Dec 2026 17:05 │
│ GPU             — none fitted                            ││             the last hour                                │
╰──────────────────────────────────────────────────────────╯│ ! FAIL2BAN  3 addresses banned         17 Dec 2026 17:05 │
╭─ Health ─────────────────────────────────────────────────╮│                                                          │
│ ZFS             — not used                               ││                                                          │
│ Failed units    none                                     ││                                                          │
│ SMART           — not checked: no disk smartctl can read ││                                                          │
│ Updates         last 14 Dec 2026   none waiting          ││                                                          │
╰──────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────────╯












 Esc back   p ping   r check now   F1 all keys
```

**Desktops** are computers that people work at. They report in the same way, but to a place of
their own on the hub, so that a desktop's key opens nothing of the servers'. The main
difference is silence: people switch a desktop off, so one that doesn't report is no problem.
It is "last seen" at a time, not offline. Nor does a busy processor count, or a failed login.
They have a page of their own:

```text
 stix   Servers ✖ 5 ! 10   Desktops ✖ 2 ! 2                   laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Problems 4 ─────────────────────────────────────────────────╮╭─ Desktops 6 ─────────────────────────────────────────╮
│     KIND   DESKTOP  PROBLEM                            SINCE ││ ▶ edit01       ● reporting  17:31   1 min ago        │
│ ▶ ✖ SMART  edit02   a drive reports a SMART failure    09:10 ││   Address      10.8.0.101                            │
│   ✖ DISK   edit01   home disk 93% full                16 Dec ││   Up           0d 8h     Login  user1  17 Dec 09:02  │
│   ! UNIT   sound01  jackd.service failed               16:40 ││   Upgraded     14 Dec 2026                           │
│   ! CLOCK  edit02   clock 9 min behind the hub's       17:20 ││                                                      │
│                                                              ││   edit02       ● reporting  17:30   2 min ago        │
│                                                              ││   Address      10.8.0.102                            │
│                                                              ││   Up           2d 7h     Login  user2  17 Dec 08:44  │
│                                                              ││   Upgraded     14 Dec 2026   ! updates waiting       │
│                                                              ││                                                      │
│                                                              ││   sound01      ● reporting  17:26   6 min ago        │
│                                                              ││   Address      10.8.0.105  192.168.1.71              │
│                                                              ││   Up           0d 8h     Login  admin  17 Dec 14:20  │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││   grade01      ○ last seen 14 Dec 18:05  ! 1 problem │
│                                                              ││   Address      10.8.0.110                            │
│                                                              ││   Up           —         Login  user2  14 Dec 08:15  │
│                                                              ││   Upgraded     2 Dec 2026                            │
│                                                              ││                                                      │
│                                                              ││   render03     ○ last seen 11 Nov 09:12    ! 36 days │
│                                                              ││   Address      10.8.0.113                            │
│                                                              ││   Up           —         Login  user3  10 Nov 09:30  │
│                                                              ││   Upgraded     8 Nov 2026                            │
│                                                              ││                                                      │
│                                                              ││   cut04        ○ never reported                      │
│                                                              ││   Address      —                                     │
│                                                              ││   Up           —         Login  —                    │
│                                                              ││   Upgraded     —                                     │
│ Only desktops that are reporting are listed here.            ││                                                      │
│ 1 other had a problem when last seen: grade01                ││                                                      │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 Enter details   Tab desktops   1 servers   l log   r check now   F1 all keys
```

On the left is what is wrong with the desktops that are reporting now. On the right is every
desktop, with when it was last seen.

## Why it is built this way

**Show what is wrong, and list everything.** A healthy server is never on the Problems list, but
always in the list of servers. If the list is long on a good day, people stop reading it. And a
server that vanished without a word would look like one that is well.

**Wrong is worse than missing.** A check that can't run says "unknown", never "healthy" or 0. A
problem stays on the list while its reading is unknown, until a good reading ends it. You act on
what stix says, so it has to say when it doesn't know.

**Files do the talking.** There is no database, no list of servers to keep, and nothing of
stix's own that listens on the network or keeps running on a server: cron starts a script, and
scp copies a file. Few parts mean little that can break, and you can read every file yourself
when stix is not at hand.

**The hub only stores.** All the judging is done on the machine you watch from. So the hub stays
a plain folder, and if it is lost you set up another one and let each machine join it. Each
server has its own history, so none is lost with the hub.

**One narrow way in.** Servers and clients use an account on the hub, `vitals`, that can only
copy files in one folder: no shell, no forwarding, and it can't change its own keys. Desktops
have a second one like it, `vitals-desktops`. Any server's key can be stolen with the server, so
a key must open as little as possible. It isn't nothing: whoever has a server's key can read and
overwrite the other servers' reports. So the reports hold no secrets.

**You set up each machine on that machine.** One command makes its key, shows the hub's
fingerprint for you to compare, and registers the key on the hub. Nothing has to hold the
logins of all your servers. A password is only ever typed into `ssh` or `sudo`; stix never
handles one.

**The terminal first.** It works over SSH, on a server without a desktop, and without colours,
because every state has a mark and a word. The problems are also there as a command,
`stix status`, so that cron and scripts can use them, and the web pages as `stix web`.

**What it doesn't do.** It sends no alerts by itself: for mail, let cron run `stix status` (the
help shows how). It draws no graphs and keeps no measurements for longer than two hours. It has
one hub, and while that is away stix can only show the last reports and say so. It never repairs
anything. We would rather have it small and right than complete.

More about this is in [the design philosophy](docs/design-philosophy.md).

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
