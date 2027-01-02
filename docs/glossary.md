# Glossary

**About page** — the page behind `a` in the help (and `stix about`): version, commit, licence,
third-party software.

**App health** — a program's own report on itself: a health file plus a registration in
`/etc/stix/apps.d` (`docs/app-health.md`). Shows as APP problems.

**Client** — a machine you watch from. It fetches the hub's files with `sftp`, judges them and
shows the result (`stix`, `stix status`). Set up with `stix setup client`.

**Check** — one fetch from the hub, judgement of every file, and the log update. Runs at start,
every 10 minutes and on `r` in the dashboard; `stix status` runs one.

**Clock probe** — an empty file each client writes on the hub at every check and reads back:
its time is the hub's clock, which ages are measured against.

**Collector** — `collect_vitals.sh`, run by cron as root every 10 minutes on every server. It
writes the vitals file and delivers it to the hub.

**Delivery** — the collector copying its file to the hub (`scp` as `vitals`; a local `install`
and `mv` on the hub itself).

**Detail** — a problem's changing part, such as a load figure or minutes. Not part of its
identity.

**Fingerprint** — the hub's SSH host key in `SHA256:...` form. `setup hub` prints it; every node
and client confirms it at setup.

**Fresh, stale, offline** — a server's state from its file's age on the hub: under 15 minutes,
15 to 35, over 35. In the dashboard a server whose newest files can't be read says unreadable
instead, unless it is offline.

**History** — the last 12 samples carried in each vitals file (`history_1_...` is the newest
earlier one). Kept on the server in `/var/lib/stix/history`.

**Hub** — the machine that collects every server's file in `/var/server-status/files`. Set up
with `stix setup hub`. It reports on itself too.

**Identity** — what makes two problems "the same": kind, server and subject (the unit for UNIT,
the app and record for APP). The log records one appearance and one resolution per identity.

**Key list** — `/etc/stix/authorized_keys/vitals` on the hub, and `vitals-desktops` beside it: the
keys allowed to send and fetch files. Root-owned; only `stix hub add-key` and `stix hub forget`
change them.

**Label** — the name a key carries in the key list: `node-<host>`,
`desktop-<host>` or `client-<host>-<user>`.

**Machine id** — `/etc/machine-id`, sent as `machine_id` to tell two machines with one hostname
apart (DUPLICATE).

**Desktop** — a computer that people work at, watched like a server but reporting to the hub's
`vitals-desktops` account. Set up with `stix setup desktop`. It is *reporting* when it was heard from
within 15 minutes, else *last seen* at a date; that it is silent is never a problem.

**Ignored unit** — a unit named in a desktop's `/etc/stix/ignored_units`: when it has failed, that is
in the report but is no problem.

**Expected server** — a name on an `expect=` line of a client's config. With no file on the hub
it is MISSING, and has a row of its own after the others in the Servers pane, not counted as a
server.

**Node** — a server being watched. Set up with `stix setup node`.

**Problem** — something wrong now, shown in the Problems list until it is fixed: HUB, OFFLINE,
MISSING, STALE, UNREADABLE, DUPLICATE, ZFS, SMART, DISK, UNIT, CHECK, APPS, APP, LOGINS,
FAIL2BAN, CLOCK, CPU, MEM, GPU.

**Problem log** — `~/.local/state/stix/problems.log` on each client: one line per appearance or
resolution.

**Role** — what a machine is to stix: `STIX_ROLE=hub`, `node` or `desktop` in
`/etc/default/stix`, or a client (a user with `~/.config/stix/config`). A machine can be a
client beside one of the others.

**Paused** — a server that an admin said on the hub is switched off on purpose (`stix hub pause`). It
is no problem, and takes the place of STALE, OFFLINE and MISSING.

**Schema** — the vitals file's format version (`schema=1`). It changes when an older client
would misread a file, not when the same thing is measured more correctly.

**Skew** — a server's clock minus the hub's, from the file's `timestamp` against its arrival.
More than 5 minutes is CLOCK.

**Testbed** — the test VMs on one VM host (a hub, two servers and a client, and a fifth for
desktops) where every phase is tested.

**Vitals file** — `<hostname>.vitals`: one `key=value` per line, `schema=1` first, `end=1` last
(`docs/formats.md`).

**Web pages** — the programs on a server that have one, with their addresses, as its vitals file
lists them (`web_1_name` and so on). Shown on the server's page and by `stix web`. A list to look
things up in, never a problem.

**Own list of web pages** — `/etc/stix/web_addresses` on a server, written by an admin: adds,
corrects and hides web pages (`docs/formats.md`).

**`vitals` account** — the hub's locked-down user: SFTP only, chrooted to `/var/server-status`,
no shell, no forwarding. `vitals-desktops` is the same for desktops, in `/var/desktop-status`.
