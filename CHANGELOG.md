# Changelog

What changed in each release, for people running stix. The package's own history is in
`debian/changelog`; how each part was built and tested is in `docs/PLAN.md` and
`docs/tests/`.

## 0.1.4 — smaller findings from the 0.1.3 test run (December 2026)

- CPU, MEM and GPU "for 30 min" are judged by the reports' own times, not their count:
  running the collector by hand three times in a minute no longer looks like half an hour.
- A full disk gives one plain line from the collector (`can't write …: disk full`) instead of
  a raw `printf: write error`.
- `setup hub` on a hub whose key list was lost says so, and that every server and client
  must register again.
- When registering a key fails, setup says who refused: the login (a key-only hub) or the
  hub's own command (for example a hub that isn't set up yet), with the right next step.
- A config path that is an empty folder is replaced by setup; a folder with files in it is
  refused by name. No `.stix-tmp` file is left behind, and the client's error names the file.
- After a damaged last line in the problem log, the next entry starts on a new line.

## 0.1.3 — fixes from the second security and maintenance audit (December 2026)

Security
- The hub writes its own file through the root-owned folder above `files/`, so a stolen key
  can no longer race root into changing permissions on a system file.
- The hub's `vitals` account can no longer delete, rename or link files, or make folders.
  Run `sudo stix setup hub` on the hub to apply this. (A testbed build that also blocked
  `fsetstat` corrupted shorter reports; scp needs it to cut a file to length. Not released.)
- One odd entry on the hub (a folder named `x.vitals`, an unreadable file) no longer blinds
  every client: that server shows UNREADABLE and everything else stays current.
- A hand-made file can no longer flood clients: the collector's limits (apps, records, failed
  units, servers) apply on the client too, and the problem log is kept under 1 MB, keeping
  every open problem.
- Invisible and right-to-left Unicode characters are stripped from server text; connections
  to the hub trust only stix's own host key and offer only stix's key.

Correctness
- A missing folder on the hub is a HUB problem ("folder can't be read"), never
  "no problems (0 servers)".
- A client with a wrong clock shows every server's real state, plus one line saying its own
  clock is off. Ages are measured by the hub's clock.
- The dashboard and a cron `stix status` running at the same time no longer corrupt each
  other: one check at a time.
- `setup hub` refuses on a machine that is a node.
- `hub forget` refuses key labels, says which key it removed, and finishes cleanly after a
  rename. Client keys are labelled with the user too, so two users on one machine keep both.
- A damaged problem log is reported, never treated as empty and logged again on every check.
- App names ending in `-problems` are refused (they would hide themselves).
- Smaller: no dead line when scrolling to the end; captured tool output is capped; the setup
  test fetch is a real check.

Package
- Depends on `iproute2`; built from 81 crates instead of 163; the install hint shows only on
  a fresh install; the source installer refuses to run over the package.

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
