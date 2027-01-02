# File formats

Every file stix writes or reads, who owns it, and how its format is versioned. A format with a
version line can only change by changing that line, together with its readers and tests
(coding rulebook §17).

## Vitals file — `<hostname>.vitals`

- **Writer:** the collector. **Readers:** the client (`src/vitals.rs`), `tests/check_vitals.sh`.
- **Where:** the hub's `/var/server-status/files/`, and each client's `~/.cache/stix/`.
- **Version:** `schema=1`, the first line. The number is there so that a client never misreads a file.
  It changes when an older client would misread one: a value gets a different unit, range or sense, a
  key is removed or renamed, or the order rule for `end=1` changes. Adding an optional key keeps it
  (clients ignore keys they don't know), and so does measuring the same thing more correctly. Since
  0.1.7, `mem_used_pct` no longer counts the cache that ZFS can give back: it is still the percentage
  of memory really in use. Such a correction is named in the changelog, because the same machine can
  report a different number after an upgrade.
- **Shape:** one `key=value` per line, split on the first `=`; no blank lines, comments or
  quoting; values have no `=`, newline or control characters. The last line is `end=1`; a file
  without it, or without a required key, is not used.
- **Keys:** the full table is in `docs/PLAN.md`, "Vitals file contract". Optional keys:
  `machine_id`, `gpu_card` (only with `gpu_util=not_present`), `home_pct`, `smart_warning`, `smart_last_seen`, `smart_unsure`, `probes_hung`, `probes_failed`, `apps_dir`, one `app_<name>` / `app_<name>_problems` pair per registered app
  (`docs/app-health.md`), and the web pages, `web_<N>_name`, `web_<N>_addr` and `web_<N>_note` for N = 1 to 20 without a gap.
- **History:** `history_count`, then `history_<N>_<key>` for N = 1 (newest) to 12; `home_pct`,
  `smart_warning`, `smart_last_seen` and `smart_unsure` only in samples that had one, `fail2ban` and `probes_failed` (or `none`) in those of 0.1.6 and later.
- **Limits on reading:** 64 KB per file (a larger one is not copied from the hub), 4 KB per line.
- **Fixtures:** `tests/fixtures/*.vitals`, real files with private values redacted.

## Collector state — `/var/lib/stix/`

- `history`: the last samples as `history_<N>_<key>=value` lines, the ring the next file
  carries. Root only (folder mode 700).
- `smart`: the last SMART result, read again after 24 hours. First line `healthy`, `warning` or `not_present`. A
  `warning` without a drive that is known to be failing has a second line: `warns`, a space and the drive's words,
  if any, when one only warns; `gone` and the last day it was there, when one that was failing is gone;
  `unsure failing` or `unsure maybe`, when a listed drive without a verdict can be the one that was failing;
  `ask` when this result is over and only says that a drive was failing, so the next run asks the drives. After
  `gone` and `unsure` each run also looks whether another drive is there.
  The file isn't there while a drive that used to answer gives no answer, unless the kept result already said
  `warning`, because a drive was failing: that stays, with `ask`.
- `answered.<reading>`: `zfs`, `gpu_util`, `fail2ban` or `smart` has had a value on this machine, so an
  error from its tool is a failure. `answered.gpu_util` has a line for each NVIDIA card that has told its
  use, its place on the PCI bus. `answered.smart` is there once the drives were asked. Its fields have tabs between
  them. One line `round`, the number of the last round and its day. One line for each drive: the round in which it
  was new (0: not new any more); `-` while it is listed, else the first round without it; on how many days a round
  has missed it (dropped after 30); `ok`, `failed` or `out` (a failing one with another in its place) with the
  round in which that began (a failed drive that is listed again begins anew) and the last day it was listed, or, without a verdict ever, `none` (no SMART), `odd`
  (a word that isn't known) or `seen`; then its names, those in `/dev/disk/by-id` where there are any. The name
  `?` is a drive that was failing and was never noted by name (after 0.1.5, or with lost marks); its first field
  is the number of days on which a listed drive could be it. The other files are empty. The one for `zfs` goes
  when there are no pools any more. An admin can delete one, for what is no longer in use; for `answered.smart`
  that no longer ends a drive problem, `collect_vitals.sh --forget-drives` does. `answered.history`: they have
  been filled once from the samples of an older version.
- `out.XXXXXX`: during a run only: the vitals file being written, the tools that ran out of time,
  one per line (`probes_hung`), with the readings that got no answer (`probes_failed`), and a new `stuck.<tool>`. Left ones are cleared by the next run.
- `stuck.<tool>`: only while a tool that could not be killed is still there, so that it is not
  started again. One line per process, `<boot id> <pid> <start time> <subject>`: the start
  time is field 22 of `/proc/<pid>/stat`, the subject a drive for `smartctl`, `home` for the
  `stat -f` of `/home` (the tool is called `df` here), a health file for `health`, else empty. Lines of
  processes that are gone, from before a reboot or damaged are dropped, and the file with the last one.
- `web_list`: one line of `stat` (device, inode, owner, mode, size, times): the state of
  `/etc/stix/web_addresses` whose faults the journal was told. Gone when that file is.
- `web_list.unread`: there while that file can't be read, which the journal was told once.
- `ignored_units`, `ignored_units.unread`: the same for `/etc/stix/ignored_units`, on a desktop.
- `settings`: one such line for `/etc/default/stix`, while that is refused and the journal was told, or
  `none` where there is no file. Gone with the next good run.
- `delivered`: on a desktop, `<since> <from> <boot id> <uptime>`: when a report was last delivered (before
  the first one: when the collector first ran), and the moment from which the day counts after which the
  journal is told that none was. Times in epoch seconds, the uptime in seconds; it is below zero when
  the day began before this boot. A line that is none of these begins anew.
- Not a contract: only the collector reads them; they can be deleted (history restarts).

## Server settings — `/etc/default/stix`

- **Writer:** `stix setup hub`, `stix setup node`, `stix setup desktop`. **Reader:** the
  collector (read, never sourced).
- `STIX_ROLE=hub`, `STIX_ROLE=node` or `STIX_ROLE=desktop`; the last two also have
  `STIX_HUB_HOST=<address>` and may have `STIX_HUB_USER=<user>` (default `vitals` for a node,
  `vitals-desktops` for a desktop). A stix from before the role `desktop` says so and stops.
  Missing file, or one that gives no role: the collector does nothing, unless
  `/etc/stix/node_key` is there. Then the settings were lost, exit 1: one line says to run `setup node`
  again, or, where the file is there, to put its role right or move it away.
- A line counts when it starts with `NAME=`, a value in double quotes or without. Of two lines with one
  name the last counts, as in 0.1.5 and before; `stix setup` says so for the role. Every other line is
  passed over: comments, `export NAME`, other names.
- Refused are a role that is none of the three, such as with a blank after it or in capitals; Windows
  line ends; a file without a role that has a line which was meant to give one, such as
  `export STIX_ROLE=node` or one with a blank in front; a folder, a pipe or a device; and a file that
  can't be read. The collector alone also refuses a file with a zero byte in it, which setup shows or
  writes anew, and a node or desktop with a missing or bad `STIX_HUB_HOST`, which setup writes anew, or
  a bad `STIX_HUB_USER`. The
  collector then prints one line and sends nothing, `stix setup` changes nothing, and the journal
  gets that line once per change of the file. A link to `/dev/null` is a file without a role.
- Where the file is there and gives no role, but `/etc/stix/node_key` is there too, every
  `stix setup` for this machine shows what the file holds and changes nothing: it was a server's or a
  desktop's. With the file moved away, setup makes a new one.
- `collect_vitals.sh --settings` prints what it read, `role=` and `hub=`, and `roles=<number>` when more than
  one line gives a role; that is how setup reads it.

## A server's own list of web pages — `/etc/stix/web_addresses`

- **Writer:** an admin, by hand; stix never makes it. **Reader:** the collector.
- Optional. Root's, a regular file, not writable by group or others, in folders of which the same is
  true, and at most 64 KB; otherwise all of it is ignored, and what it hides shows. The journal says so.
- **Everyone who can read the reports on the hub sees the names and the addresses in it.** Nothing
  secret belongs on either side of the `=`.
- One entry per line; blank lines, and `#` comments on a line of their own or after a space:

  ```
  # the router's page, under a name of our own
  Router  = http://10.0.0.1
  Forgejo = https://git.example.org/user/login
  CUPS    = hide
  ```

- **Name:** 1 to 32 plain characters (ASCII) without `=`, `|`, `@` and `://`, and never
  two spaces in a row; capitals don't matter. The name of a program that stix found takes the place
  of what it found; any other name adds an entry; `hide` leaves the entry out. Each name once. The name is the one that stix shows, so for Syncthing with
  its account: `Syncthing (ann)`.
- A Syncthing whose settings are in a home on a network, FUSE or automount file system isn't found:
  add it here.
- **Address:** `http://` or `https://`; a name of letters, digits, `.` and `-`, or an address (IPv6 in
  brackets); a port from 1 to 65535 if it needs one; and a path that starts with `/`, of letters,
  digits and `/ . _ ~ -`; at most 200 characters. No user name or
  password, and nothing after `?` or `#`.
- At most 20 addresses. These have room first; what stix finds gets the rest.
- A line that doesn't fit is skipped. `stix setup node` names it, and so does the journal
  (`journalctl -t stix`), once for each change of the file: the line's number and the reason, never
  its text, which could be a password in the wrong place.

## A desktop's list of ignored units — `/etc/stix/ignored_units`

- **Writer:** an admin, by hand; stix never makes it. **Reader:** the collector on a desktop. A server
  or the hub doesn't read it: there every failed unit counts.
- Optional. The same rules as for `/etc/stix/web_addresses`: root's, a regular file, not writable by
  group or others, in such folders, at most 64 KB. Otherwise all of it is ignored, so every failed unit
  counts, and the journal says so.
- One unit per line; blank lines, and `#` comments on a line of their own or after a space:

  ```
  # no printer here
  cups
  fstrim.timer
  user@1000.service
  ```

- The exact name with its ending; without one it is a service (`cups` is `cups.service`, and doesn't
  cover `cups.socket`). No patterns, and no templates (`user@.service`). Letters, digits and
  `: _ . \ @ -`, at most 255.
- A line that doesn't fit is skipped. `stix setup desktop` names it, and so does the journal
  (`journalctl -t stix`), once for each change of the file: the line's number and the reason.
- What the list ignores is in the report all the same, as `failed_units_ignored`.

## Client config — `~/.config/stix/config`

- **Writer:** `stix setup client`. **Reader:** `src/config.rs` (the file),
  `src/fetch.rs` (its lines). Mode 600.
- A regular file. It may be a link to one of the user's own: setup writes that file and keeps the
  link. At most 1 MB. A pipe or a device is refused at once; so are a link to nothing or to
  another user's file, and a folder with something in it. The checks, which only read, also take
  a link to a file of root's.
- `hub=<address>` (required) and `user=<user>` (default `vitals`). Blank lines and `#` comments
  are allowed; any other line is an error.
- `desktop_user=<user>`, optional: the hub's account for the desktops. `stix setup client` writes
  `desktop_user=vitals-desktops` once that account lets its key in. Without the line the client
  doesn't ask for desktops.
- `expect_desktop=<desktop>`, optional, any number of them, written by the operator: a desktop
  that is to be listed even when it never reported. The name follows the rules of `expect=`. It
  counts only beside a `desktop_user=` line.
- `expect=<server>`, optional, any number of them: a server that should have a file on the hub
  (`docs/PLAN.md`, MISSING). A name is `[A-Za-z0-9._-]`, at most 64 characters, not starting
  with `.` or `-`; another one is an error, the same one twice counts once. Written by the
  operator; `stix setup client` changes only the values of `hub=`, `user=` and `desktop_user=`,
  where they stand (all of them, should one be there twice; the last one counts), and adds at
  the end what isn't there yet. Every other line stays as it is. It changes nothing when the
  file can't be read (its mode, or not UTF-8) or has a line that is no good or not known, and
  names the file and the line. stix up to 0.1.4 refuses a config that has them, and stix up to
  0.1.5 one with the desktops' lines.

## Key lists — `/etc/stix/authorized_keys/vitals` and `vitals-desktops` (hub)

- **Writers:** `stix hub add-key`, `stix hub forget`. **Reader:** sshd (`AuthorizedKeysFile`).
- One list per account, named after it: `vitals` for the servers, `vitals-desktops` for the
  desktops. A hub that was set up before there were desktops has only the first.
- Root-owned, mode 644. One line per node, desktop or client:
  `restrict ssh-ed25519 <base64> stix:<label>`, label `node-<host>` (in `vitals` only),
  `desktop-<host>` (in `vitals-desktops` only) or `client-<host>-<user>` (in both; older clients:
  `client-<host>`). `add-key` takes no other labels.
- Only ed25519 keys; a new line replaces any with the same label or the same key. A node's or
  desktop's key that is in the other list already is refused.

## Paused servers — `/var/server-status/paused` (hub)

- **Writers:** `stix hub pause`, `resume`, `paused` and `forget`, as root, under the lock
  `/run/stix/paused.lock`. **Readers:** those commands, and the clients (`src/paused.rs`). `stix setup
  hub` keeps it while it is a file of its folder's owner; stix 0.1.6 and older delete it there.
- `root:vitals`, mode 640, beside `files/`, so every server's and client's key can read it and none can
  change it. Written whole or not at all.
- One line per server, `NAME TIME`: the time in epoch seconds by the hub's clock, when the pause was set.
  No version line. A line that doesn't fit is ignored and counted; of two for one server the first
  counts; at most 500.
- A report that arrived more than an hour after TIME has ended the pause. The next of those commands
  that reads the list takes the line out, as it does lines that don't fit.
- A client ignores a time more than 5 minutes ahead of the hub's clock, and says so in a HUB line.

## Problem log — `~/.local/state/stix/problems.log`

- **Writer and reader:** the client (`src/problemlog.rs`). Mode 600, its folder 700; older ones
  are closed at the next check.
- **Version:** the first line, `# stix-problems/1`. A file with another first line is refused
  (a newer version: "upgrade stix"; anything else: "move it away"), never read as empty.
- Shortened when it grows past 1 MB: the header, the `appeared` line of every open problem,
  then the newest lines, about 512 KB, of which at most half are the desktops'.
- A last line without its newline is being written, or was cut off, and doesn't count.
- Written under a lock of its own, `problems.log.lock` beside it (see "Check lock"), held only while the
  file is read and written. After 10 seconds stix says that the one that has it hangs. Its name differs
  from the check lock's, because XDG_STATE_HOME and XDG_CACHE_HOME can be the same folder.
- One line per event, tab-separated: UTC time (`2026-12-19T13:46:00Z`; `<=2026-12-19T13:46:00Z`
  means then or earlier, on `appeared` lines only), `appeared` or `resolved`, kind, server, subject (`-` when none; a UNIT, CHECK or
  APP always has one, so there `-` is its name), detail.
  Kind PAUSED is no problem: its `appeared` line also closes that server's STALE, OFFLINE or MISSING,
  which get no `resolved` line of their own; `resolved` PAUSED is the end of the pause. Older versions
  pass over PAUSED lines. A line about a desktop, or about the desktops'
  folder on the hub, has a seventh field, the word `desktop`; stix 0.1.5 and older pass over such a line, as over any
  other that doesn't have six. Open problems are found by replaying the file,
  so there is no second state file.
- The lines are in the order things were noticed. An `appeared` time comes from the samples in the
  server's file where they tell it (docs/PLAN.md), so it can be earlier than the line before it.
  A SMART problem that goes from a drive that fails to one that only warns, is gone or may be failing, or back, stays one problem: it gets
  one more `appeared` line, with the new text and the start that it had.
  A line whose time can't be read is skipped, like any other foreign line.
- stix 0.1.4 and older read a `<=` line as an open problem too, but show no "since" for it, and
  its time as written in the log page.
- **Export** (`e` on the log page): `~/stix-log-<date>-<time>.txt`, the log as the screen shows
  it, for people; not read back.

## Client cache bookkeeping — `~/.cache/stix/`

The folder is mode 700, so nothing in it can be read by others; an older one is closed at the next
check.

- `<server>.vitals`: the last good copy.
- `.bad/<server>.count`: three lines, the number of bad fetches in a row, why, and when the newest
  file arrived (epoch seconds by the hub's clock, or `?`; older versions write two lines and pass over
  the third); `.bad/<server>.vitals`
  the newest bad copy, for its age.
- `.ids/<server>`: `<epoch> <machine id>` per change of machine id, the last 10.
- `.paused`: the hub's list of paused servers as the last check that reached the hub judged it, in the
  same form; used while the hub is away.
- `.waits`: `<checks> <cut|refused|waiting|over|blocked> <first> <last> <server>` per server the last fetch
  didn't copy, or whose good copy has a folder in its place: how many checks in a row, why (the time ran out during its copy; it was refused
  or grew too large; its turn never came; it was past the 500 limit; the folder), and when the first and the latest of those checks were, in
  epoch seconds by this client's clock. No file when all were copied. It sets the copy order
  and ends "not judged" after 30 minutes. A missing or damaged file, or a time that makes no
  sense, starts both afresh.
- `.future`: `<file date> <first seen> <server>` per server whose file was dated in the future when
  it was copied: its modification time, and when this client first saw that date, both in epoch
  seconds, the second by this client's clock. The line stays until a file with another date is
  copied. No file when there are none. It makes the server OFFLINE after 35 minutes with the
  same date. A missing or damaged line, or a first sight in the future, starts that afresh.
- `desktops/`: the same files and folders for the desktops, their lock too.
- `.incoming.<pid>/`: the fetch in progress, by the process that does it.
- Not a contract: deleting the cache only costs one check's worth of history.

## Clock probe — `/files/.clock-<host>-<user>` (hub)

- **Writer:** each client, at every check: an empty file, overwritten. **Reader:** the same
  client, for the file's modification time, which is the hub's clock.
- A dot file, so no client ever takes it for a server; one per client user. Not a contract.

## Check lock — `~/.cache/stix/.lock`

- Held by `stix status`, `stix web`, the dashboard's check and the log's Clear, so only one runs at a
  time per user. Not a contract.
- `desktops/.lock` there is the same for the desktops' part, which begins only after the check lock is
  let go of. The problem log's lock is a third file of that form. It is the only one that is taken
  while another is held, and always last, so no two stix can wait for each other.
- 32 bytes, one line: the process id of the check that last took the lock, and when it did, in
  nanoseconds since 1970. Only another stix that waits reads it, to see whether the check changed.
- Never written through a link: a symbolic or hard link in its place is removed first. A folder
  stays, also an empty one, and stix says to move it away.

## Splash marker — `$XDG_RUNTIME_DIR/stix-splash-shown`

- **Writer and reader:** the dashboard (`src/tui/splash.rs`). An empty file, mode 600: this user
  has seen the splash since logging in. It is made once the splash was drawn, so a start in a
  window too small for it makes none. The system clears the folder when the user logs out.
- Made without following a link, and only in a private folder of the user. Without such a folder,
  or with anything but a file in its place, nothing is written and every start shows the splash.

## App health — health file and registration

- **Health file:** written by the program; first line `format: app-health/1`, then
  `state: ok` or `state: problem`, and `problem:` lines. **Registration:**
  `/etc/stix/apps.d/<name>`, root-owned, with `health=<absolute path>` and
  `max_age_minutes=<2..2880>`. Full rules: `docs/app-health.md`.

## Third-party list — `share/third-party.txt`

- **Writer:** `tests/third-party.sh --update`, from `Cargo.lock`. **Reader:** the About page.
- **Version:** first line `format: stix-third-party/1`; then `# ` comments; then one crate per
  line: name, version, licence (SPDX).
