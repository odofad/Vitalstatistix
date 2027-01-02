# Vitalstatistix build plan

Status: the design reference for stix (0.1.6 is the latest release: `main` is at 0.1.6, and its packages for 26.04 and 26.10 are in the stable component of the owner's archive and on Launchpad. The short check of the published package is still open. `dev2` is at 0.1.7-rc.1, which is not in `dev` yet). Phases 1 to 5, app health, the security audit and the small additions are closed. Phase 6 is open: 0.1.5 was released on 28 December 2026 and 0.1.6 followed it; installing it on every real machine is what remains, with the points still open under phase 6. Written 17 December 2026 from the review in `docs/audits/technical-review-20261217.md`; kept up to date with every behaviour change since.

## Design on one page

Stix keeps its original shape: one account, scp, one package, a hub that only stores files. This plan adds only the fixes that stop it giving wrong answers, and builds in six phases, each ending in a test on real machines.

```text
Nodes (and the hub)              Hub                              Clients (stix)
cron as root, every 10 min       /var/server-status/              pull every 10 min and on r
collect_vitals.sh       --scp--> one file per node     --sftp---> state from hub mtime
12-sample history in file  as    vitals: SFTP only,      as       problems from history
last line: end=1         vitals  no shell              vitals     skip files without end=1
own key /etc/stix/node_key       writes its own file              own problem log
```

- **Files are the protocol.** One `key=value` file per node, every 10 minutes. A node exists because its file exists.
- **History rides in the file.** Each file carries the last 12 samples, so the hub stays a plain folder and a client is right the moment it starts.
- **One account, locked to SFTP.** Nodes and clients both use `vitals`; it can move files and nothing else. Desktops have a second one like it, `vitals-desktops`, with a folder and a key list of its own (see Hub).
- **Wrong is worse than missing.** A check that can’t run says `unknown`, never `healthy` or `0`.
- **Setup runs on each machine.** It registers the machine's key on the hub over `ssh`; any password is typed into `ssh` and `sudo`, never into stix.

## Vitals file contract

The file is the only interface between the collector and the client, so it is frozen at the end of phase 1. Each node writes `{hostname}.vitals`: current values, then a history block, then `end=1` as the last line.

**Rules**

- One `key=value` per line, split on the first `=`. No blank lines, comments or quoting.
- Values never contain `=`, newlines or control characters; `kv()` strips them. `sudo_recent` uses `|` between records; each record is `<user> <UTC time>`, never the command.
- A check that can’t run writes `unknown`; a tool that isn’t installed writes `not_present`.
- Each tool the collector runs has 20 seconds (`PROBE_SECONDS`), so one that hangs can’t stop the reports. Out of time means `unknown`, never the part it printed, and so does a tool that fails where its silence would read as “none”; for `last_login`, a login found before that stands. fail2ban is asked per jail and gives up at the first that hangs. SMART is asked per drive: one that hangs is passed over and the second ends the round; a failed drive among those that answered, or one that was failing and doesn’t answer, gives `warning`, otherwise a hang gives `unknown`, and neither is kept for the day, so the next run asks again.
- `unknown` alone doesn’t say why. `probes_failed` names each reading that a tool was asked for and gave no answer about, hung or failed; `none` when there is no such reading. An `unknown` that it doesn’t name means that there was nothing to ask: no systemd or no journal here; the ZFS tools without the kernel’s module or without `/dev/zfs`, as in a container; a graphics tool without a card of its maker, with a card that doesn’t tell its use, or without the driver’s device (`/dev/nvidiactl`, `/dev/kfd`); a fail2ban whose service is switched off, or without systemd one that has left no socket. A ZFS, graphics or fail2ban tool that has given a value on this machine before is named whatever its error, as long as the card is there; so is any tool that hangs. The samples have the key too, for the readings that a problem can come from. A collector that couldn’t keep the list leaves the key out, as one from before 0.1.6 does.
- Each tool runs in a process group of its own, which is killed when the tool ends or its time is up, children included (`timeout` leaves them running on Ubuntu, and they would hold up the run). The same goes for Ctrl-C on a run by hand. A tool is called hung only when its process is seen running after its time is up (same start time, not a zombie); one that can’t be found has ended. A process that supervises the tool reports its end in a line, so that the run waits for that line and not for bash’s `wait -n`, which can miss a child that ends. An answer counts only when it was handed on whole: if the process that does so is killed, the value is `unknown`. The `stat -f` that finds the reason for a failed write has the same time limit; without it the reason is “write error”. A tool may write 1 MB; more gives `unknown` (`last`, `journalctl` and the old apt log may write any amount: only a line or a count of it is kept). A tool stuck in the kernel (a dead disk or pool) can’t be killed: the run goes on without it, and it holds neither the lock nor the output. The server then keeps reporting, with `unknown` for that tool, where it went OFFLINE before. The tool is not started again while its old process is there (for SMART: that drive), so they don’t pile up; it runs again at the first report after the process is gone (`stuck.<tool>` in `/var/lib/stix`). The record is per tool, so checks that share a tool share it: one stuck `journalctl` silences failed logins, sudo use and the journal’s part of the last login, and one stuck fail2ban jail silences all jails, until that process is gone. Only a drive (SMART), `/home`’s `df` and an app’s health file have records of their own. Accepted limit: a child that leaves its tool’s process group is not found, so it is neither killed nor counted as stuck.
- A tool stuck in the kernel adds 1 to the load for as long as it is stuck, as Linux counts a process that waits for a disk.
- TERM or KILL sent to the collector’s main process alone, not its group, leaves the tool it was waiting for and the lock for up to the tool’s 20 seconds; then both are gone by themselves.
- If the shells of a run are killed while its tool can't be, the `awk` and `paste` that read the tool's answer hold the lock and cron's stderr until the tool ends.
- **Longest run:** with every tool, all 16 apps and the delivery at their limits, about 7½ minutes when they ignore being stopped, and about 9 the first time none of them can be killed. An app whose health file is slow to be found, but in time, and then hangs when read adds up to 5 seconds. The search for web pages adds 10 seconds at most, and about 3 more when what hangs can’t be stopped. Not bounded: many drives or fail2ban jails that each answer slowly, but in time. A run that is still busy when cron starts the next one holds the lock: the next one ends at once, quietly, and that report is skipped, so two runs never work at the same time.
- Times are UTC ISO 8601, e.g. `2026-12-17T17:30:00Z`.
- The first line is `schema=1` (rulebook §17); the client refuses a schema it doesn't know.
- The last line is `end=1`. A file without it is half-uploaded: the client keeps its previous copy.
- Clients ignore keys they don't know. Adding an optional key stays `schema=1`, and so does measuring the same thing more correctly (the changelog names it); `schema` changes when an older client would misread a file: a different unit, range or sense, a key removed or renamed, or a changed order rule for `end=1` (rulebook §8, `docs/formats.md`).

**Keys**

| Key | Format | Example |
| --- | --- | --- |
| schema | format version | `1` |
| hostname | short hostname | `store01` |
| timestamp | UTC ISO | `2026-12-17T17:30:00Z` |
| load, nproc | 1-min load average, core count | `0.42`, `4` |
| load\_pct | load ÷ cores × 100 (was `cpu_pct`) | `11` |
| mem\_used\_pct, root\_pct | integer % | `38`, `61` |
| home\_pct | integer %, or `unknown`; only when `/home` is a local file system of its own (see below), in the history too; optional | `48` |
| uptime | `Nd Nh`, or `unknown` | `14d 3h` |
| ips | space-separated, `wg*` address first, or `unknown` | `10.8.0.12 192.168.1.50` |
| zfs | `healthy`, `not_healthy`, `not_present`, `unknown` | `healthy` |
| failed\_units | space-separated, `none`, or `unknown` when `systemctl` fails or prints something else than a list | `none` |
| last\_login | `user` + UTC ISO, or `none`; from `last`, or where that isn't installed (stock 26.04 and 26.10) from the journal: logind's new sessions, on the console, a desktop or over SSH, and sshd's accepted logins; the accounts stix and syncstix use don't count; `unknown` when neither can be read, or `journalctl` fails and gave no login. On a desktop first the last person at the login screen (see Collector) | `admin 2026-12-17T12:22:00Z` |
| last\_login\_via | optional, only from a desktop: `ssh` when `last_login` is a login over SSH, because there is no record of one at the login screen; the client writes "over ssh" after it | `ssh` |
| failed\_units\_ignored | space-separated names of a desktop's failed units that its own list ignores; none of them is in `failed_units`; only when there are any; optional | `cups.service` |
| failed\_logins | failed SSH logins in the last 60 min: every wrong password (also when the right one follows), and 1 for a connection that named a user and ended without a login or a wrong password, such as one with only a wrong key or a user who doesn’t exist; not a port scan. Only lines from a process of root’s. Never less than 0.1.4 counted, with one exception: at sshd’s `LogLevel VERBOSE`, keys refused before one that fits no longer count. `unknown` when the journal can’t be read | `0` |
| sudo\_recent | up to 5 records, `none`, or `unknown` when the journal can’t be read | `none` |
| last\_upgrade | UTC ISO of the last apt run that upgraded, or `unknown` | `2026-12-14T06:00:00Z` |
| updates\_available | `yes`, `no`, `unknown` | `no` |
| gpu\_util | integer % (highest GPU), `not_present`, `unknown` | `not_present` |
| gpu\_card | optional, only with `gpu_util=not_present`: the graphics cards that no tool there can read, by maker, or by model where NVIDIA's driver names it; printable ASCII, at most 80. Not in a container, and not for the picture adapters of virtual machines and server consoles | `Intel` |
| fail2ban | `banned N`, `not_present`, `unknown` | `banned 0` |
| smart | `healthy`, `warning`, `not_present` (no `smartctl`, or no SMART-capable disk), `unknown` | `healthy` |
| smart\_warning | optional: only when `smart` is `warning` because a drive warns, and none is failing. The drive’s own words, at most 40 letters, digits, spaces and `.,:/()%+-`, or empty | `specified temperature exceeded` |
| smart\_last\_seen | optional: only when `smart` is `warning` because a drive that was failing is gone. The last day it was there (UTC), and never which drive | `2026-12-28` |
| smart\_unsure | optional: only when `smart` is `warning` because a drive was failing, nobody noted which, and a listed drive without a verdict can be that one. `failing`, or `maybe` once that has been so for more than 30 days | `maybe` |
| app\_&lt;name&gt; | `ok`, `problem`, `unknown`; one per registered app (`docs/app-health.md`), optional | `app_magvault=ok` |
| app\_&lt;name&gt;\_problems | 1–5 records separated by `\|`, or `none`; optional | `none` |
| apps\_dir | `unsafe`, only when `/etc/stix/apps.d` failed its check; optional | `apps_dir=unsafe` |
| probes\_hung | space-separated names of the tools that didn’t answer the collector within 20 seconds in this run, from a fixed list; only when there are any; optional | `zpool` |
| probes\_failed | the readings that were asked for and got no answer, `<key>:<tool>` each, `<key>:<tool>:stopped` when the service that the tool asks isn’t running, only the key for an app whose health can’t be read and for an unsafe `apps_dir`; or `none`. In the history only what a problem can come from, and only when there is any; optional | `zfs:zpool failed_units:systemctl` |
| machine\_id | `/etc/machine-id` (32 lowercase hex digits) or `unknown`; optional | `0123456789abcdef0123456789abcdef` |
| web\_&lt;N&gt;\_name | a program with a web page, `Syncthing (<account>)` for that of an account, or the name from the server's own list: up to 32 plain characters, without `=`, `@`, `://` or two spaces in a row. N from 1 to 20, without a gap; optional | `web_1_name=Forgejo` |
| web\_&lt;N&gt;\_addr | its address: `http://` or `https://`, a host, a port from 1 to 65535 or none, and a path or none (`docs/formats.md`), up to 200 characters; no user name, password, query or fragment. Empty when it isn't known | `http://10.8.0.12:3000` |
| web\_&lt;N&gt;\_note | `local` (only this machine can open it), `unknown` (no address, because the settings can’t be read or say something stix doesn’t know), `hand` (from the server's own list); otherwise not there | `local` |

**Memory in use** (`mem_used_pct`) is `MemTotal - MemAvailable`, less what ZFS can give back of its cache, which the kernel doesn't count as available: the clean part of the cache (`mru_evictable_*`, `mfu_evictable_*`), never more than what is above its least size (`size - c_min`), less the blocks that ZFS doesn't keep in pages of their own (`linear_data_size`). Nothing is taken off in a container, where the cache shown is the whole machine's, when a number is missing, when ZFS and the kernel name different amounts of memory, or when it would be more than is in use.

A percentage is a whole number from 0 to 100. The client reads anything else in `mem_used_pct`, `root_pct`, `home_pct` or `gpu_util`, in the history too, as `unknown`: it raises no problem, and the file is still good. `load_pct` can be over 100.

**When there is a `home_pct`.** The collector reads the kernel's list of mounts, so it never touches a network folder that could hang, and never wakes an automounted one.

| `/home` is | `home_pct` |
| --- | --- |
| a file system on a local disk of its own (also `fuseblk`, such as ntfs-3g on `/dev/…`), or a ZFS dataset | its `Use%`, from `stat -f /home` under the same 20-second limit as the root's |
| on the root file system: a plain folder, a bind mount from it, a btrfs subvolume beside it | no key: it fills up with the root disk |
| a bind mount from another local disk | that disk's `Use%` |
| on the network, a FUSE file system without a disk of its own (`fuse.sshfs`), a memory file system, or an automount that isn't mounted now | no key: not this server's disk, or not to be woken |
| in `/etc/fstab` as a local file system, but not mounted | `unknown`; no key if it says `noauto`, `bind` or `x-systemd.automount` |

**How full a disk is.** The collector asks `stat -f` about that one folder and works out the percentage as `df` does: used, out of used and what is left for everyone but root, rounded up. It does not run `df`, because the one of uutils (Ubuntu 26.10) looks at every mount on the machine, so one dead network mount makes it hang. In reports the reading is still called `df`.

A `stat -f` that hangs on `/home` gives `unknown` and leaves `root_pct` alone. The `unknown` of an unmounted `/home` shows on the Detail page only, on purpose: a mount that fails at boot already shows as the failed unit `home.mount`. A ZFS dataset's `Use%` counts its own data against what the pool has left, so root and home on one full pool both show a DISK line. File systems for single users (`/home/<name>`) are not looked at, nor is a `/home` that is a link to another place.

**History block** (no blank lines, `cpu_pct` renamed):

```text
history_count=12
history_1_timestamp=2026-12-17T17:20:00Z
history_1_load=0.38
history_1_load_pct=9
history_1_mem_used_pct=37
history_1_root_pct=61
history_1_zfs=healthy
history_1_failed_units=none
history_1_failed_logins=0
history_1_gpu_util=not_present
history_1_smart=healthy
...
end=1
```

`fail2ban` is in the samples too since 0.1.6. `history_1` is the newest earlier sample, `history_12` the oldest. The collector keeps the ring in `/var/lib/stix/history`. A new node has a shorter history for its first two hours.

## State and problem rules

State comes from the hub file’s modification time, which is the arrival time because nodes upload with plain `scp` and clients fetch with `get -p`. Ages are measured against the hub's clock: each check reads it from the client's probe file (see Client), so a client with a wrong clock shows the right states and gets its own CLOCK line. Prolonged-high problems read the current values plus `history_1` and `history_2`.

| State | File age |
| --- | --- |
| fresh | under 15 min |
| stale | 15 to 35 min (1–3 drops missed), or dated more than 5 min ahead of the hub’s clock (this client’s when the hub’s can’t be read): it has no age to judge |
| offline | over 35 min, or the same date in the future on its file for over 35 min |

| Problem | Raised when | Cleared when |
| --- | --- | --- |
| OFFLINE / STALE | state as above | file is fresh |
| MISSING | an `expect=<server>` line in the client's config, and no file with that name in the hub's listing (`no file on the hub`) | the file is there, or the line is gone |
| ZFS | `zfs=not_healthy` | `healthy` |
| SMART | `smart=warning`: `a drive reports a SMART failure`, serious. With the key `smart_warning` a drive only warns: `a drive reports a warning: specified temperature exceeded`, a warning. With `smart_last_seen` a drive that was failing isn’t there any more: `a drive that was failing is gone`, a warning too. With `smart_unsure=maybe`: `a listed drive may be failing`, a warning; with `failing` it is the serious line. One problem in every case, which can go from one level to the other | `healthy` |
| DISK | `root_pct` or `home_pct` ≥ 90, one line each (`root disk 93% full`, `home disk 93% full`; no three-sample rule: disks fill, they don't spike) | that one is under 90 |
| UNIT | `failed_units` is not `none` | `none` |
| CHECK | `probes_hung` names a tool (`zpool did not answer in 20 s`); or `probes_failed` names the same reading now and in every earlier sample back to the first one at least 18 minutes older (`zpool gave no answer`), when a problem can come from that reading: `zfs`, `smart`, `root_pct`, `home_pct`, `failed_units`, `failed_logins`, `fail2ban`, `gpu_util`, or the health of an app (`demo gave no answer`). One line per tool or app. For fail2ban also `(fail2ban is not running)` | one of the tool’s readings is known, or there is nothing to ask any more |
| LOGINS | `failed_logins` ≥ 5 | below 5 |
| FAIL2BAN | `banned` > 0 | 0 |
| CPU | `load` > 2 × `nproc` now and in every earlier sample back to the first one at least 18 minutes older (by `timestamp`); under cron that is `history_1` and `history_2` | any of them is under |
| MEM | `mem_used_pct` > 90 in the same samples (ZFS's spare cache isn't in it) | any is under |
| GPU | `gpu_util` > 80 in the same samples | any is under |

The three are judged by the samples’ own times, never their count: the collector run by hand three times in a minute is one moment, not 20 minutes. A file whose history doesn’t reach 18 minutes back raises none of them.
| UNREADABLE | file missing `end=1` or a required key for two fetches in a row | a good file arrives |
| CLOCK | the file's `timestamp` is more than 5 minutes from when it arrived on the hub (its modification time): the server's clock is off. Or the file itself is dated more than 5 minutes ahead of the hub's clock; then only that is said, once (`file dated 12 min in the future`) | within 5 minutes; for a file dated in the future, when one with a sane date arrives |
| DUPLICATE | the file's `machine_id` came back after another one within the last 24 hours: two machines share a hostname and take turns writing one file (one change alone is a reinstall) | 24 hours with no change back |
| APP | `app_<name>=problem`; one per record (`docs/app-health.md`) | that record is gone, the app is `ok`, or its keys are gone |
| APPS | `apps_dir=unsafe` | the key is gone |
| HUB | the client cannot fetch from the hub; or it can, and something about the fetch needs saying: servers not copied, or the hub's clock can't be read (`its clock can't be read; ages use this computer's clock`), or a folder in the cache takes the place of the record of how long a server was missed or dated ahead (`old reports may look new: …`), or of one server’s file or a record about it (`problems of web01 may not show: …`; the check goes on, but that server isn’t judged from its file: it keeps the problems shown last for half an hour, and is UNREADABLE after that; or its broken files or a second machine with its name may go unnoticed). In the Hub box the problems of the hub’s own machine come first, and these sentences have the line below; “+2 more” counts what doesn’t fit, and the Problems pane has all | a fetch works; that no longer holds |

Updates available is not a problem; its line in the Servers pane says “! updates waiting”. `unknown` values show in the detail view only; when one comes from a tool that hung, or that has failed for about 20 minutes, CHECK says so.

**When a reading is unknown**

- **Only a reading that is known, and good, ends a problem.** While it is unknown the problem stays: it is listed, counts, and keeps its text and its start, with `reading unknown since 14:20` after it, grey on the screens (`status/held.rs`). That time is the first of the samples in a row without the reading, with a `<` when there is no known one before them. The log gets no line for it. This goes for ZFS, SMART, DISK (each by itself), UNIT, LOGINS, FAIL2BAN, CPU, MEM, GPU and APP; an app’s problem also stays while `apps_dir` is unsafe. The kinds that don’t come from a tool have nothing that could be unknown.
- **What was wrong before** comes from the samples in the server’s file: the newest known one before the unknown ones decides, so every client sees the same, also one that starts now. A sample in which there was nothing to check ends the search, as a good one does. When all twelve are unknown, and for the apps, whose records aren’t in the samples, the client’s own log decides.
- **A reading that isn’t there ends a problem too:** `not_present`, no key, or an `unknown` that `probes_failed` doesn’t name. So does a server whose file is gone from the hub, and an app whose registration is. There is no way to end one by hand: repair the tool, or remove it. For ZFS, a graphics card, a drive or a fail2ban without systemd that was taken out of use on purpose after it had worked, such as a card given to a virtual machine, the CHECK also ends when `/var/lib/stix/answered.<reading>` is deleted (`zfs`, `gpu_util`, `smart`, `fail2ban`). For a drive that was failing that is `collect_vitals.sh --forget-drives`.
- **A server whose file can’t be read ends nothing**, also when this client has no older copy of it: its problems stay until a file can be read. A file that is gone from the hub ends them.
- **With the hub away** the list is the one of the last check, with `reading unknown since`. Of an offline server only OFFLINE is listed, and CLOCK while its file is one from the future.
- **A collector from before 0.1.6** doesn’t say why a reading is unknown. There every `unknown` keeps a problem open, and only a tool that hung raises CHECK.

**How problems combine**

- An **offline** server shows only OFFLINE: its file's values are over 35 minutes old, so problems read from them would be guesses. Its other problems aren’t solved by that: they stay open in the log, without a line in any list or count, and when it reports again they are judged like any other. Only STALE ends, because OFFLINE takes its place. One exception: a file dated in the future keeps its CLOCK line beside OFFLINE until a file with a sane date arrives, because that line says why the file's own time is no help. A **stale** server shows STALE plus the problems in its last file.
- A **file dated in the future** has no age, so the client counts how long it has seen that same date (`~/.cache/stix/.future`, by its own clock). A server that still reports sends a new date each time and stays stale with its CLOCK line. The same date for more than 35 minutes is OFFLINE, however far ahead it is, and also once the clocks have caught up with it. The time in "no vitals for" is then counted from when the date was first seen. Only a file copied in this check starts the count, and a new date starts it afresh. So does a missing or damaged record. The client closed for a night and the same date still there is OFFLINE at once.
- While the **hub's clock can't be read** (its folder is full, or this client's probe file can't be written), ages and future dates are measured with this client's clock and a HUB line says so; everything is judged as usual. If this client's clock is also more than 5 minutes slow, every server that just reported shows as stale with a CLOCK line, until the hub's clock can be read again.
- **MISSING** is judged from the hub's own listing, never from what was copied: a server that was too large, over the limit or not reached is there. While the hub is unreachable, or its listing was too long to read whole, no server becomes missing, and one that was stays so. A client without `expect=` lines never shows it. Each client has its own list, so two clients can differ. On the dashboard a missing server has a row after the servers with a file, by name, for as long as its problem is there: “! no file on the hub”, the same mark as its problem, a dash for everything else. It isn’t counted in the pane’s title or by `stix status`, and there is nothing to open or ping: Enter and `d`, and `p` in the Servers pane, say “NAME has no file on the hub” in the bottom line, until the next key or the start of the next check; in the Problems pane `p` does nothing, as for any problem.
- While the **hub is unreachable**, stix shows HUB plus exactly the problems it showed last time (the open problems in its log, but for those of offline servers), and judges nothing else: it cannot tell a dead server from a dead hub, and re-judging old copies would log changes that never happened. Only HUB appearing and resolving is logged; once the hub is back, normal judging resumes.
- An app's problem lines keep the order the app wrote them in (most serious first); otherwise problems are ordered by kind, then server. Every list of current problems, `stix status` included, has the serious ones (✖) before the warnings (!), each by the level that it has now; in the problem log the order is by kind alone.
- A problem's identity is its kind, its server and a stable subject: the unit name for UNIT, the app and record text for APP, nothing for the others. Changing numbers (load, counts, minutes) are in its detail, not its identity, so the problem log records one appearance and one resolution, not one per fetch. Only SMART can change its level, between a drive that fails and one that only warns, or is gone: then the log gets one more `appeared` line, with the new text and the first start.
- The problem log (`~/.local/state/stix/problems.log`) starts with the line `# stix-problems/1` and holds one tab-separated line per event: UTC time, `appeared` or `resolved`, kind, server, subject (or `-`), detail. The lines stay in the order in which things were noticed; an open problem's line is never rewritten.
- **When a problem began.** For ZFS, SMART, DISK (root and home), UNIT (each unit), LOGINS, FAIL2BAN, CPU, MEM and GPU the `appeared` time comes from the samples in the server's file, so a client that was away doesn't say "since I looked": it is the earliest sample of the unbroken run, ending now, in which the rule's limit is passed. Only the newest 12 samples count, the two hours that the collector keeps. A sample without the value, or more than 15 minutes between two samples, ends the run. The start is exact only when the sample just before the run says that the problem wasn’t there, and is at most 15 minutes older. Otherwise (a gap, an `unknown` or empty value, no older sample) the problem may be older: the time is written with `<=` before it. The Problems pane shows that under SINCE as "<16:40", and an exact start as "16:40", for up to 24 hours, also across midnight; then as "by 26 Dec" and "26 Dec"; the log page as "before 16:40" for today, else "before 26 Dec 2026 16:40". An exported log always has the date. When a problem is raised doesn't change: CPU, MEM and GPU still need every sample of the last 18 minutes, and then began at the first sample over the limit.
  - The time is never earlier than the last time the same problem was resolved, nor later than the check. If the server's clock is more than 5 minutes off, or can't be told, the check's own time is used, as for every other kind. A resolved line always has the check's time.

**Paused servers** (issue 4, since 0.1.7). An admin says on the hub that a server is switched off on purpose (`stix hub pause`); the list is `/var/server-status/paused` (`docs/formats.md`), which every client reads with the reports, so all agree. Servers only: a desktop that is off is no problem anyway.

- A pause hides only silence. Reports in the first hour don't end it, so that there is time to shut the server down; until it is silent it is judged as ever, and its row says "pause set". A report later than that ends the pause.
- Once it is silent it is `paused since …` in place of STALE, OFFLINE or MISSING, and keeps its row in the Servers pane. Its problems at its last report are on its page and listed nowhere else. While one had a problem there is no green tick; nor when all are paused.
- `stix status` counts the paused servers apart and names them; its exit code doesn't change. The log gets one PAUSED line.
- The last list is kept while the hub is away. A list that can't be read, or lines that are wrong or dated ahead, are a HUB line, and hide no OFFLINE.
- An older client shows OFFLINE as before.

**Desktops.** With a `desktop_user=` line in its config a client reads the desktops too, in the same check (`src/desktops.rs`). Without one nothing is different.

- **After the servers.** Their part comes second. The servers are judged, logged and shown before the desktops are asked, so nothing on that side can hold them up or change them. The check lock is let go of by then: the desktops' part has a lock of its own, in their cache, so the servers of another check never wait for it, only another desktops' part does. A listing that hasn't come after 15 seconds is the end of it, because a hub that hangs doesn't get past that; ssh itself gives up on a connection after 10. The copying has 90 seconds, as for the servers: a slow link is no fault of the desktops. So while the desktops' account hangs, a second `stix status` shows the servers at once, but ends only after both desktops' parts, one after the other. When the servers' part didn't reach the hub, the desktops aren't asked. When only the desktops' folder can't be read, or doesn't answer in time, that is a HUB line on their side: `desktops could not be read: REASON`.
- **Silence is no problem.** A desktop is *reporting* when it was heard from within 15 minutes, by the hub's clock; otherwise it was *last seen* at a date. It is never STALE, OFFLINE or MISSING. A file that can't be read is a sign of life too; one dated in the future counts from when this client first saw that date.
- **What is a problem,** while it reports, by the servers' rules: SMART, ZFS, DISK (root and `/home`), UNIT (without the units its own list ignores), CHECK, APP and APPS, CLOCK, UNREADABLE and DUPLICATE. Not CPU, MEM, GPU, LOGINS and FAIL2BAN, nor a CHECK for a tool that keeps failing when only those are asked of it (`journalctl`, `fail2ban-client`, the graphics tools); one that hangs is a CHECK here too. A reading that is unknown keeps its problem, as on a server.
- **The problems of one that doesn't report** are not listed, but stay open in the log: nobody knows that they are solved. They are those of its last report, by the same rules as while it reported, the one about unknown readings included; so a client that never saw it report shows them too. The log has nothing to add but when they began, and what was open before a reading became unknown. Its clock is judged by the date in that report against when the file came, whatever the hub's clock says now. The log gets one `appeared` line for each that it doesn't have yet, with the start from the samples. When it reports again they are judged anew, with the "since" they had. Not seen for 30 days is a mark, no problem. A desktop that `hub forget` removed takes its problems with it.
- **`expect_desktop=NAME`** gives a desktop that never reported a place in the list: "never reported", no problem.
- **Apart from the servers.** A server and a desktop can have the same name. The desktops have a cache of their own (`~/.cache/stix/desktops/`), so also their own bad fetches, machine ids and waits, and DUPLICATE is judged on each side by itself. The log is one file, where a desktop's lines have a mark (`docs/formats.md`). The two parts of different checks can end at the same moment, so whoever writes the log holds one more lock for that, a few milliseconds (`problems.log.lock` beside it). When the log can't be written, or read (a folder in its place, or a file that is no stix log), `stix status` still prints what it found, then says why (`could not write the problem log: …`, `could not read the problem log: …`), and exits 3. The dashboard says under what it found that the check is done, and what is wrong with the log. Without the log a problem began when the samples say.
- **Their page in the dashboard** (`2`, and `1` for the servers; also from the log): Problems and Desktops, as the servers' page without the Hub box; each page keeps its selection, and the header counts the problems of both. "● reporting" or "○ last seen 14 Dec 18:05"; "! 1 problem" for one that had problems then, "! 36 days" after 30 days unseen, "○ never reported" for an expected one without a file. Order: the last heard from first, then those that never reported, by name. "No problems", with its tick, is said only while at least one reports and no silent one had a problem when it was last seen, because nobody knows that it is solved. With such a one the header has "○ 1 silent with a problem" in grey, unless a reporting one has a problem: then the counts of those. The pane says "No problems on desktops that are reporting." and names the silent ones below, and `stix status --desktops` says `no problems on reporting desktops; 1 silent with an open problem: grade01 (2 desktops, 1 reporting)`, five names at most and then "+2 more", and exits 0. While none reports the header has "— none yet" or "— none reporting", and the pane "No desktop has reported yet." or "No desktop is reporting now."; `stix status --desktops` says the same words, names the silent ones with a problem as above, and exits 0. Two lines under the problems say that only reporting desktops are listed, and which others had a problem. The state goes by the time now, so between two checks, or when they fail, a desktop can become "last seen" and its problems leave the list. Its details are the servers' page, with the problems it had when last seen in grey, "ignored" beside the failed units on its list, and no marks on what is no problem on a desktop. When the desktops can't be read the pane says why and keeps the last known list. Without a `desktop_user=` line there is no such page, and `1` and `2` do nothing.
- `stix status` stays about the servers: the same lines and exit codes, also when the desktops can't be read. `stix status --desktops` prints the desktops' problems and exits 0, 1 or 3 by the same meaning; its last line says how many have a file on the hub and how many report. Without a `desktop_user=` line that is "could not check". `stix web` lists both, a desktop as `NAME (desktop)`.

## Hub

The hub needs one user, one folder and one sshd block for the servers, and the same again for the desktops (below); it runs the same collector as every node. The sshd block is the only security addition: a stolen `vitals` key can move files in one folder, but can’t open a shell, see the rest of the hub or change the key list.

| Item | Value |
| --- | --- |
| User | `vitals`, no password, shell `/usr/sbin/nologin` |
| Chroot | `/var/server-status/`, owner `root:vitals`, mode 750 (sshd requires root ownership) |
| Folder | `/var/server-status/files/`, owner `vitals:vitals`, mode 750; the account sees it as `/files` |
| Files | `{hostname}.vitals`, mode 640 or 600, owner `vitals` |
| Keys | `/etc/stix/authorized_keys/vitals`, owner root, mode 644, one line per node or client, each starting `restrict`; only `stix hub add-key` and `stix hub forget` write it |

The sshd block, in `/etc/ssh/sshd_config.d/stix.conf`:

```text
Match User vitals
    AuthorizedKeysFile /etc/stix/authorized_keys/%u
    ChrootDirectory /var/server-status
    ForceCommand internal-sftp -u 0027 -P setstat,lsetstat,mkdir,rmdir,remove,symlink,hardlink,rename,posix-rename
    PasswordAuthentication no
    PermitTTY no
    DisableForwarding yes
    AllowTcpForwarding no
    PermitTunnel no
    X11Forwarding no
```

Why each line matters (security audit, `docs/audits/security-audit-6a085d3.md`): a key list the account owned could be rewritten over SFTP, locking every other machine out (S2), and `hub add-key` running as root in a folder the account controlled could be tricked into overwriting any file (S1). The chroot keeps a stolen key from browsing the hub's world-readable files.

This works with plain `scp` because OpenSSH 9.0 and later, as shipped in 26.04, uses the SFTP protocol for `scp`.

**The desktops' side.** A desktop is monitored as a server is, but it is a machine that people use, carry about and lose, and its key goes with it. So desktops report to an account of their own, and a desktop's key can neither read nor write a server's file, nor a server's key a desktop's.

| Item | Servers | Desktops |
| --- | --- | --- |
| User | `vitals` | `vitals-desktops` |
| Chroot | `/var/server-status/` | `/var/desktop-status/` |
| Folder, seen as `/files` | `/var/server-status/files/` | `/var/desktop-status/files/` |
| Key list | `/etc/stix/authorized_keys/vitals` | `/etc/stix/authorized_keys/vitals-desktops` |
| Whose keys | `node-<host>`, clients | `desktop-<host>`, clients |

Owners, modes and the sshd block are the same but for the names (`stix.conf` has both blocks; `tests/sshd_test.sh` asks sshd itself). A client reads both sides, so its key is in both lists. A machine is a server or a desktop, never both, and its key is no client's: `add-key` refuses a key that is in a list as another kind, in either order, changes nothing, names the label it has there, and gives the command that takes it out.

**A hub that was set up before there were desktops** goes on as it is after the upgrade: servers report and clients read, and `add-key` puts a client's key in the servers' list, as before. For desktops, run `sudo stix setup hub` on it once more: it adds the second account and changes nothing of the first. Then run `stix setup client` again on each client that is to see desktops: its key goes into the second list, and its config gets a `desktop_user=` line, which it doesn't get before that hub has let it in there. A client of 0.1.4 or older works with such a hub, for the servers.

**When the hub's own ssh settings are in the way.** `sshd -t` says only that the settings can be read. So at its end `setup hub` asks sshd what holds for each account (`sshd -T -C user=…`), on each port that it listens on. The names in the answer are read whatever their case: OpenSSH 10.2 writes `forcecommand`, 10.5 (Ubuntu 26.10) `ForceCommand`. An answer that lacks a line which sshd always prints is not read as all well: setup names what is missing and ends with an error, with everything in place, because stix then can't tell how the account stands. It ends with an error, with everything in place, when either account can't log in: an `AllowUsers` or `AllowGroups` without it, a `DenyUsers` or `DenyGroups` with it, no login with an ed25519 key alone, `RefuseConnection`, a `MaxAuthTries` or `MaxSessions` of 0. Nor can it do anything without a `Subsystem sftp` line: sshd then refuses sftp and scp, although the forced command runs in the place of what that line names (`tests/sshd_test.sh` shows it). Setup, the servers and the clients use port 22, so where sshd listens on 22 with others, 22 decides, and another port that keeps an account out is a warning. Where it doesn't listen on 22, one port that lets the account in is enough. And also when either isn't locked in, on any port: another line comes before stix's own for its folder, its key list, the forced command or `PasswordAuthentication no`, the main file doesn't read `sshd_config.d`, or it could forward connections, which needs no command (`AllowTcpForwarding`, `AllowStreamLocalForwarding` or `GatewayPorts` without `DisableForwarding yes`, or `PermitTunnel`). Another line of stix's own that doesn't hold, such as `PermitTTY no`, is a warning that names it, and setup ends well. So is an sshd that doesn't answer. It never changes the admin's own lines. A line that holds for some addresses only (`vitals@10.0.0.*`) counts as letting the account in. sshd is asked for a login from the hub's own address, so an earlier `Match Address` for other addresses isn't seen; the keys that stix adds all carry `restrict`, which holds in any case. Not looked at: `AuthorizedKeysCommand` and `TrustedUserCAKeys`, which can let in keys that are in no list of stix's; `KbdInteractiveAuthentication`; a port that is set in `ssh.socket` alone, because sshd names only those of its own settings (Ubuntu makes the socket's ports from them, never the other way round); and with `UsePAM no`, sshd refuses an account whose password is locked, as these two are made.

**The hub’s own file.** The hub’s collector runs as root and writes locally: `install -o vitals -g vitals -m 640` to `/var/server-status/.{host}.tmp`, then `mv` to `files/{host}.vitals`. The temp file is in the root-owned folder above `files/`, out of the `vitals` account's reach, and on the same filesystem, so the rename is atomic.

## Collector

`collect_vitals.sh` runs as root from `/etc/cron.d/stix` every 10 minutes, because SMART, fail2ban and the full journal need root. It signs in to the hub with its own key, `/etc/stix/node_key`, never root’s personal key.

**Each run**

1. Read `/etc/default/stix`: `STIX_ROLE=hub|node|desktop`, `STIX_HUB_HOST`. A desktop runs as a node does, and delivers to `vitals-desktops`. No file, or one that gives no role: exit quietly, unless `/etc/stix/node_key` is there. Then the settings were lost, exit 1, with one line: without the file, to run `setup node` again; with it, what setup says too, which refuses then: look at the file and put its `STIX_ROLE=` line right, or move it away and run setup again. It is read as 0.1.5 read it (`docs/formats.md`), so a machine that reported goes on reporting. Where that gives no role, but a line was meant to give one, the file never counts as one that isn't there: one line names what is wrong, nothing is sent, exit 1, and the journal gets it once per change of the file. `stix setup` asks the collector (`--settings`), so both go by one rule, and setup changes nothing then. Nor does it with any other file that gives no role on a machine that has `/etc/stix/node_key`: it shows the file, and an admin puts it right or moves it away. A node or desktop with no hub host, or a bad one: refused in the same way, but not by setup, which writes that line anew.
2. `flock -n /run/stix.lock`, so a slow run can’t pile up behind another.
3. Run every check through `run()`, so one failing tool can’t stop the report.
4. Shift the history ring and write the file, ending with `end=1`.
5. Deliver under `timeout 60`:
   - node: `scp -i /etc/stix/node_key -o ConnectTimeout=10 -o BatchMode=yes` to `vitals@hub:/files/{host}.vitals` (IPv6 hubs in brackets);
   - hub: `install` and `mv` as described under Hub.
6. Silent on success; one stderr line on failure, which cron mails.

**A desktop** runs the same collector and sends the same report, with these differences. Which of its readings are problems is for the client to judge.

- **Away from its hub it is silent.** People take a desktop along and switch it off. When the hub can't be reached (the name isn't found, no route, refused, or no answer in time) the run prints nothing, ends with status 75, and the next one tries again. By hand, in a terminal, it says so. Any other failure prints its one line, as on a server: a refused key, another host key, a missing folder. They are told apart by ssh's own words, never by the status alone, which is 255 for all of them: every line that `scp` printed has to be one of those with which ssh says that no connection came about (`ssh: connect to host … port …: No route to host`, `Connection refused`, `Connection timed out`, `Network is unreachable`, `Network is down` or `Host is down`; `ssh: Could not resolve hostname …`; `Connection timed out during banner exchange`), or the line `scp: Connection closed` that follows. One line of any other kind, and it is told. So is a copy that takes over 60 seconds: something answered then.
- **After a day of that its own journal says so:** `no report delivered to the hub since DATE TIME`, under the name `stix`, once a day for as long as it lasts, whatever the reason. No mail, nothing on the screen. A desktop that never delivered counts from its first run, which setup makes. Within one boot the day is counted by the uptime, which goes on during sleep, not by the clock. After another boot the clock is all there is, and it can be wrong until the network sets it, so the first run after a boot tells nothing and the next one goes on by the uptime. When the clock was set in between (more than 5 minutes against the uptime), or a noted time is still to come, the count begins anew, so the line never names a day that wasn’t. The record is `/var/lib/stix/delivered` (`docs/formats.md`); where it can't be written nothing is told, or it would be in every run.
- **`last_login` is the last person at the login screen:** the newest session of class `user` that logind recorded on a graphical screen (type `x11`, `wayland` or `mir`; systemd records the type since version 258, so on 26.04 and 26.10). An SSH login never replaces it, and the login screen's own session (class `greeter`) doesn't count. A remote desktop session counts too, because the record doesn't say what opened it. Only when the journal holds none is it what a server would say, and then `last_login_via=ssh` follows when that login came over SSH: sshd's own line, at most two minutes older, has the process that opened the session, or `last` shows a machine beside a pseudo terminal. A login that neither shows is not marked; a journal that can't be read gives `unknown`. Tested with records in the form of 26.04 and 26.10, made up from systemd's source; **a real login at a login screen isn't tried yet.**
- **`/etc/stix/ignored_units`** names units whose failure is no problem on this machine (`docs/formats.md`). A failed unit on it is left out of `failed_units`, in the history too, and stands in `failed_units_ignored`, so that it can still be seen. When the file can't be trusted or read, every failed unit counts. A server doesn't read that file.

**Web pages.** The report names the programs on the server that have a web page, and its address. It is a directory, never a problem: nothing about it is a CHECK, a line in a mail or an exit code, and stix never opens an address.

- **Which:** Forgejo, Jellyfin, CUPS and Syncthing, and Open WebUI from its snap, when they are installed, running or not. A masked service is left out, and so is a page that is switched off. Another kind of Open WebUI service is `unknown`.
- **Install forms:** each program is recognised in the form that was checked on real machines: Forgejo, Jellyfin, Syncthing and CUPS as Ubuntu (`.deb`) packages, Open WebUI as a snap. Any other form (a Forgejo snap, a container, a manual install) is not listed or is `unknown`, unless it has the same service name and settings file as the package (for Syncthing, the program in cron's `PATH`); the admin adds it to the server's own list.
- **The address** is where the program listens, by its own settings; never a public name from them, and never found by looking for open ports. It is shown only when this server has that address itself (`ip addr`), or when it is a loopback address; any other is `unknown`, a link-local one (`fe80::…`, `169.254.…`) too, since it can be opened on that link only, and so is every address but loopback when the server's own can’t be read. One that listens on all addresses gets the address with which this server reaches the hub, the hub its own. A program behind a proxy shows its listening address until the server's own list says better.
- **The settings** are read with the rights of the account that runs the program (`setpriv`; `runuser` would write into the journal each time), Syncthing's with those of the account whose home they are in. So no account can lead root to a file that it can’t read itself. The account and its group are looked up and checked first, and `setpriv` gets their numbers, never a name, and no other groups. When the account isn’t known or can’t read them, or when a unit names an account that is root, the answer is `unknown`; root never reads them in its place. Only the settings of a service whose unit names no account are read as root, and only where nobody else can write, in every folder above them too. Never through a link, never a fifo, at most 64 KB. These files hold keys and password hashes: only the address leaves the reading, not even into a variable or a command line.
- **Accounts with Syncthing:** only when Syncthing is installed, and only the ordinary accounts (1000 to 59999) in the server's own `/etc/passwd`, whose number the system confirms before the homes are read; the first 20 with settings. An account whose main group is root's is passed over. A home on a network, FUSE or automount file system is passed over, going by the kernel's list of mounts, so that it isn't touched: such a Syncthing is added by hand. The name of the account always stands with it, as `Syncthing (ann)`: the address is what that account's settings say. A long or unusual account name is cut and gets the account's number, `Syncthing (a.very.long.ac~1011)`.
- **Time:** all of it together has 10 seconds, and each step has one or two of its own: a step that hangs is stopped, what it was for is `unknown`, and the others go on. The last three seconds are kept for Syncthing. Each ordinary account takes about 25 ms, with Syncthing settings or without, so 300 take 7 to 8 seconds; when the time runs out, those that were read stay and one line `Syncthing` is `unknown`. Around all of it is one more limit, 3 seconds after those 10: whatever still runs then is ended with all that it started, what was found stays, and the report goes on without waiting any longer than the second or two that this takes. So nothing in the search can hold up the report, a tool or not. The seconds are counted from the time since boot, so setting the clock changes nothing; where that can't be read or stands still, bash's own count takes its place. The check that `stix setup node` makes of the server's own list has the same limit.
- **The server's own list**, `/etc/stix/web_addresses`, corrects, adds and hides (`docs/formats.md`). It may name any address.
- **Tools:** `systemctl show` (which services, their account and command line), `getent` (accounts, the hub's name), `ip addr` and `ip route get`, `snap get`, `setpriv`, `dd`, and `systemd-cat` for the journal line about that list.

**Fixes to make in `scripts/collect_vitals.sh`**

| Area | Change |
| --- | --- |
| Config | Source `/etc/default/stix`; add `STIX_ROLE` |
| Delivery | `-i` node key, `flock`, `timeout`; hub path via `install` + `mv` |
| File | Add the history ring and block, then `end=1`; rename `cpu_pct` to `load_pct` |
| last\_login | Print the time field, not the host; skip blank lines |
| last\_upgrade | Only entries with `Upgrade:`; parse as local time, print UTC; `unknown` when empty |
| ZFS | “no pools available” → `not_present` |
| fail2ban | `unknown` when `fail2ban-client` can’t run; value `banned N` |
| SMART | Use the full `smartctl --scan` line so the `-d` type is kept |
| ips | Put `wg*` addresses first |
| GPU | Highest value across all GPUs |
| Header | Update the key list in the comment |

**Readings that could not be taken** are `unknown`, never "all is well":

- **SMART:** each drive that `smartctl --scan` lists is judged by itself. One that fails gives `warning`, whatever the others say. One without SMART, with SMART switched off, or that smartctl has no way to ask (an unknown USB bridge, a packet device, a drive behind a RAID controller that wants another `-d`) says nothing. Any other error counts only for a drive that has given a verdict on this machine before: then `smart` is unknown, nothing is kept for the day, and the next run asks again. Without an earlier verdict the drive is passed over, because nothing tells whether it ever had one to give. `not_present` means that no drive has told anything. A SAS drive that gives a warning but doesn't say that it will fail, such as its temperature, gives `warning` with the key `smart_warning`, unless another one is failing, or doesn't answer: then `smart` is unknown, because that one may be worse, and the CHECK says to look. A word that isn't known is no verdict: unknown.
  - **Which drives have told** is noted in `answered.smart`, by all their links in `/dev/disk/by-id`, because sda can be another drive after a reboot; by the name only where there is no link, or for a drive behind a controller. Drives that never told are noted too, so that a new one can be told from them. A drive that `--scan` doesn't list stays noted for 30 days: a dying drive often goes and comes back unreadable. The order of things is noted in rounds, and the 30 days are days on which there was a round, because a clock can be wrong. None of it goes into the report.
  - **A failing drive that gets worse stays a problem.** Only a verdict ends what a drive said last. While it is listed without one (an error, "no SMART", a hang) it counts as failing, and every run asks again. So does a drive that never gave a verdict, has no name in `/dev/disk/by-id` and came when a failing one went or later: that one can have lost its links. A failing drive that is listed again without an answer is `warning`, not a kept “gone”. A drive with a name of its own is another drive.
  - **A failing drive that is gone** from `--scan` is `warning` with `smart_last_seen`, unless another drive is failing, or gives no answer (then `smart` is unknown). Each failing drive that isn’t listed needs a drive of its own that accounts for it: one that came after the failing began, also when that was before the failing one went, and that has given a verdict. A drive that came in the round in which a known good one went is no new one: perhaps only its name changed. Nor does a new one count while another new one gives no answer. Else it is `a drive that was failing is gone` (yellow) until the drive is back and well, for 30 days at most, or until an admin ends it: `collect_vitals.sh --forget-drives`. Until then every run looks at `--scan`, and asks the drives when one is there that wasn't. A drive that was replaced and is listed again counts as failing until it gives a verdict, and its failing begins anew: only a drive that comes after that accounts for it.
  - **After an upgrade from 0.1.5** a kept `warning` counts as a failing drive that nobody can name (`?`). It can be any listed drive that hasn’t given a verdict since. While such a drive is listed it is `a drive reports a SMART failure` for 30 days, and from then on `a listed drive may be failing` (yellow, `smart_unsure`), for as long as such a drive is listed; it never becomes healthy by itself, and the drives are then asked once a day again. When every listed drive has given a good verdict, it is gone, as above. When the first verdict of a drive that was there at the upgrade is that it fails, that is the one. The same goes for marks that were damaged, emptied or deleted while the kept result is a `warning` for a failing drive, so deleting them ends nothing.
  - **`--forget-drives`** asks the drives first, under the collector’s lock, so one taken out a minute ago is gone. It forgets the failing drives that are gone, and the one without a name, says what it did, and names every listed drive without a verdict. A drive that has said itself that it is failing and is listed stays, and so does one that a listed drive without a name can be. The server’s page shows the command under `a drive that was failing is gone`, `a listed drive may be failing` and the failure that comes from a drive nobody noted.
  - **A full disk:** the marks are replaced whole or not at all, and the day’s result is kept only together with them. `--forget-drives` writes the marks first; when that fails nothing has changed, and it says so with the reason.
  - **Not an ordinary file** of at most 1 MB in the place of `answered.smart`, or of `answered.gpu_util`: it isn't read, and is replaced.
  - **Not noticed:** a drive that couldn't be read from the start, or that broke before the first run with this version.
- **Journal:** `journalctl` leaves out a file that is cut off or damaged, that a newer systemd wrote, or that it can't open, says so on stderr, and ends well. When such a file was written to in the last hour, `failed_logins` is unknown. `sudo_recent`, and `last_login` from the journal, are unknown when it is newer than the newest record found. An older one changes nothing. A folder of the journal that can't be opened always counts: its time says nothing about the files in it.
- **fail2ban:** an answer without its `Jail list:` or a jail's `Currently banned:` is none. No jails at all is `banned 0`.
- **NVIDIA:** each card is judged by itself. `nvidia-smi` must tell the use of every card that has told it before on this machine and that the driver still has (`/proc/driver/nvidia/gpus`). One that never did can be left out on purpose, and the others decide. `answered.gpu_util` holds the cards by their place on the PCI bus. The exit status doesn't count: it can end with an error after telling all.

**Tests:** `shellcheck` clean, and one sample output file per state (healthy, every problem, every `unknown`) saved to `tests/fixtures/` for the client’s tests.

## Client

The client copies the hub folder every 10 minutes while open, and on `r`, then rebuilds the screen from those files alone. The ten minutes go by the computer's clock, so time asleep counts: a check that was missed during a sleep starts at the wake-up, and only one. When the check after a sleep finds no way to the hub (no network, no name, no answer in time, a broken connection; not a refused login), one more follows a minute later; until then the screen stays as before the sleep, and only that try logs a failure. `r` checks at once. `stix status` has no second try. A clock that is set back doesn't stop the checks (`tui/schedule.rs`). Because history is in the files, every client shows the same problems; only the appeared/resolved log is per client. Its start times come from the samples where they can (see "How problems combine"), so they mostly agree too; what appeared and went while a client was away is not in its log.

- **Fetch:** two `sftp -b` sessions with the client's key, sharing one 90-second limit. The first runs `ls -ln /files` and writes and reads back the client's probe file `/files/.clock-<host>-<user>` (its time is the hub's clock). The second runs one `-get -p` per file into `~/.cache/stix/.incoming.<pid>/`, only for regular files with a safe name and a listed size of at most 64 KB, at most 500 of them, never a wildcard: any key holder can make a file of any size. It runs at about 1 MB/s (`sftp -l 8000`), so a file that grows while it is copied fills at most about 90 MB, and 500 files of the largest size take about 33 seconds. Order: first the servers whose turn never came last time, the longest without a copy ahead; then the others; then those that arrived bad; then the one that was being copied when the time ran out; last those that were too large, or grew past the limit while they were copied, until they have been copied whole. So on a link too slow for all of them a different part is copied each time, and every server gets its turn. A larger file is not copied and is a bad fetch for that server ("file larger than 65536 bytes"). If the limit passes during the second session the hub is not called unreachable: the files that arrived whole are used, the one being copied is dropped (a bad fetch only if it had grown past 64 KB), and one HUB line says how many are missing ("fetch did not finish: 11 of 12 servers not copied"; one problem in the log, whatever the numbers). A server whose turn never came, or whose file was cut off, is not judged, like one over the 500 limit, for about half an hour (see Limits): its copy is old only because of the link. Nothing over 64 KB or unfinished leaves that folder, which is removed after every check, or by the next one, after a signal. Leaving the dashboard stops an sftp that still runs. A signal (TERM, HUP, INT or QUIT, so also Ctrl-C on `stix status` and a closed terminal window) stops it too, and stix then ends by that signal. Only after KILL does sftp run on to its own end, but only into the folder of that process, which a later check removes. Decided by sftp's exit code and what arrived, never by its message text: exit 255 is HUB "unreachable", exit 1 is HUB "folder can't be read" (missing or unreadable), and in both cases the cache stays as it was. A file the hub lists but that can't be copied is a bad fetch for that server only (UNREADABLE after two). One check runs at a time per user (a lock; the desktops' part has its own), so the dashboard and a cron `stix status` never collide. A check waits for another one for longer than a check that is all right can take, however slow the link: 90 seconds of copying, 1 second each for what the two sftp runs leave behind and for stopping them, and 30 for this computer's own disk, so 124. Its own 90 seconds begin when it has the lock. If one check holds it for longer, that stix hangs: "could not check: another stix hangs: the check of process 1234 has not ended in 124 s", exit 3, and nothing is judged or logged. That process is never signalled. Others that take turns don't count as one: each check writes a line of its own into the lock file. The lock has no queue, so with many dashboards at once some wait their turn for longer. sftp's output may stay open for one second after sftp has ended, should something it started live on: then what arrived is used.
- **Limits** on what a server's file can make the client do: at most 16 apps, 5 records each, records cut to 120 characters, 20 failed units (the rest in one line), 64 KB per file, 500 servers per fetch (those the client has a good copy of first, then the rest by name; one HUB line says how many were not copied). A server passed over, by this limit or by the time limit, is not judged: it keeps the state and problems shown last time, and nothing is logged for it. Once checks have missed it for 30 minutes it is judged by the age of its copy again, so servers past the 500 limit show OFFLINE after about half an hour; the HUB line stays. A copy taken in whole ends the 30 minutes, and more than 20 minutes without a check start them afresh: after a night off, an old copy means nothing yet. The problem log is shortened past 1 MB, keeping every open problem and the newest lines, of which the desktops get at most half.
- **Parse:** split on the first `=`; a file without `end=1` or a required key keeps the previous copy; strip control characters again before drawing.
- **Web pages** (`src/web.rs`): a list on the server’s page, under its readings, and in `stix web`. The limits of the contract are checked again: an entry that breaks one is left out, and a note that this client doesn’t know is ignored. On the server's page an address stays on one line: scheme, host and port stand there whole, or `address too long to show` does; where the line is too narrow the note is left out first, then the end of the path, with a `…`. `stix web` always prints the whole address. Both sides test the form of names and addresses with the same list, `tests/fixtures/web_pages.txt`. stix never opens an address.
- **Judge:** state and problems by the rules above, in `status.rs` and `status/`, unit-tested against `tests/fixtures/`.
- **Draw:** screens and keys as in the mockups (`docs/mockups/stix.md`), in the colours and with the marks of rulebook §20. What the screens say for a stored value is one table (`src/tui/words.rs`). Screens write dates as 27 Dec 2026; files, the exported log and command output as 2026-12-27. `p` pings the first IP, now the WireGuard address.


| Local path | Holds |
| --- | --- |
| `~/.config/stix/config` | hub address, and the servers to expect (`expect=<server>`, optional) |
| `~/.config/stix/id_ed25519` | this client’s key |
| `~/.cache/stix/` | last fetched files; mode 700, as they say who logs in where |
| `~/.local/state/stix/problems.log` | appeared/resolved log (Clear and Export act on it); mode 600, like an export, in a folder of mode 700 |

Code layout follows `docs/coding-rulebook.md` §2. `stix status` prints the current problems and exits non-zero if there are any (rulebook §20). Its last line counts them and the servers with a file on the hub, copied or not, `2 problems (3 servers)`, so a missing server is noticed; with the hub unreachable there is no count. `stix web [NAME]` lists the web pages that the servers and the desktops report, one line each: machine, name, address, when it was reported, and a note. It is no check: it copies the reports under the same locks and limits, but judges nothing and leaves the problem log, the cached copies and their records (bad fetches, machine ids, the order of copying) as they are. No problem changes its exit code: 0 when it listed, also with nothing to list, which a line says; 1 without a readable report of that name, and when the hub gave nothing of the servers or of the desktops; then that part is from the last reports.

## Setup commands

Each machine is set up where it stands. Passwords are only ever typed into `ssh` and `sudo` prompts, never into stix. Every command is safe to run again.

| Command | Run on | Does |
| --- | --- | --- |
| `sudo stix setup hub` | hub | creates `vitals`, the chroot `/var/server-status` with `files/` inside, and an empty root-owned `/etc/stix/authorized_keys/vitals`, and the same for `vitals-desktops`; what is there already stays, keys and files too; writes `stix.conf`, checks it with `sshd -t` (and puts the old one back if that fails), reloads sshd; sets `STIX_ROLE=hub`; runs the collector once; prints the hub's host key fingerprint; ends with an error when the hub's ssh settings keep one of the accounts out or don't lock it in (see Hub) |
| `sudo stix setup node` | each node | asks for the hub address and an admin user there; fetches the hub's host key and asks you to confirm its fingerprint; saves it to `/etc/stix/known_hosts`; creates `/etc/stix/node_key`; registers it on the hub; sets `STIX_ROLE=node` and `STIX_HUB_HOST`; says how to switch off the service of smartmontools, when that has failed and `smartctl` says for certain that no disk here has SMART (setup doesn’t do it itself); runs the collector once to prove delivery; refuses on the hub and on a desktop, and there names the steps to change over |
| `sudo stix setup desktop` | each desktop | as `setup node`, with the label `desktop-<host>` and `STIX_ROLE=desktop`; refuses on the hub and on a server, and there names the steps to change over: take away `/etc/default/stix`, `hub forget` on the hub, set up again |
| `stix setup client` | each client, as your normal user | the same, with the key, `known_hosts` and `config` in `~/.config/stix/`; ends with a test pull into `~/.cache/stix/`; adds `desktop_user=vitals-desktops` once the hub lets its key in there; run again it changes only the `hub=`, `user=` and `desktop_user=` lines, where they stand, or stops before it changes anything: at a line it doesn’t know, or at a config that is a pipe, a device, a folder with something in it, or a link to anything but the user’s own file, in a folder they can write. A link to such a file stays, and the file behind it is written. `stix status` and the dashboard refuse the same things in the same words, with two differences, because they only read: the folder doesn’t matter, and the file behind a link may also be root’s, for a config that is managed centrally |
| `sudo stix hub add-key '<key>' <label>` | hub | adds or replaces one `restrict` line in the key list of the side it is for, by the label; a client's in both |
| `sudo stix hub forget <name>` | hub | ends a server's pause, removes the file and the key of a retired server or desktop, so it drops off every client and can't report again; when both have the name it changes nothing and asks for `--server` or `--desktop`; refuses the hub's own name, and a name that looks like a key's label (`node-red`) unless one of the two is given |
| `sudo stix hub pause <name>` | hub | says that a server is switched off on purpose (see "Paused servers"); refuses the hub, a desktop, and a server whose last report is dated so far ahead that the pause would end at once; warns about a name with no report and no key |
| `sudo stix hub resume <name>` | hub | ends a pause now |
| `sudo stix hub paused` | hub | lists the paused servers |

Options for `setup node`, `setup desktop` and `setup client`: `--hub ADDR`, `--admin USER`, `--fingerprint SHA256:…` (confirms the host key without a prompt) and `--no-ssh` (skips registering and prints the `add-key` command to run on the hub instead, for when the admin login can't be reached from this machine). After that a client runs setup once more: before its key is on the hub it can't see whether the hub takes desktops, and doesn't try.

**Registering a key** runs `ssh -t admin@hub sudo stix hub add-key 'ssh-ed25519 AAAA…' node-<host>` (or `desktop-<host>`, or `client-<host>-<user>`, so two users on one machine keep their own keys). `add-key` takes no other labels. `ssh` asks for the admin password and `sudo` may ask again; stix never sees either. On the hub, `add-key` accepts only one well-formed ed25519 key and a label of `[A-Za-z0-9._-]`, and writes `restrict ssh-ed25519 AAAA… stix:<label>`, replacing any older line with the same label or the same key.

**The hub's host key** comes from `ssh-keyscan`, is shown as a fingerprint to compare with the one `setup hub` printed, and is saved only after you confirm it. The collector and the client then use `StrictHostKeyChecking=yes` against that file, so a spoofed hub is refused instead of trusted on first contact.

**Installing from git** (development; it refuses to run over the package): `scripts/install-from-git.sh` builds with `cargo` and installs `/usr/bin/stix`, `/usr/lib/stix/collect_vitals.sh`, `/etc/cron.d/stix` and an empty `/etc/default/stix`, the same paths the package will use.

## Packaging and releasing

One package, `stix`, for every role. Since 27 December 2026 packages are built on the owner's package server. Its archive has two parts: an experimental component, for the nightly builds, and a stable component, for releases. Neither is a branch of this repository. 0.1.5, released on 28 December 2026, is the first version in the archive's stable component, for Ubuntu 26.04 (resolute) and 26.10 (stonking). It also goes to Launchpad, `ppa:odofad/stable`, which has 0.1.4 and stays a valid way to install. The nightly and the stable build are both for 26.04 and 26.10, so the package must build and pass its tests on both. Every machine gets the binary, the script and the cron file; the cron job does nothing until `stix setup` sets a role.

| Field | Value |
| --- | --- |
| Source format | `3.0 (quilt)`, `dh $@`, like `resolve-sync` |
| Architecture | `any` (Rust binary) |
| Depends | `openssh-client`, `cron`, `iproute2`, `procps` (Recommends `iputils-ping`, `smartmontools`). The collector also uses `flock`, `runuser` and `setsid` from `util-linux`, which every Ubuntu has, and `awk`, which the base system provides as `mawk`; it must run with `gawk` too |
| Build-Depends | `debhelper-compat (= 13)`, `rustc (>= 1.89)`, `cargo` (the series' default toolchain), and for the tests `procps`, `bsdutils`, `openssh-client`, `openssh-sftp-server` |
| Installs | `/usr/bin/stix`, `/usr/lib/stix/collect_vitals.sh`, `/etc/cron.d/stix` (not `/etc/default/stix`: setup writes it) |

The maintainer's detail (files, build stamp, tests, dependencies, purge) is in `docs/packaging.md`.

The package build uses no network for crates (`cargo build --release --offline --locked`), so they are vendored into the source when the package server makes the orig tarball. `rust-version` is 1.89 with ratatui 0.30, the same as Magvault; the build uses each release's default `rustc` and `cargo` (rulebook §1).

**Each release**

Nothing goes into the archive's stable component before the testbed has passed the same code from the experimental one.

1. On `dev2`, set the next release candidate, for example `0.1.6-rc.1`, in `Cargo.toml` and `Cargo.lock`, `0.1.6~rc1-1~resolute1` in `debian/changelog`, and `STIX_COMMIT` and `STIX_COMMIT_DATE` in `debian/rules`. Merge `dev2` into `dev`. The nightly builds it for both Ubuntu releases and publishes it to the experimental component.
2. The testbed installs that build from the experimental component and runs its checks (`docs/packaging.md`), an upgrade from the version before among them. If something fails: fix it on `dev2` and go back to step 1 with the next candidate.
3. When they pass, set the release version (`0.1.6`, `0.1.6-1~resolute1`) in the same places on `dev2`, with no other change but the changelogs. Merge `dev2` into `dev` and publish the `main` branch from it (`DEVELOPMENT.md`).
4. The maintainer starts the stable build on the package server, by hand; nothing else starts it. It builds this repository's `main` branch for 26.04 (resolute) and 26.10 (stonking), and publishes to the archive's stable component only if both builds succeed.
5. A short check of that exact package, about ten minutes and not a test round, on one test VM of each release (26.04 and 26.10): install it from the stable component, see that the version in `stix about` is the release's, run the collector once and `stix status` once, and see that the upgrade from the previous stable version works (P6-01 in `docs/test-plan.md`). If any of it fails, tell the owner at once: real machines can already see the package.
6. Real machines upgrade.
7. Tag the commit, e.g. `debian/0.1.2-1`.

**Vendoring** is part of the package server's build: it runs `cargo vendor --locked` when it makes the orig tarball, for the nightly and for a release. Nobody vendors by hand, except for a build by hand (`docs/packaging.md`).

**Launchpad.** Releases since 0.1.5 also go to `ppa:odofad/stable`. That upload is made for the maintainer and isn't one of the steps here. A machine that has stix from Launchpad can stay there. Or it moves to the owner's archive: remove the Launchpad source (`sudo add-apt-repository --remove ppa:odofad/stable`), add the archive with its key as in the README, then `sudo apt update` and `sudo apt install stix`. The settings and the history stay, as with any upgrade.

**The nightly** (since 27 Dec 2026)

A timer outside this repository clones `dev` every night, builds it for resolute and stonking and
publishes it to the archive's experimental component only. It builds only when `dev` has
moved since the last nightly that worked.

- What goes into `dev` must build as a package, with every test.
- A package whose version is there already is not replaced: the build isn't published, and is
  tried again the next night. A merge into `dev` that should reach the experimental component needs a higher version in the places of step 1: `0.1.6-rc.1` in `Cargo.toml` and
  `Cargo.lock`, `0.1.6~rc1-1~resolute1` in `debian/changelog`, then `rc.2` and so on. For apt all
  of them are higher than `0.1.5-1~resolute1` and lower than `0.1.6-1~resolute1`.

To install the released version on a new machine: the owner's archive (https://ppa.painteddog.tv, component `main`, which is the stable one and not this repository's `main` branch) or Launchpad, both as in the README and the help, then the matching `stix setup` command. If any machine is ARM, turn on arm64 in the PPA’s build settings first.

## Build phases

The file format and the collector come first because everything else reads them; the setup commands come before the TUI because you need them to put real nodes on the hub. Until phase 6, machines run a build from git (`scripts/install-from-git.sh`); the `.deb` is built once the code is settled. No dates are set: a phase ends when its gate passes.

```text
1. Collector fixes, history, end=1        gate: shellcheck clean, fixtures for every state
2. Hub: vitals user and SFTP lock-down    gate: a node key copies files but gets no shell
3. Setup commands, built from git         gate: hub and 2 nodes report for 24 h, no gaps
4. Client core: parse, state, problems    gate: fixture tests pass for every problem type
5. TUI screens and keys                   gate: matches the mockups, runs on the live hub
6. Package and release                    gate: the stable .deb on every machine
```

Phase 4 can start alongside phase 3 once the phase 1 fixtures exist.

The reports named `docs/tests/…` below are now in the private `odofad/test-evidence` repo, under `Vitalstatistix/docs/tests/`.

**Between phases 3 and 4: app health.** Programs such as Magvault report their own health through a health file that the collector reads (`docs/app-health.md`, locked 18 December 2026). The collector part and its tests are written; the APP and APPS rules are part of phase 4. Its testbed steps run after the phase 3 soak (`docs/test-bot.md`, app health).

### Phase 1 · Collector and file contract

- [x] Source `/etc/default/stix`; handle no role, `node` and `hub`
- [x] `schema=1` first line; history ring in `/var/lib/stix/history`, history block, `end=1`
- [x] Rename `cpu_pct` to `load_pct`
- [x] Fix `last_login`, `last_upgrade`, ZFS no-pools, fail2ban without root, SMART `-d`, `wg*` first, GPU max
- [x] `flock`, `timeout`, `-i` node key, hub `install` + `mv`
- [x] Save fixture files to `tests/fixtures/`
- [x] **Gate:** `shellcheck` clean; fixtures cover healthy, each problem and each `unknown`; runs on `{HUB}` and `{SERVER1}` (both 26.04). Passed 2026-12-17 at `8bf6b48`: `docs/tests/phase1-8bf6b48-20261217.md`

### Phase 2 · Hub lock-down

- [x] Create `vitals` (nologin, no password) and `/var/server-status` (750)
- [x] Add `/etc/ssh/sshd_config.d/stix.conf`; `sshd -t`; reload
- [x] Add one node key and one client key by hand, with `restrict`
- [x] **Gate:** the node key can `scp` a file in; `ssh vitals@hub` gets no shell; the client key can copy the folder out. Passed 2026-12-18 at `fb66dd1`: `docs/tests/phase2-fb66dd1-20261218.md`

### Phase 3 · Setup commands, built from git

- [x] Cargo project as rulebook §1–§2 (no dependencies yet; ratatui arrives in phase 5)
- [x] `stix setup hub`, `stix setup node`, `stix setup client`, `stix hub add-key` (no TUI yet)
- [x] `scripts/install-from-git.sh`: build and install the binary, collector, cron file and `/etc/default/stix` where the package will put them
- [x] Set up `{HUB}`, both servers and the client from clean VMs with the git build
- [x] **Gate:** setup tests pass; hub and both servers report every 10 minutes for 24 hours with no gap over 15 minutes. Passed 2026-12-19, 14/14 at `1548461` (`docs/tests/phase3-1548461-20261218.md`; longest soak gap 783 s); stdin fix retested at `db12c8f`

### Phase 4 · Client core

- [x] Fetch, keeping the last copy on failure (`fetch.rs`; built with `scp -p`, since replaced by `sftp`, see Client)
- [x] Parser with `end=1` and required-key checks (`vitals.rs`)
- [x] State rules (15 / 35 minutes) and every problem rule, including APP, APPS and HUB (`status.rs`, `status/`)
- [x] Appeared/resolved log in `~/.local/state/stix/` (`problemlog.rs`)
- [x] `stix status`: the same answer as text; exit 0 none, 1 problems, 3 could not check
- [x] Fixes from the first run (`docs/tests/phase4-c77c696-20261219.md`): an unreachable hub shows the last shown problems and logs only HUB; app lines keep the app's order; `scp` runs without `-q`, so errors carry ssh's reason
- [x] **Gate:** unit tests pass for every fixture and every problem type, and `stix status` passes P4-01 to P4-10 on the testbed. Passed 2026-12-19: 10/10 at `c77c696` (`docs/tests/phase4-c77c696-20261219.md`), fixes retested 4/4 at `6a085d3` (P4-01, P2-08, P4-06, P4-10; `docs/tests/phase4-retest-6a085d3-20261219.md`)

### Security audit (between phases 4 and 5)

- [x] Independent audit at `6a085d3`: `docs/audits/security-audit-6a085d3.md`
- [x] Fixes: root-owned key list, chrooted `vitals` account, safe temp writes, `sudo_recent` without command lines, stricter host check, smaller items (see the audit's Response table)
- [x] **Gate:** "Security fix retest" in `docs/test-bot.md` passes (upgrade in place, confinement, fresh setup P3-01 to P3-13). Passed 2026-12-19 at `7378f92`: A 3/3, B 5/5, C 13/13 (`docs/tests/security-7378f92-20261219.md`)

### Phase 5 · TUI

- [x] Dashboard: header, hub block, Problems, Servers (`src/tui/`; checks run in a background thread; below 120×36 it says so)
- [x] The desktops' page, `1` and `2` (`src/tui/desktops.rs`; see "Desktops")
- [x] Splash: the first screen, 3 seconds over the real start, once per login of the user; any key skips it and does nothing else, but Ctrl-C quits (`src/tui/splash.rs`)
- [x] TERM, HUP, INT and QUIT end the dashboard properly: the tools of its check are stopped, the terminal is as before, and the exit status says which signal it was. Should it be stuck, a second signal more than a second later ends it at once, and otherwise 5 seconds do; the terminal’s settings are put back first also then (`src/signals.rs`)
- [x] The same signals end `stix status`, and the test fetch at the end of `stix setup client`, with their sftp; the rest of setup is ended as before, on the spot. Ctrl-C while setup adds the key on the hub also stops that ssh, because the terminal signals both; running setup again puts it right. After `kill` of stix alone, that ssh finishes
- [x] Detail, full log with Clear (keeps open problems) and Export, ping overlay, help (F1: `share/help.txt`) with an About page (`a`, as Magvault; also `stix about`; both show the logo)
- [x] Readings from before (a server that is offline, can't be read or was left out) are grey on its page, under "as of its last report, <time>"; the state of one that can't be read is `✖ unreadable` there, in the Servers pane and in the Hub box, unless it is offline; its page also says when its newest file arrived
- [x] Auto-refresh every 10 minutes (and `r`; checks run in the background)
- [x] Mockups drawn by the code (`src/tui/mockups.rs`); a test fails when `docs/mockups/stix.md` and the screens differ
- [x] **Gate:** matches the mockups at 120×36 and 150×42 and runs against the live hub (P5-01 to P5-11, `docs/test-plan.md`). Passed 2026-12-19: P5-02 to P5-11 at `9eb53f3` (`docs/tests/phase5-9eb53f3-20261219.md`); P5-01 failed there on the About mockup depending on the build's commit string, fixed and passed with P5-02 at `ac17eb7` (`docs/tests/phase5-retest-ac17eb7-20261219.md`)

### Small additions before packaging

- [x] DISK (root disk ≥ 90 %) and CLOCK (server clock more than 5 minutes from the hub's) problems, client rules only
- [x] Optional `machine_id` key (schema stays 1) and the DUPLICATE problem
- [x] `sudo stix hub forget <name>` for retired servers
- [x] **Gate:** the testbed run in `docs/test-bot.md`, "Small additions". Passed 2026-12-19 at `8186a05`, SA-01 to SA-06 (`docs/tests/small-additions-8186a05-20261219.md`)

### Phase 6 · Package and release

- [x] `debian/` folder: control, rules, changelog, cron file, docs and app-health examples, as `docs/packaging.md` (built by the maintainer)
- [x] `cargo vendor`; offline build passes with resolute's `rustc` (0.1.0 to 0.1.2 built on Launchpad)
- [x] Upload to `ppa:odofad/stable` (0.1.0-1, 0.1.1-1, 0.1.2-1, 0.1.4-1; 0.1.3-1 was packaged at `8cb75cf` and has no test report from stable); each build tested on the testbed from stable before real machines take it
- [x] 0.1.3 from git: the regression and MU-01 to MU-25 at `a6e7af1` found corrupted uploads (`docs/tests/release-0.1.3-a6e7af1-20261220.md`); fixed and retested at `55332fc` (`docs/tests/fsetstat-retest-55332fc-20261220.md`)
- [x] 0.1.3 from stable: replaced by the 0.1.4 run below, which made the same three checks
- [x] 0.1.4: the open findings from the `a6e7af1` run fixed (MU-03, MU-08, MU-09, MU-10, MU-17, MU-24 and the CPU rule, now judged by time); its testbed run is MU-03, 08, 09, 10, 17, 24 and 26
- [x] 0.1.4 from stable (`0.1.4-1~resolute1`, packaged at `a07e612`): the upgrade from 0.1.2 on all four testbed machines, a cron soak of 2 h 10 min (42 of 42 reports valid), the hub restrictions and a quick pass of the dashboard and `stix status`. Passed 2026-12-20 (`docs/tests/release-0.1.4-b6a833c-20261220.md`). Not covered there: a fresh install of the package and the 24-hour soak
- [x] Tag the packaging commits: `debian/0.1.1-1` to `debian/0.1.4-1` (0.1.0-1 has no tag)
- [x] 0.1.5~rc1: the nightly of 28 December 2026 built it from `dev` (`7a336a1`) for 26.04 and 26.10 and published both to the experimental component; both installed cleanly
- [x] 0.1.5: released on 28 December 2026. `dev` at `2ba104e`, the `main` branch at `824e4ae`; `0.1.5-1~resolute1` and `0.1.5-1~stonking1` are in the archive's stable component, the first stable build there
- [x] 0.1.5 on Launchpad: published in `ppa:odofad/stable` on 28 December 2026, for 26.04 and 26.10
- [x] 0.1.5: the short check of the stable package (P6-01), with the upgrade from 0.1.4, on 26.04 and 26.10. Passed 2026-12-28 (`Vitalstatistix/2026-12-28_stable_0.1.5/REPORT.md` in the `odofad/test-evidence` repo)
- [x] 0.1.5: the tag `debian/0.1.5-1` (`04ed93f`)
- [x] 0.1.6~rc1: in `dev` since 29 December 2026 (`fd76c55`). The candidate passed its test round on all five testbed VMs (`Vitalstatistix/2026-12-29_0.1.6_full_round/` in the `odofad/test-evidence` repo, with `REPORT_release_candidate.md`)
- [x] 0.1.6~rc1: the nightly built it for 26.04 and 26.10 into the experimental component, and that package passed its check over the stable 0.1.5 on 30 December 2026 (`Vitalstatistix/2026-12-30_0.1.6_published_package/REPORT.md`, test-evidence pull request 8)
- [x] 0.1.6: released. `dev` at `ea8c6c6`, the `main` branch at `7d194f8` (30 December 2026); `0.1.6-1~resolute1` and `0.1.6-1~stonking1` are in the archive's stable component (seen there on 1 January 2027)
- [x] 0.1.6 on Launchpad: published in `ppa:odofad/stable` on 30 December 2026, for 26.04 and 26.10
- [ ] 0.1.6: the short check of the stable package (P6-01), on 26.04 and 26.10
- [ ] 0.1.6: the tag `debian/0.1.6-1`
- [ ] Install on every machine
- [ ] **Gate:** every machine runs the stable `.deb` and reports

## Deferred work and accepted risks

These wait until v1 has run on real machines; none blocks the build.

| Deferred | Why it waits |
| --- | --- |
| Remote `stix install node` from a client | Setting up each node on the node itself works and needs no remote-install code |
| Separate read-only account for clients | Every client is the owner's own machine |
| One hub account per node | Only matters if a node is compromised |
| Alert outside the TUI (ntfy or email) | Nothing notices a dead hub unless a client is open; add once v1 is stable (`stix status` already gives the answer as an exit code) |
| bats tests for the collector | `shellcheck` plus fixtures cover phase 1 |
| Per-server expected-offline state (issue 4) | No longer deferred: accepted by the owner on 2 January 2027 and built for 0.1.7 as a `paused` state set on the hub (see Client, "Paused servers"). It never hides a server from the Servers pane |

**Accepted risks**

- Anyone holding a `vitals` key can end a pause, or keep one going, by writing under that server's name (a newer file ends it; one with an old time doesn't). They can't begin one: the list is root's.
- Rarely stix takes a drive that was already there for a failing drive's replacement, and reads healthy while the failing drive is missing. It takes a second drive that changes its name, stays silent and gives its first verdict just when the failing one is taken out. In 240,000 made-up histories, with up to three drive changes a day, 17 reports were wrongly healthy (9 in another run: about 1 in 14,000 to 27,000). 0.1.6 has it too; 0.1.5 was wrong in about 23% of such histories. There are no figures from real machines.
- A server that checks don't get to copy keeps the state and problems it was last shown with for up to 30 minutes, with a HUB line. One that was never copied is not in the list at all: only that line's count tells of it. After that a server that is fine can show STALE or OFFLINE: on a link so slow that its turn comes less than every half hour, or past the 500 limit (it passes over the same ones each time).
- A client that checks less often than every 20 minutes, such as an hourly cron `stix status`, never reaches those 30 minutes: a server missed at every check keeps its last shown state. The HUB line and exit code 1 are the sign.
- Anyone holding a `vitals` key, from any node or client, can read or overwrite any node’s file. They can’t delete, rename or link files, make folders, or change a file’s permissions or times except while writing it (`internal-sftp -P`; scp needs that to cut a file to length, and it gives no more than overwriting does), get a shell, change the key list (it is root’s, in `/etc/stix/authorized_keys/vitals`) or see anything outside `/var/server-status` (the account is chrooted there). A file they spoil shows as UNREADABLE for that server only, and one they make huge is not copied. A file that grows between a check's listing and its copying is still copied until the check's 90-second limit, so it can put about 90 MB on a client's disk until the check ends, and keep the servers after it from being copied. From the next check on it is copied last, until it has been copied whole, and those it held up go first, so they recover. A key holder can still hold up the rest by growing several files, for one check each, and start again once those have been copied whole. That shows: the HUB line at each such check, UNREADABLE for a file that grew twice in a row, and after about half an hour the servers held up are judged by the age of their copy again, so none hides behind it for longer. On a link too slow for all files, one that was too large once can wait long for its next copy, because it goes last. A key holder can also fill the 500 places: a junk file that never parsed takes no known server's place, but one that parsed once counts as known and can keep out servers added later. The HUB line about files not copied shows it. So the files carry nothing secret: `sudo_recent` holds who and when, never the command line (security audit, `docs/audits/security-audit-6a085d3.md`).
- The same goes for the key of a desktop on the desktops' side: it can read and overwrite every desktop's file, and no server's. A client's key opens both sides, so a client lost with its key is still the larger loss: `hub add-key` with a new key for the same label replaces it.
- Any desktop's key can also fill the hub's disk, which stops the servers' reports too, because both folders are on `/var`. The hub's own DISK reading shows it filling.
- Anyone who can read the reports, with any node's or client's key, sees the addresses of the web pages, and the names of the accounts that run Syncthing. No secret is among them, and the programs ask for their own login. The names and addresses in a server's own list are as public as that.
- The list of web pages is what each server's file says, and any `vitals` key can overwrite any server's file: whoever holds the hub key of any server or client can list any address under any name. Look at the host before logging in.
- The addresses are what the settings say now. A program that wasn't started again since they changed still listens at the old one.
- The splash shows once from the user's first login until the last of their sessions ends, because its marker is in the folder that the system keeps for that time. So a second ssh session beside the first shows none, and with lingering on (`loginctl enable-linger`) the next one comes after a reboot.
- Every problem of a desktop that is off stays open in the log of each client. With very many of them (500 desktops with 22 problems each) that log is large, and a check takes longer to read it.
- After an upgrade from 0.1.5 that had seen a failing drive: a drive that never answered, then gets another name, and then gives a good verdict looks like a new one, and ends the problem of the failing one.
- A failing drive with a name of its own that falls silent and then gets another name is `a drive that was failing is gone` for 30 days, and then no problem any more.
- A new drive that answers minutes late ends `a listed drive may be failing` only with the next day’s result; `--forget-drives` ends it at once.
- After half a key sequence the library that reads the keys takes the next key for its rest. So the first Ctrl-C or `q` after one can be lost; the second works.
- A hub whose disk is completely full can’t report on itself: its collector fails with one line (`can't write …: disk full`) and its own file stops updating, so clients show it STALE, then OFFLINE, and every node’s uploads fail too. DISK warns at 90 %, long before that.
- Any user on a server can add false entries to its `sudo_recent`, and five of them push the real ones out of it, because it holds the last five. No field that the journal fills in itself marks every real sudo line, so stix can’t tell them apart without missing some real ones. The real lines stay in the server’s own journal for as long as it goes back.
- A journal damaged in the middle can give fewer records without a word about it. stix can’t see that: `last_login` may then be an older login, or `none`, and `failed_logins` too low. A journal file that `journalctl` leaves out because it is cut off or damaged is seen: see "Readings that could not be taken".
- logind writes a session’s class into the journal only from systemd 258 on. On an older release where `last` isn’t installed, only SSH logins are found; Ubuntu 24.04 and older have `last`.
- **Not yet tested:** a login at a graphical login screen as `last_login`. No test machine has one. It should count like any other session (class `user`); only a made-up record of it has been read so far.
- `failed_logins` in rare cases: with more than 1000 connections open at the same moment some count twice (sshd lets in about 100 unfinished logins by default). Someone who logs in as the made-up user “Failed password for root” counted 2 in 0.1.4 and counts 1 now, which is right. At `LogLevel VERBOSE`, keys refused on a connection that never got a closing line count 0 when a later connection with the same process id logs in.
- The run waits without a time limit for the first line of the process that supervises a tool. Only bash itself writes it, so nothing but a stopped process (SIGSTOP) can hold it up; the run would then hold the lock until that process goes on or is killed.
- Where `/proc` can’t be read, a tool that hangs is stopped and its value is `unknown`, but `probes_hung` doesn’t name it: that needs the process to be seen running.
- After about two hours in which a reading was unknown, its samples no longer say what was wrong before. A client that starts then, or that wasn’t running earlier, doesn’t know of the old problem. It still shows CHECK for the tool.
- A graphics driver, a ZFS module or a fail2ban without systemd that has never worked since stix was installed looks like one that isn’t in use: its reading is `unknown`, without a CHECK. `rocm-smi` can end well with only an error text; that counts as nothing to check as well.
- With a collector from before 0.1.6 a problem can stay open because its reading is `unknown` for a tool that was removed: that collector can’t say so. It ends once stix is upgraded on that server.
- Two nodes with the same short hostname overwrite each other’s file. stix now notices (DUPLICATE, from `machine_id`), but can't keep both: keep hostnames unique.
