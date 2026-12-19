# Changelog

What changed in each release, for people running stix. The package's own history is in
`debian/changelog`; how each part was built and tested is in `docs/PLAN.md` and
`docs/tests/`.

## 0.1.2 — fixes from the 0.1.1 install test (December 2026)

- `setup node` refuses to run on the hub. On 0.1.1 it turned the hub into a node and made its
  key list unreadable, so every server and client was refused. If that happened, run
  `sudo stix setup hub` on the hub to put it right.
- `apt remove` no longer leaves a cron job that runs a missing collector every 10 minutes.
- `hub add-key` takes only `node-<host>` and `client-<host>` labels, as setup prints them, and
  `hub forget` also finds older keys added without `node-`. It now fails when it finds no key.
- No more crash when the output is cut short (`stix about | head`), the disk is full, or the
  dashboard is started without a terminal.
- Clearer messages: a missing admin name, why the hub can't be reached during setup,
  `hub forget` with an unknown name, and `stix setup` or `stix hub` on their own.
- The package keeps `help.txt` readable (not gzipped) and ships `app-health.md`; the README
  points to what is installed.

## 0.1.1 — fixes from the first install (December 2026)

- Setting up against a hub that accepts only SSH keys: when the login fails, setup now says
  everything else is done and prints the one line to run on the hub, on its own line so it
  copies cleanly. The help explains `--no-ssh` for such hubs.
- A server whose settings were purged and stix installed again no longer stops quietly: the
  collector and the package both say to run `sudo stix setup node` again.
- `stix <command> --help` shows the usage.
- Servers pane: "last upgrade: <date> · updates waiting" instead of the confusing
  "unknown (updates available)".
- The ping window covers the Servers pane, so nothing shows through beside it.
- The package now installs the README, the changelog, the help text and the app-health
  examples in `/usr/share/doc/stix/`.

## 0.1.0 — first release (December 2026)

The first release, for Ubuntu 26.04 (resolute).

**Watching**
- Every server sends a vitals file to the hub every 10 minutes: load, memory, root disk,
  ZFS, SMART (daily), failed services, logins, sudo use (who and when), updates, GPU,
  fail2ban, uptime, addresses and the machine id, plus 12 samples of history.
- Servers are fresh (under 15 minutes), stale (15 to 35) or offline (over 35), by the hub's
  clock.
- Problems: HUB, OFFLINE, STALE, UNREADABLE, DUPLICATE, ZFS, SMART, DISK, UNIT, APPS, APP,
  LOGINS, FAIL2BAN, CLOCK, CPU, MEM and GPU. Busy CPU, memory or GPU counts only after half an
  hour; a broken file keeps the last good copy; an unreachable hub changes nothing it can't
  know.
- App health: any program can report its own problems with a small file (`docs/app-health.md`).

**Using it**
- `stix`: the dashboard. Problems, servers, the hub, details, the problem log (clear, export),
  ping, a full help page (F1) and an About page.
- `stix status`: the same answer as text, with exit codes for scripts and cron.
- `stix setup hub|node|client`, `stix hub add-key`, `stix hub forget`: setting machines up and
  retiring them. stix never handles a password.

**Security**
- The hub's `vitals` account can only copy files in one folder: SFTP only, chrooted, no
  forwarding, and a key list it can't change. Reviewed in an independent audit
  (`docs/audits/security-audit-6a085d3.md`); every finding is fixed or recorded.
