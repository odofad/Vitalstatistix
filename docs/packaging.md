# Packaging stix (for the maintainer)

What the `stix` package must do, for whoever builds and publishes the `.deb`. Packages are
built on the owner's package server. The released 0.1.5 is in the stable component of the owner's
archive, and goes to Launchpad too. 0.1.6 is in `dev` and not yet released. The release steps
are in `docs/PLAN.md`, "Packaging and releasing"; this page is the detail.
`scripts/install-from-git.sh` (development builds) is the reference: an installed package
must leave a machine exactly as that script does.

## The package

- One binary package, `stix`, for every role (hub, node, desktop, client). 0.1.4 was released for
  Ubuntu 26.04 (resolute), 0.1.5 for 26.04 and 26.10 (stonking); the 0.1.6 release
  candidate was built for both in the experimental component. The nightly and the stable build are both for
  these two; the stable build publishes only if both succeed. Source format `3.0 (quilt)`, `dh $@`, as `resolve-sync`.
- Architecture `any`. Build with each release's default `rustc` and `cargo` (`rust-version` is
  1.89).
- The crates are those of ratatui 0.30, 81 in all (default features off, only `crossterm`);
  `Cargo.toml` also names `signal-hook`, which is one of them
  (`share/third-party.txt`). The build is
  `cargo build --release --offline --locked`, so the source must have them vendored
  (`cargo vendor`, plus the `.cargo/config.toml` that points at `vendor/`). Neither is in git.
  The package server does it: its build runs `cargo vendor --locked` when it makes the orig
  tarball. Do it yourself only for a build by hand.

## Installed files

| Path | Mode | From |
| --- | --- | --- |
| `/usr/bin/stix` | 755 | `target/release/stix` |
| `/usr/lib/stix/collect_vitals.sh` | 755 | `scripts/collect_vitals.sh` |
| `/etc/cron.d/stix` | 644, conffile | `packaging/stix.cron` |
| `/usr/share/doc/stix/examples/apps.d-example` | 644 | `packaging/examples/apps.d-example` (`debian/stix.examples`) |
| `/usr/share/doc/stix/examples/health-example` | 644 | `packaging/examples/health-example` |
| `/usr/share/doc/stix/README.md`, `CHANGELOG.md`, `help.txt`, `app-health.md` | 644 | `debian/stix.docs` (`dh_installdocs`); README, help and app-health are kept uncompressed (`override_dh_compress`) |

Do **not** ship `/etc/default/stix`. `stix setup` writes it, and a missing file means "no role
yet": the collector exits quietly. Shipping it as a conffile would make dpkg ask about it on
every upgrade, because setup changes it.

The help text and the About page are compiled into the binary (`share/help.txt`,
`share/third-party.txt`); nothing under `share/` is installed.

## Build details

- **Commit stamp.** `build.rs` takes the commit from git, which a source package doesn't
  have. Set it in `debian/rules`, or `stix --version` and About say `unknown`:
  `export STIX_COMMIT = <short commit of the release>` and
  `export STIX_COMMIT_DATE = <its date, YYYY-MM-DD>` (write them when cutting the
  release, for example from `git log -1 --format='%h %cs'`).
- **The clean step.** `dpkg-buildpackage` first runs `debian/rules clean`, and the `dh_clean`
  in it deletes every `*.orig` file. Each vendored crate has a `Cargo.toml.orig` that is listed
  in its `.cargo-checksum.json`, and cargo stops without it, so `debian/rules` tells `dh_clean`
  to leave those (`override_dh_clean`). So no build has to skip the clean step (`-nc`), by hand
  or on the package server.
- **Tests during the build.** `cargo test --release --offline --locked` (every test) must
  pass. It reads `tests/fixtures/` and `docs/mockups/stix.md`, so the source package must
  keep them (they must be in the orig tarball). Honour `DEB_BUILD_OPTIONS=nocheck`. The shell tests
  (`tests/collector_test.sh`, `tests/check_vitals_test.sh`) need only bash, awk and coreutils,
  and may run too. `collector_test.sh` stops with exit 2 where SIGHUP or SIGINT is ignored, as
  under `nohup`.
- **Third-party list.** `bash tests/third-party.sh` must pass before a release (it checks
  `share/third-party.txt` against `Cargo.lock`). Use that list for `debian/copyright`.
  stix itself: Apache-2.0, Copyright 2026 Painted Dog TV (Pty) Ltd.

## Dependencies

| Field | Value | Why |
| --- | --- | --- |
| Depends | `openssh-client`, `cron`, `iproute2`, `procps` | `scp`/`sftp`/`ssh`; the cron job; `ip` for the addresses; `/usr/bin/kill`, with which stix stops a tool that takes too long, and what it started |
| Recommends | `iputils-ping`, `smartmontools` | the dashboard's ping (`p`); `smartctl`, without which a failing drive is never reported (`smart=not_present`). It comes with its own service, `smartmontools` (alias `smartd`), which stix doesn't use, and which fails on a real machine without SMART disks; in a virtual machine it doesn't start. One package serves every role, so hubs and clients get it too; `--no-install-recommends` leaves it out |
| Suggests | `zfsutils-linux`, `fail2ban`, `openssh-server` | read when present (`not_present` otherwise); the hub needs `openssh-server` |
| Build-Depends | `debhelper-compat (= 13)`, `rustc (>= 1.89)`, `cargo`, `procps`, `bsdutils`, `openssh-client`, `openssh-sftp-server` | the tests stop tools too; `script`, which gives the terminal tests their terminal, is in `bsdutils`, which isn't essential on 26.04 or 26.10; the last two are for the tests of copying, which test nothing where `sftp-server` is missing |

Some tools the collector uses are not in the list:

- `flock`, `runuser`, `setpriv`, `setsid`: in `util-linux`, which is essential, so every Ubuntu has it and
  lintian calls a dependency on it an error. 26.04, 26.10 and 27.04 all have the four in
  `util-linux` itself, and the options used are old ones.
- `awk`: the base system always has one (`base-files` needs it), normally `mawk`. The
  collector must run with `gawk` too.
- `last`: stock 26.04 and 26.10 don't have it. The last login then comes from the journal.

## Maintainer scripts

- **postinst:** nothing is required. Don't create users, keys or folders: `stix setup hub`,
  `stix setup node`, `stix setup desktop` and `stix setup client` do that, and only when the admin runs them.
  Print the same hint as the installer if you like:
  `next: sudo stix setup hub (on the hub), sudo stix setup node (servers), sudo stix setup desktop (desktops), stix setup client (clients)`.
- **remove:** the shipped files go. `/etc/cron.d/stix` is a conffile, so dpkg keeps it until
  purge; its line runs the collector only if it is installed (`[ -x … ] && …`).
- **purge:** also remove what the collector keeps for itself: `/etc/default/stix`,
  `/var/lib/stix`, `/run/stix.lock`. Leave alone, because they belong to the hub or to the
  admin's setup, not to the package:
  - `/etc/stix/` (a node's key and the hub's host key, the hub's key lists, `apps.d`
    registrations made by other packages, a machine's own lists `web_addresses` and `ignored_units`)
  - `/var/server-status/` and `/var/desktop-status/` (every machine's file on the hub)
  - the `vitals` and `vitals-desktops` users and `/etc/ssh/sshd_config.d/stix.conf` (the hub's lock-down; removing
    it without the users would be the wrong half to remove)
  - each user's `~/.config/stix`, `~/.cache/stix`, `~/.local/state/stix`

  Say in `debian/README.Debian` how to remove those by hand on a retired hub.

## Checks on a machine after `apt install stix`

The testbed bot can run these against the package as it ran them against the git build. The
testbed installs it from the archive's experimental component, before the stable build is
started (`docs/PLAN.md`, "Each release"). The stable package itself then gets only the short
check P6-01 (`docs/test-plan.md`). No testbed VM is restored for these; what needs a clean
machine runs on `silly_2610` (`docs/test-bot.md`, "Destructive steps on `silly_2610`"):

1. `stix --version` shows the release's version and commit (not `unknown`); `stix about`
   lists 81 crates.
2. The three files are in place with the modes above; `/etc/default/stix` does not exist on
   a fresh machine (`silly_2610` with stix removed completely); the cron job runs and does nothing until setup.
3. The phase 3 setup tests (P3-01 is replaced by the build's own tests) and the security
   retest's Part B pass on machines that installed the package.
4. Upgrading from one package version to the next keeps `/etc/default/stix`, `/etc/stix/`
   and `/var/lib/stix/` as they were, and asks nothing.
5. `apt purge stix` on a node removes exactly the purge list above. Copy `/etc/default/stix` and
   `/var/lib/stix` aside first, and put them back after installing again.
