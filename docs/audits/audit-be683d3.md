# Vitalstatistix audit at `be683d3` (stix 0.1.2): security, maintenance, rulebook compliance

An independent, read-only audit of the repository at `be683d3` ("Tests: release
regression and misuse/robustness set"). Compliance is checked against stix's own
`docs/coding-rulebook.md` and Magvault's current `docs/coding-rulebook.md`. Magvault's HEAD is
`94a1342`, and its rulebook has not changed since `a8a38f4` ("Owners table").

## Response (fixes in 0.1.3)

Fixed in the 0.1.3 commit after `be683d3`. Checked against a local sshd with the hub's
lock-down (including the new `-P` list), the real binary and `faketime`; the testbed checks
are MU-19 to MU-25 in `docs/test-plan.md`.

| Finding | Outcome |
|---|---|
| A-S1 | Fixed: the hub's temp file is written in `/var/server-status/` (root's) and moved into `files/`. |
| A-S2 | Fixed: one `sftp` session lists the folder first; a listed file that can't be copied is UNREADABLE for that server only. `internal-sftp -P setstat,lsetstat,mkdir,rmdir,remove,symlink,hardlink,rename,posix-rename` added. The first version also denied `fsetstat`, which scp needs to cut a file to its new length: a shorter report left the end of the old one behind. The testbed run caught it; fsetstat is allowed again, and MU-25 checks a shorter file replacing a longer one. |
| A-S3 | Fixed: 16 apps, 5 records, 120 characters, 20 units (+ one "and N more"), 500 servers per fetch; the log is shortened past 1 MB keeping open problems. |
| A-S4 | Fixed: counters are `.bad/<name>.count`. |
| A-S5 | Fixed: `GlobalKnownHostsFile=/dev/null`, `IdentitiesOnly=yes`, quoted known-hosts paths (client, collector, registration). |
| A-S6 | Fixed: `write_atomic` syncs the file and the folder. |
| A-S7 | Fixed: invisible and bidi format characters are stripped with control characters. |
| A-S8 | No change (acceptable, as the audit says). |
| A-M1 | Fixed: decided by sftp's exit code and the listing, never by its text; a missing folder is HUB "folder can't be read". |
| A-M2 | Fixed: each check reads the hub's clock from the client's probe file; ages use it; a client clock off by more than 5 minutes gets its own CLOCK line. |
| A-M3 | Fixed: one check at a time per user (`~/.cache/stix/.lock`); the log's Clear takes it without waiting. |
| A-M4 | Fixed: `setup hub` refuses on a node. |
| A-M5 | Fixed: the log is read as bytes; only a missing log is empty; a foreign or newer first line is refused. |
| A-M6 | Fixed: app names ending in `-problems` are refused (collector, spec, example). |
| A-M7 | Fixed: labels refused as names; the removed label is named; after a rename, rc 0 with an explanation. |
| A-M8 | Fixed: client labels are `client-<host>-<user>`. |
| A-M9 | Documented (the log keeps UTC; display uses today's offset). |
| A-M10 | Fixed: the setup test fetch is a real check. |
| A-M11 | Fixed: bookkeeping writes through temp files; read errors other than "not found" are errors; a failed `stat` is an error, never "fresh". |
| A-M12 | Fixed: kinds and names are declared in one macro list. |
| A-M13 | Fixed: scrolling uses the drawn rectangle. |
| A-M14 | Partly: `iproute2` in Depends; ratatui without default features (81 crates). Tags and a release script are the maintainer's. |
| A-M15 | Fixed: the listed docs. |
| A-M16 | Partly: tests for the label rule, closed-pipe output, dispatch, the log, limits and the hub's temp path; fetch classification is covered by the live and testbed runs. |
| A-M17 | Fixed: captured output keeps the last 1 MB. |
| A-M18 | The release regression run (`docs/test-bot.md`) runs the collector tests on resolute. |
| A-M19 | Fixed: the install hint only on a fresh install; the source installer refuses over the package. |
| A-M20 | No change. |
| A-C1 to A-C13, Magvault rules | Next step: the rulebook update and a clean-up pass. |

## Method

- Read every file in `src/` (including `src/tui/`), `scripts/`, `packaging/`, `debian/`, `tests/*.sh`,
  and the docs named in the brief. I also read the previous audit (`docs/audits/security-audit-6a085d3.md`)
  and its Response table.
- I worked on a copy:
  - `cargo build` and `cargo test` passed (85 tests).
  - `cargo clippy --all-targets -- -D warnings` was clean.
  - `cargo fmt --check` was clean.
  - `cargo clippy -W clippy::pedantic` gave 14 warnings, all minor.
  - With the threshold set to 60, clippy found one function over 60 lines (`tui/mockups.rs:37`, a test).
  - `shellcheck` was clean on `scripts/`, `tests/` and `debian/postinst|postrm`.
  - `tests/collector_test.sh` passed (99/99).
  - `tests/check_vitals_test.sh` and `tests/collector_run_test.sh` both passed (the second was run as `nobody`).
  - `tests/third-party.sh` passed.
- **End-to-end runs of the real `stix status` binary.** I used a labelled *test double* for `scp`.
  It runs the real `/usr/bin/scp` in SFTP mode against a local `sftp-server` (`scp -S`), so stix's
  own argument list, parsing, cache and log code all ran unchanged. HOME was a temp folder and the hub
  was a temp folder. No sshd was started and nothing in `/etc` was touched.
- **Small extra unit tests in the copy only** (`audit_tests` modules). They covered the `.bad` name
  collision, the `*-problems` app name and `hub forget` on a client label.
- **`strace` of `install(1)`, plus a local race.** A root loop ran `install` and `mv`, while a `nobody`
  loop swapped the temp name for a symlink. This checked the hub's own-file write.
- **Fetched `uu_install` 0.13.0 from crates.io** to read how Ubuntu's Rust coreutils implements
  `install`.
- `stix setup …`, `stix hub …` and the collector were never run as root against the real system.
- Each finding says how it was verified. Anything not run is marked **unverified**.

## Previous audit (6a085d3): do the fixes still hold?

| Item | Still fixed? | Evidence |
|---|---|---|
| S1 (root write through a planted temp file) | Yes, for `add-key`/`forget` | The key list is `/etc/stix/authorized_keys/vitals` in a root-owned 755 folder. `write_atomic` (`src/setup.rs:715-733`) unlinks the temp name and uses `create_new` with the mode. The regression test `add_key_never_writes_through_a_planted_temp` passes. **But the same class of bug exists in the collector's hub write**: see **A-S1** below. That is new, not a regression; the previous audit's M2 called that path safe. |
| S2 (account rewrites its own key list) | Yes | `AuthorizedKeysFile /etc/stix/authorized_keys/%u` in the Match block (`setup.rs:35-47`). `setup hub` creates the list root:root 644. |
| S3 (browse/overwrite) | Reduced as documented | The chroot is `/var/server-status` (root:vitals 750) with the data in `files/`. `DisableForwarding yes` is set. The accepted risk is stated in PLAN. |
| M5 (`sudo_recent` command lines) | Yes | `parse_sudo` (`collect_vitals.sh:139-146`) emits `user UTC-time` only. |
| L1 (host validation) | Yes | `validate_host` checks labels and parses IPv6 (`setup.rs:137-154`). scp brackets IPv6 in Rust (`setup.rs:157-163`) and in the collector (`:502`). |
| L2 (user names) | Partly, as documented | `sudo_recent` users become `?`. `last_login` stays display-only. |
| L3 (corrupt counter = 0) | Yes | `read_bad` (`fetch.rs:365-371`) counts an unreadable counter as 1. |
| L5 (`one_line` byte cut) | Yes | `collect_vitals.sh:78-81`. |
| I4 (tests) | Yes | Both the S1 test and the symlink-registration test exist (`tests/collector_test.sh:201`). |

## Counts

| Severity | Security | Maintenance | Compliance | Total |
|---|---|---|---|---|
| Critical | 0 | 0 | 0 | 0 |
| High | 1 | 1 | 0 | 2 |
| Medium | 2 | 3 | 0 | 5 |
| Low | 3 | 13 | 11 | 27 |
| Info | 2 | 3 | 2 | 7 |
| **Total** | 8 | 20 | 13 | **41** |

Predictions for the pending MU run (`docs/test-plan.md`):
- **MU-18 should fail.** The client's own clock is never checked (A-M2).
- **MU-01 should fail.** `setup hub` on a node neither refuses nor warns (A-M4).
- **MU-16 passes, but ends with an error from `hub forget`** (A-M7).
- **MU-11 passes for the listed cases.** It does not cover an invalid-UTF-8 tail (A-M5).
- **None of the MU tests cover these findings:** A-S1, A-S2, A-S3, A-M1 and A-M3. Suggested extra tests are at the end.

---

## Security

### A-S1: The hub collector's own-file write can be raced into a root `chmod 0640` of any file — **high**
- **Category:** security
- **Where:** `scripts/collect_vitals.sh:517-527` (`deliver_hub`): `install -o vitals -g vitals -m 640 "$file" "$HUB_DIR/.${host}.tmp"`, then `mv -f`.
- **What is wrong:** `$HUB_DIR` is `/var/server-status/files`, which is owned by `vitals` and writable by
  every node or client key over SFTP. Root writes its temp file in that folder.
  - I traced GNU `install` 9.4 with `strace`. It does `openat(O_CREAT|O_EXCL)` (safe), then
    `fchownat(..., AT_SYMLINK_NOFOLLOW)` (safe), then **`fchmodat(path, 0640)`, which follows symlinks**.
  - Ubuntu 26.04's default Rust coreutils behaves the same: `uu_install` 0.13.0 calls `lchown`, then
    `fs::set_permissions(path)` (`install.rs:1165-1168`, `mode.rs`).
  - Between the chown and the chmod, the `vitals` account can rename `.HOST.tmp` away and put a symlink there.
    It may do so because it owns the folder, which has no sticky bit. Root then sets mode 0640 on the
    symlink's target, resolved **outside** the chroot.
- **Exploit:** a stolen node or client key runs a pipelined SFTP loop of `symlink /usr/bin/dash .HOST.tmp`
  and `rename`. The hub's hostname is in its own vitals file. Each collector run (every 10 minutes) is one
  window. Mode 0640 on `/usr/bin/dash`, `/usr/bin/sudo` or `/etc/passwd` breaks the hub (no `sh` for cron,
  no sudo, broken name lookups) until an admin repairs it. This is a root-level effect, which is beyond
  the accepted risk ("can read, overwrite or delete node files").
- **Verified:**
  - The mechanism was confirmed by `strace`.
  - A local race was won: a root loop of `install`+`mv` against a `nobody` loop of `ln -s` + `mv -fT`
    in a `nobody`-owned 750 folder changed a root 0600 target to **0640 after 216 installs**.
  - The remote race over SFTP is **unverified**, because it is slower per attempt, but it repeats every 10 minutes.
- **Fix:** never let root touch a path in a folder that `vitals` can change.
  1. Write the temp file in the root-owned chroot folder itself: `install -o vitals -g vitals -m 640 "$file" /var/server-status/.HOST.tmp`.
  2. Then `mv -f /var/server-status/.HOST.tmp /var/server-status/files/HOST.vitals`. This is the same filesystem; a rename never follows a link.
  3. `prepare_chroot` already removes stray files there. Add a regression test in `tests/collector_run_test.sh`.

### A-S2: One odd entry on the hub turns every client to "HUB unreachable" and freezes their list — **medium**
- **Category:** security (denial of monitoring)
- **Where:**
  - `src/fetch.rs:175-190` (`scp_from_hub`): any non-zero exit without the text "No such file" is `Pulled::Failed`.
  - `src/check.rs:72-74`: on failure, the frozen "last shown" list is used.
- **What is wrong:** scp copies the good files but exits 1 when any single entry fails. The whole fetch is
  then treated as a failed hub, and **every real change on every server is hidden** (`with_last_shown`)
  until the entry goes away.
- **Exploit:** the `vitals` account may `mkdir x.vitals`, `chmod 000` a file, or create a FIFO in
  `/files`. Its SFTP session allows `setstat`, `mkdir` and `symlink`; I checked this with the stock
  `sftp-server`. A stolen key, or a node mistake, blinds all clients. The red HUB line names the file, but
  admins will usually look for a network fault.
- **Verified with the test double and the real binary:**
  - A directory named `zz.vitals` beside two good files makes `stix status` print
    `HUB hub.test unreachable: ... download .../zz.vitals/: not a regular file`, plus the previous list.
  - A single unreadable file gives the same result (`remote open ...: Permission denied`). scp still copied the other files.
- **Fix:**
  1. Client: decide per file, not per run.
     - When scp exits non-zero, integrate whatever arrived.
     - Report HUB only when nothing arrived **and** the connection itself failed.
     - Turn per-file errors into UNREADABLE for that name.
     - Alternatively, list with `sftp -b` and fetch only regular `*.vitals` files.
  2. Hub hardening: add `-P setstat,fsetstat,lsetstat,mkdir,rmdir,remove,symlink,hardlink,rename,posix-rename`
     to `ForceCommand internal-sftp -u 0027`.
     - I verified with OpenSSH 9.6 `sftp-server` that node uploads (`scp`, no `-p`) still work with exit 0;
       only a harmless "remote fsetstat: Permission denied" line is printed. Client downloads with `-p` also work.
     - `chmod`, `mkdir`, `rm` and `symlink` are refused.
     - This also stops a stolen key from deleting files or setting future modification times (see A-M2).
     - Re-check on resolute's OpenSSH 10 (**unverified there**). An `open` with mode 000 is still possible,
       so fix 1 is still needed.

### A-S3: A hostile vitals file can flood every client's problem log without limit — **medium**
- **Category:** security (resource exhaustion)
- **Where:**
  - `src/status.rs:261-265`: one UNIT per word of `failed_units`.
  - `src/status.rs:276-280`: one APP per record, for any number of `app_*` keys.
  - `src/vitals.rs:197-217`: no limit on apps.
  - `src/problemlog.rs:205-227`: append-only, never rotated, and re-read in full several times per check (`record`, `open_since`, `last_shown`, and `entries` on the log page).
- **What is wrong:** the client applies none of the collector's limits: 16 apps, 5 records, and records cut
  to 120 characters. One 64 KB file can hold about 15,000 distinct problems. Changing their names on each
  upload makes each check log 15,000 `resolved` lines plus 15,000 `appeared` lines.
- **Verified:** a 64,139-byte file (1,000 units plus 14 apps × 1,000 records) gave 15,001 problems. The
  log grew by about 1.5 MB per `stix status` (0.76 MB, then 2.3 MB, then 3.8 MB). Check time rose with log size.
  - At the dashboard's 10-minute refresh, that is about 220 MB/day per hostile file.
  - A stolen key can upload many such files.
  - The log page rebuilds every line twice per 250 ms frame (`pages.rs:44-58`).
- **Fix:**
  1. Apply the contract's limits on the client: at most 16 apps, 5 records per app, records ≤ 120 characters, and N units (for example 20) shown as one UNIT "… and K more".
  2. Cap problems per server (for example 50), and fold the rest into one line.
  3. Rotate or cap `problems.log` (for example keep the last 1 MB plus the open problems; `clear_keep_open` already has the logic).
  4. Cap the number of servers per fetch.

### A-S4: `.bad` counter and bad copy share one folder; a crafted name hides itself — **low**
- **Category:** security / maintenance
- **Where:** `src/fetch.rs:205, 212-213, 217-219`. `.bad/<name>` is a counter and `.bad/<name>.vitals` is a copy. `safe_name` (`:344-350`) allows `.`.
- **What is wrong:** server `a.vitals` (hub file `a.vitals.vitals`) keeps its counter at `.bad/a.vitals`,
  which is also server `a`'s bad-copy path. Each good fetch of `a` deletes that counter, so `a.vitals` never
  reaches 2. Its file is never shown as UNREADABLE.
- **Verified:** after four fetches, server "a.vitals" (always garbage) was not in the list. The control
  case `b.vitals` = garbage became UNREADABLE as expected.
- **Fix:** keep counters in `.bad/<name>.count`. Or have `safe_name` refuse names ending in `.vitals`; `hostname -s` never has dots anyway.

### A-S5: ssh options leave the client open to the user's global known_hosts and identities — **low**
- **Category:** security
- **Where:** `src/fetch.rs:160-174`, `src/setup.rs:583-597, 636-643`, `scripts/collect_vitals.sh:508-511`.
- **What is wrong:**
  - `UserKnownHostsFile=` replaces only the user file. `/etc/ssh/ssh_known_hosts` (`GlobalKnownHostsFile`) is still trusted for the hub's address.
  - Without `IdentitiesOnly=yes`, the client also offers every key in the user's agent to the hub, which shows the hub the user's public keys.
  - The path in `UserKnownHostsFile=<path>` is not quoted. ssh splits that option on spaces, so a HOME containing a space breaks setup and fetch (**unverified**).
- **Fix:** add `-o GlobalKnownHostsFile=/dev/null -o IdentitiesOnly=yes`, and quote the path (`UserKnownHostsFile="…"`).

### A-S6: The key list and sshd block are replaced without `fsync` — **low**
- **Category:** security (availability)
- **Where:** `src/setup.rs:715-733` (`write_atomic`).
- **What is wrong:** the temp file is written and renamed with no `sync_all()` on the file or the folder.
  A power loss just after `add-key` or `forget` can leave a zero-length key list on ext4 (delayed
  allocation), and then every machine is refused. **Unverified** (needs a crash).
- **Fix:** call `f.sync_all()` before the rename, and `File::open(dir)?.sync_all()` after it.

### A-S7: Bidi and invisible characters pass the cleaner — **info**
- **Category:** security
- **Where:** `src/vitals.rs:231-233` and `src/cmd.rs:115` strip only `char::is_control` (Cc).
- **What is fine:** ESC, C1 and newlines are removed before any value reaches the screen, the log or
  `stix status`. Ratatui also drops Cc characters (`ratatui-core` `buffer.rs:351`), so terminal escape
  injection is closed.
- **Remaining issue:** Cf characters (U+202E, U+200B) and wide characters can visually spoof `stix status`
  output in terminals that apply bidi, and they shift columns (`cut` and `fit` count chars, not width).
- **Fix (optional):** also drop `Cf` characters, or keep vitals values ASCII as the collector writes them.

### A-S8: Ping takes any address a vitals file names — **info**
- **Category:** security
- **Where:** `src/tui/keys.rs:126-136`.
- **Assessment:** only a parsed `IpAddr` is passed, with `-n`, 4 packets, on a keypress. That is acceptable.
  A hostile file can only make the user ping an address of its choice.

## Maintenance

### A-M1: A missing hub folder is read as "no servers": false all-clear, exit 0 — **high**
- **Category:** maintenance (correctness)
- **Where:**
  - `src/fetch.rs:182-183`: `r.stderr.contains("No such file")` becomes `Pulled::Empty`.
  - `:138-141` then calls `integrate` on an empty `.incoming`.
  - `:224-229` drops every cached server.
- **What is wrong:** scp prints "No such file or directory" both for an empty glob and for a **missing
  `/files` folder** (`remote readdir("/…/"): No such file or directory`). In both cases every server is
  dropped from the cache, every open problem is logged as resolved, and `stix status` says
  `no problems (0 servers)` with exit 0.
  - The folder can go missing when the hub is rebuilt by hand, the chroot is changed, or a stolen key deletes the files (an accepted risk, but it should not read as all-clear).
  - The cron recipe in the help (`out=$(stix status) || echo "$out"`) then mails nothing.
  - This breaks "Wrong is worse than missing" (PLAN).
- **Verified:** with the test double, scenario C (folder missing) gave `no problems (0 servers)` with
  exit 0, and logged `resolved UNIT bb nginx.service`. The next normal fetch logged it as `appeared` again.
- **Fix:**
  1. Separate "the folder is empty" from "the folder is missing", for example by checking `remote readdir` in stderr, or with an `sftp -b` `ls`.
  2. Never let a fetch that returns zero servers silently replace a non-empty cache. Report a HUB problem ("hub has no vitals files; it had N") until a fetch returns files again, or until the user confirms.
  3. Match on scp's exit and on what actually arrived, not on its English text (see A-C4).

### A-M2: The client's own clock (and the hub's) is never checked; ages and CLOCK go wrong — **medium**
- **Category:** maintenance
- **Where:**
  - `src/fetch.rs:373-375` (`age_of`: client `now` minus the hub's modification time; a future modification time becomes age 0).
  - `src/check.rs:42-49` (`skew`).
  - `share/help.txt` ("Ages are measured by the hub's clock, so a server with a wrong clock still shows the right state").
- **What is wrong:** age is `client_now - hub_mtime`, so any client-to-hub clock offset goes straight into every server's age. When the hub's modification time is in the future, age is clamped to 0, and the skew is computed against client time instead of the hub's.
- **Verified with the real binary:**
  - Client 10 minutes behind the hub (file and timestamp 10 minutes in the future): `CLOCK aa clock 10 min ahead of the hub's`. That is false; the server matches the hub.
  - Client 20 minutes ahead: `STALE aa no vitals for 20 min` for a file that is fresh by the hub's clock.
  - From this, MU-18 (2 hours each way) should show every server OFFLINE, or every server CLOCK and never OFFLINE.
  - Because future times are clamped to 0, a file with a future modification time (hub clock ahead, or `setstat` by a stolen key) **never goes STALE or OFFLINE**.
- **Fix:**
  1. Estimate the client-to-hub offset from the hub's own file (its `timestamp` against its modification time) or from the newest modification time.
  2. Show "CLOCK: this client's clock is N min off the hub's" as its own problem, and correct ages by the offset.
  3. Treat a modification time more than 5 minutes in the future as a hub clock problem, not as age 0.
  4. Fix the help sentence.

### A-M3: Two checks at once (dashboard plus `stix status`) corrupt each other — **medium**
- **Category:** maintenance
- **Where:** `src/fetch.rs:132-146` (fixed `.incoming` folder, deleted at start and end, no lock); `src/problemlog.rs:205-227` (read-then-append, no lock).
- **What is wrong:** one check deletes or consumes the other's `.incoming`. The second check then integrates
  a partial or empty set, drops servers (with their `.ids` history), and logs false resolutions.
  - The help recommends `stix status` from cron, and the dashboard refreshes on its own, so this will happen.
- **Verified with the real binary** (a slow test-double `scp`, two runs 0.7 s apart): 3 of 3 trials gave
  run B `no problems (0 servers)` with exit 0. The log shows the alternating `resolved` and `appeared` entries.
- **Fix:**
  - Take an exclusive lock (`File::lock`, stable in 1.89, already the MSRV) on `~/.cache/stix/.lock` for the whole `check::run`.
  - Also use a per-process incoming folder (`.incoming-<pid>`, created with `create_dir` so it fails if it exists).

### A-M4: `setup hub` on a node silently turns it into a hub — **medium**
- **Category:** maintenance
- **Where:** `src/setup.rs:202-222` (no check of the existing role); compare the guard at `:422-429` for the opposite case.
- **What is wrong:** `setup hub` overwrites `/etc/default/stix` with `STIX_ROLE=hub`, dropping
  `STIX_HUB_HOST`. The node stops reporting to the real hub (it goes OFFLINE there) and becomes a second,
  empty hub. MU-01 expects "refused or clearly warned", so it should fail. **Unverified** by running (code reading).
- **Fix:** refuse when `/etc/default/stix` has `STIX_ROLE=node` (or `/etc/stix/node_key` exists) unless a `--force` is given. Add a unit test next to `a_hub_is_recognised_by_its_role_or_its_sshd_block`.

### A-M5: An unreadable or invalid-UTF-8 problem log re-logs everything on every check — **low**
- **Category:** maintenance
- **Where:** `src/problemlog.rs:206` (`read_to_string(..).unwrap_or_default()` in `record`); also `:115` (`last_shown`), `:131` (`entries`) and `:158` (`open_since`).
- **What is wrong:** any read error (for example a multi-byte character cut by a crash or a full disk) is
  treated as an empty log. Each check then appends a new header and **every** current problem as
  `appeared`, forever. The log page reads "The log is empty", and "since" times reset on every check.
- **Verified:** after appending `x\xC3`, three checks appended 3 headers and 3 copies of the open problem (10 lines became 16).
- **Fix:**
  - Read bytes and use `from_utf8_lossy`.
  - Treat only `NotFound` as empty, and return any other error (Magvault §4).
  - Check the version line before appending, and refuse a newer version.

### A-M6: An app named `*-problems` is invisible, or makes the whole file unreadable — **low**
- **Category:** maintenance
- **Where:** `scripts/collect_vitals.sh:320-327` (`valid_app_name` accepts `backup-problems`; key `app_backup_problems`); `src/vitals.rs:201-204`.
- **Verified:**
  - An app `backup-problems` in state `problem` gives `apps() = []`: its problems are never shown.
  - Registering both `backup` and `backup-problems` gives `Err(Duplicate("app_backup_problems"))`, so the server's whole file is refused (UNREADABLE).
- **Fix:** have the collector refuse names ending in `-problems` (and document this in `app-health.md`), or encode the problems key differently in schema 2.

### A-M7: `hub forget` bare-label fallback removes the wrong key and misreports; the rename flow ends in an error — **low**
- **Category:** maintenance
- **Where:** `src/setup.rs:388-390` (also removes a line labelled exactly `<name>`) and `:366-371` (always says "removed the key node-<name>"); `:355-365`.
- **What is wrong and verified:**
  - `forget_in(.., "client-laptop")` returned `(false, true)` and emptied the key list. In real use, `sudo stix hub forget client-laptop` revokes that client and prints "removed the key node-client-laptop".
  - The help's "Rename a server" steps (setup node, then `forget OLDNAME`) always end in rc 1 ("but no key labelled node-OLD…"), because setup already moved the key. MU-16 will show this.
- **Fix:**
  - Refuse names starting with `client-` or `node-`.
  - Print the label that was actually removed.
  - When the file is gone and the key is not there, say "no key left for OLD (it may have moved to a new name)" with rc 0, or describe this in the help.

### A-M8: Two users on one client machine evict each other's key — **low**
- **Category:** maintenance
- **Where:** `src/setup.rs:434` (label `client-<short hostname>`, no user); `src/sshkey.rs:96-112` (replace by label).
- **What is wrong:** the second user's `stix setup client` replaces the first user's key line ("Replaced the key for client-host"). The first user then gets "Permission denied (publickey)". Not run (code reading).
- **Fix:** use `client-<host>-<user>` (and allow it in `hub_add_key`'s prefix rule), or document one client user per machine.

### A-M9: One UTC offset is applied to every past time (DST) — **low**
- **Category:** maintenance
- **Where:** `src/clock.rs:41-43` and `:144-172`; used by the log page, "since", and Detail.
- **What is wrong:** `date +%z` gives only the current offset. After a DST change, every older log line and "since" time is shown one hour off. The module's doc says only the current display follows DST.
- **Fix:** document it, or get per-timestamp offsets (`date -d @T +%z` per distinct day, cached), or read `/etc/localtime` TZif.

### A-M10: `setup client`'s test pull is a second, different fetch — **low**
- **Category:** maintenance
- **Where:** `src/setup.rs:574-614`.
- **What is wrong:**
  - It copies the scp arguments from `fetch.rs:155-174` instead of sharing them.
  - It writes untrusted files **straight into the cache** (no `.incoming`, no parse).
  - It uses `$HOME/.cache/stix` and ignores `XDG_CACHE_HOME` (unlike `fetch::Paths`), and it ignores the config's `user=`.
  - With XDG set, the test files are never cleaned up.
- **Fix:** call `fetch::refresh` with the new config, and report how many servers it found.

### A-M11: Cache bookkeeping writes in place and overwrites after a failed read — **low**
- **Category:** maintenance
- **Where:**
  - `src/fetch.rs:217` (`.bad` counter, `fs::write`).
  - `:287` (`.ids`, `fs::write`).
  - `:290-292` (`read_ids` turns a read error into "no history", then `note_machine_id` overwrites the file).
  - `:366` (`read_bad`).
  - `:374` (`age_of` turns a failed `stat` into age 0, which reads as **fresh**).
- **Fix:**
  - Use one helper for these (temp file plus rename, as `write_atomic`).
  - Return errors other than `NotFound`.
  - In `age_of`, treat a failed `stat` as "unknown age", which should not count as fresh.

### A-M12: The `ALL_KINDS` array is kept by hand — **low**
- **Category:** maintenance
- **Where:** `src/status.rs:103-121`; test `kinds_round_trip_by_name` (`:545-550`) iterates the array itself.
- **What is wrong:** a new `ProblemKind` left out of `ALL_KINDS` is written to the log but never read back (`from_name` returns `None`). It would then be re-logged as `appeared` on every check, and no test would notice.
- **Fix:** derive `from_name` from an exhaustive `match`, or add a test with a `match` that fails to compile when a variant is missing.

### A-M13: Page scrolling allows one dead line — **low**
- **Category:** maintenance
- **Where:** `src/tui/pages.rs:44-47` (`max_scroll` uses height-4) against `:50-58` (the page shows height-3 rows).
- **What is wrong:** after End, the first Up does nothing.
- **Fix:** compute both from the same rectangle.

### A-M14: Packaging and release hygiene — **low**
- **Category:** maintenance / compliance
- **Where:** `debian/rules:4-5`, `Cargo.toml:13`, `debian/control:12`, and the git tags.
- **What is wrong:**
  - **No tags exist** (`git tag` is empty), although 0.1.0, 0.1.1 and 0.1.2 were uploaded (rulebook §23, PLAN "Each release" step 5).
  - Vendoring and the `.cargo/config.toml` source replacement happen outside git, so the uploaded source cannot be rebuilt from the repository alone.
  - `STIX_COMMIT` is set by hand in `debian/rules`, which is easy to forget at the next release.
  - `ratatui = "0.30"` with default features builds 83 crates besides stix, including `time` (widget-calendar) and the macros stack (rulebook §11, "Review the features enabled").
  - The collector calls `ip` (iproute2), which is not in Depends.
- **Fix:**
  - Tag `debian/0.1.0-1` … `debian/0.1.2-1` at their commits.
  - Add a `scripts/release-source.sh` that vendors, writes the config and stamps the commit.
  - Use `default-features = false, features = ["crossterm"]`, plus only what is used, and regenerate `third-party.txt`.
  - Add `iproute2` to Depends.

### A-M15: Docs that disagree with the code — **low**
- **Category:** maintenance
- **Where and what:**
  - **PLAN "Hub" table, and rulebook §13:** "only `stix hub add-key` writes it". `hub forget` writes it too (`setup.rs:392`; `formats.md` is correct).
  - **PLAN header:** "design reference for stix 0.1.0".
  - **PLAN Phase 6:** the `debian/` and `cargo vendor` boxes are unticked, although `debian/` exists and three uploads were made.
  - **PLAN, and `packaging.md`:** "Installing from git (until the package exists)".
  - **PLAN "Client":** fetch goes "into ~/.cache/stix/". It actually goes into `.incoming`, then is integrated.
  - **`architecture.md` "One check" step 1:** "A failure … keeps the cache as it was". The "No such file" path empties it (A-M1).
  - **`architecture.md` "Trust boundaries":** "Root never writes through a path the vitals account can change". The collector does (A-S1).
  - **`packaging.md`:** "81 tests" (there are 85).
  - **`tui-cli-parity.md`:** F1 maps to "share/help.txt in the source". The package installs `/usr/share/doc/stix/help.txt`.
  - **`help.txt`:** the clock sentence (A-M2) and the "Rename a server" outcome (A-M7).
  - **`debian/README.Debian`** removes `stix.conf` (step 3) before the user (step 4). `packaging.md` calls that "the wrong half to remove".
  - **`src/setup.rs:1`:** the module doc omits `hub forget`.
- **Fix:** update them in one docs commit.

### A-M16: Test gaps for important behaviour — **low**
- **Category:** maintenance (also rulebook §7, "A regression test for every bug found on a real machine")
- **Missing tests:**
  - **The 0.1.2 label rule.** The `node-`/`client-` prefix check sits inline in `hub_add_key` after `require_root` (`setup.rs:312-318`), so it cannot be unit-tested. Extract it.
  - **Panic-free output.** `cmd::out` with `BrokenPipe` has no test.
  - **`main.rs` dispatch.** "setup alone", "hub alone" and `--help` anywhere are untested.
  - **`scp_from_hub` result classification** (`Pulled`). This would have caught A-M1 and A-S2.
  - **Concurrent checks** (A-M3).
  - **Round trip of `render_node_default`** (Rust) with the collector's `load_config` (bash). This contract is shared between the two languages.
  - **Problem/log volume caps** (A-S3).
- **Fix:** add these. Most of them need only temp folders, or a `scp` test double on `PATH` like the one used here.

### A-M17: Long output is captured without a limit — **low**
- **Category:** maintenance
- **Where:** `src/cmd.rs:133-141` (`read_to_end` of stdout and stderr).
- **What is wrong:** a tool that floods its output fills memory until the timeout. Today only local or ssh tools are captured, and scp's file data goes to disk, not the pipe.
- **Fix:** cap the capture at, for example, 1 MB, and keep the tail.

### A-M18: Ubuntu 26.04 uses Rust coreutils by default — **info**
- **Category:** maintenance
- **Where:** the collector's reliance on `date -d` formats, `stat -c '%u %a %F'`, `tr` octal ranges, `install -o -g -m`, `head -c`, `df -P`.
- **Assessment:** the phase runs passed on resolute, so today's uutils copes. Nothing in `tests/` runs against both implementations, and uutils changes quickly (A-S1 behaves the same in both).
- **Fix:** run `tests/collector_test.sh` and `collector_run_test.sh` on a resolute VM in the release checklist. The bot does this implicitly today; make it explicit.

### A-M19: Small packaging behaviours — **info**
- **Category:** maintenance
- **Where:** `debian/postinst:4-10`, `scripts/install-from-git.sh:111-115`.
- **What is wrong:**
  - The postinst prints "next: sudo stix setup hub …" on every upgrade of a configured machine.
  - `install-from-git.sh` overwrites dpkg-owned files (`/etc/cron.d/stix` is a conffile) when the package is installed, so dpkg will ask about the conffile later.
- **Fix:** print the hint only when `/etc/default/stix` is absent, and make the script refuse (or warn) when `dpkg -S /usr/bin/stix` succeeds.

### A-M20: A wrong local offset is silently treated as UTC — **info**
- **Category:** maintenance
- **Where:** `src/clock.rs:41-43` (offset 0 when `date` fails).
- **Assessment:** documented, and harmless.

## Compliance: code against both rulebooks

### A-C1: Dates and history in comments — **low**
- **Rule:** stix §6 says comments explain why, "not history. No dates in comments." Magvault §6 says the same and counts `dated_comments`.
- **Dated:**
  - `src/setup.rs:455` "(testbed PPA run, 19 Dec 2026)"
  - `src/tui/pages.rs:75-76` "(testbed PPA run, 19 Dec 2026)"
- **History:**
  - `src/setup.rs:313` "(PPA test of 0.1.1, bug 3)"
  - `:423` "(PPA test of 0.1.1, bug 1)"
  - `:27` and `:714` "(audit S1/S2)"
  - `src/cmd.rs:90` "(phase 3 report, P3-07)"
  - `src/status.rs:227` "(test report phase4-c77c696, P4-06)"
  - `src/fetch.rs:368` "(audit L3)"
- **Fix:** keep the reason and drop the dates and references. Test names may keep the item IDs.

### A-C2: Ignored results without a comment — **low**
- **Rule:** Magvault §15 allows `let _ =` only for best-effort cleanup, with a comment. Stix has no such rule (see the differences table).
- **Where:**
  - `src/fetch.rs:145, 212, 213, 225-228, 231-232`
  - `src/problemlog.rs:150`
  - `src/cmd.rs:80, 137, 160, 166, 167`
  - `src/tui/run.rs:49, 66`
  - `src/setup.rs:783`
- **Why it matters:** in `fetch.rs:212`, a failed `remove_file(counter)` keeps an old count, so a single later bad fetch shows UNREADABLE at once.

### A-C3: Read errors turned into defaults — **low**
- **Rule:** Magvault §4: "only `NotFound` may mean empty". Its measure is `read_errors_as_defaults`.
- **Where:**
  - `src/problemlog.rs:115, 131, 158, 206` (A-M5)
  - `src/fetch.rs:252, 291-292, 366, 374` (A-M11)
  - `src/setup.rs:272`: `install_sshd_conf` reads the old file with `.ok()`. If that read fails and `sshd -t` then fails, the code deletes the admin's file instead of restoring it.
  - `src/setup.rs:485`: `is_hub` treats an unreadable `/etc/default/stix` as "not a hub".
  - `src/clock.rs:42` is deliberate and documented.

### A-C4: Decisions made by matching tool output text — **low**
- **Rule:** Magvault §4: "Never match errors by their message text". Its measure is `errors_matched_by_text`. Stix §4 has only the narrower "never on message text".
- **Where:** `src/fetch.rs:182` and `src/setup.rs:608` (`stderr.contains("No such file")`). This is the root cause of A-M1.

### A-C5: String literals for vitals values and states — **low**
- **Rule:** stix §14 says `State` and `ProblemKind` have `as_str()`, with no literals for states, kinds or keys. Magvault §14 says the same.
- **Where:**
  - `src/tui/app.rs:229` `== "yes"`
  - `src/tui/pages.rs:181-182` `"yes"` and `"no"`
  - `src/tui/pages.rs:114` `"1"`
- **Also:** `State` has no `as_str()`. The words live in `tui/app.rs:201-207` (`state_word`), so the CLI could not print them without TUI code.
- **Fix:** add `value::YES` and `value::NO`, and move `State::as_str` into `status.rs`.

### A-C6: Boolean parameters that are unclear at the call site — **low**
- **Rule:** stix and Magvault §3 ("prefer an enum"). Magvault's measure is `bool_parameters`.
- **Where:**
  - `src/setup.rs:679` `require_root(want_root: bool, …)`, called as `require_root(true, "setup hub")` at `:203`, `:309`, `:337` and `:418`.
  - `src/cmd.rs:149` `wait_with_limit(.., group: bool)`, called at `:78` and `:102`.
  - `src/tui/widgets.rs:8` `pane(title, focused: bool)`, for example `view.rs:59` `pane("Time", false)`.
  - `src/tui/view.rs:170` `server_lines(app, s, on: bool, focused: bool)`.

### A-C7: The rulebook's newtypes are missing — **low**
- **Rule:** stix §3 names `Hostname` and `HubAddr`.
- **Where:** the code passes validated `String`s: `src/fetch.rs:38-41` (`Config { hub: String }`), `src/setup.rs:69-78` (`JoinOpts`), server names everywhere. Validation depends on every caller remembering it.
- **Fix:** `HubAddr::parse` (wrapping `validate_host`), `ServerName::parse` (wrapping `safe_name`), `UserName`.

### A-C8: File size — **low**
- **Rule:** stix and Magvault §18 ("Split files over about 800 lines").
- **Where:** `src/setup.rs` has 1008 lines (about 790 without tests).
- **Fix:** split into `setup/hub.rs` (hub, add-key, forget, sshd, chroot) and `setup/join.rs` (node, client).

### A-C9: Second copies of helpers — **low**
- **Rule:** stix §2 and Magvault §2/§8.
- **Where:**
  - `HOME` lookup three times: `setup.rs:699-704`, `check.rs:32-37`, `tui/run.rs:76-78`.
  - Client file layout twice: `setup::Paths` (`setup.rs:81-99`) and `fetch::Paths` (`fetch.rs:44-67`).
  - scp pull arguments twice (A-M10).
  - State-to-colour mapping twice: `view.rs:162-168` and `pages.rs:131-135`.
  - `last_login` parsing twice: `app.rs:213-219` and `pages.rs:212-221`.
  - "Run the collector and report" twice: `setup.rs:565-572` and `:744-754`.

### A-C10: TUI rules — **low**
- **Rule:** stix §20.
- **Where:**
  - "Popups sized from their wrapped lines": the clear question has a fixed size `centered(area, 90, 7)` (`pages.rs:93`), and ping lines are not wrapped (`pages.rs:69, 80`).
  - "Hub state always visible at the top": the Detail, Log, Help and About pages hide it (`pages.rs:50-62`).
  - Magvault §20, "shared keys handled once": `r` is handled in both `keys.rs:62` and `:108`.

### A-C11: The rulebook text has drifted from the code — **low**
- **Where:**
  - **§13** "Only `stix hub add-key` writes the key list" (`forget` also writes it).
  - **§14's `ProblemKind` list** lacks Hub, Duplicate, Disk, Clock, Apps and App, and claims `State::as_str`.
  - **§10's allowed tools** list `chown` (unused) and omit the collector, which `setup` runs (`setup.rs:566, 748`).
  - **§1** says "CI (when present)". There is none, and there is no pre-push hook either; see the differences table.

### A-C12: Commit rulebook — **info**
- **Subjects over 72 characters:** 11 so far, for example `6a085d3` (105), `2c42b51` (89), `756ad4e` (88).
- **Not imperative:**
  - `e50af8e` "0.1.2: fixes from …"
  - `6de00fe` "Version 0.1.1: …"
  - "Phase 4 gate passed: …"
- **Capitalised scopes:** "Tests:" and "Help:".
- **More than one change per commit:** `8186a05` adds four features (DISK, CLOCK, DUPLICATE, `hub forget`), against §1 "one change per commit".

### A-C13: Doc comments — **info**
- **Rule:** stix §6.
- **Where:**
  - Two summary sentences: `src/setup.rs:711-714` (`write_atomic`) and `src/fetch.rs:20-22` (`REMOTE_DIR`).
  - No doc: `status::Problem::new` (`status.rs:135`) and `App::new`.

## What is fine (briefly)

- **No `unsafe`.** There is no `unwrap` or `expect` outside tests (Clippy's `unwrap_used` is clean). Every external tool goes through `cmd.rs` with an argument list, `LC_ALL=C`, a timeout and a process-group kill.
- **Vitals parsing is strict and panic-free:**
  - Size and line caps, a key charset, `schema=1` first, `end=1` last, and the required keys.
  - Control characters are stripped.
  - All slicing is on validated ASCII: `parse_utc_iso` (via `get`), `duplicate_of` `&i[..8]` (after a 32-hex check), `export_log` (digits only), `parse_offset`.
- **Terminal escape injection into the dashboard is closed twice:** by the cleaners and by Ratatui's control filter.
- **The `add-key` and `forget` key-list writes are root-only and symlink-safe.** The label and key parsers are strict.
- **`setup node` refuses to run on a hub.** The cron guard works. `cmd::out` handles `| head` and `/dev/full` (checked: rc 0 and rc 1 with a message). A config file without HOME gives rc 3.
- **The `hub forget` file removal unlinks without following links** (tested).
- **The ping target is a parsed IP address.** Export uses `create_new` with mode 0600 in HOME, with a digit-only name.
- **The collector reads `/etc/default/stix` without executing it.** Health files are read as `nobody` with a timeout. Registrations must be root-owned and are not followed if they are links.

---

## Magvault rulebook (a8a38f4) against stix's rulebook

### Rules stix lacks or states differently

| Magvault rule | Stix today | Adopt? |
|---|---|---|
| §2 **Owners table** in `architecture.md` ("Owners: where each thing lives"): every thing with one owner, what others use, and the check that fails when someone goes around it. Adding or moving an owner updates its row in the same commit. | Absent. `architecture.md` has a "Where things live" table of paths, not code owners. | **Yes.** Stix has clear single owners that are already being bypassed: the key list (`sshkey`/`add_key_to`), atomic writes (`write_atomic`, bypassed in `fetch.rs` and `problemlog.rs`), client paths (two `Paths` types), vitals keys and values (`vitals::key`/`value`, bypassed by `"yes"`), the problem log format (`problemlog`), external tools (`cmd`), and the scp fetch (bypassed by `test_pull`). Start with "review only" checks. |
| §2 "The command line does not use TUI code … what both show lives in the domain module" (`cli_uses_tui` = 0). | Not stated. Today true, except `state_word` sits in `tui/app.rs`. | **Yes** (A-C5). |
| §1 Pre-push hook (`tests/hooks/pre-push`, `git config core.hooksPath tests/hooks`) running fmt, clippy, tests and compliance. | Absent. "CI (when present)" only. | **Yes.** It is cheap, and the shell tests can join it. |
| §4 "Never decide by our own words": a status line, refusal or label is for people; what the code needs travels as a type (`text_decisions`). | Absent. | **Yes.** The stderr matching (A-C4) is the nearest case. |
| §4 "A read that fails is never an answer. Only `NotFound` may mean empty …" (`read_errors_as_defaults` ratchet). | Absent. | **Yes** (A-M5, A-M11, A-C3). |
| §4 "A file that is read and written back whole is changed with `textfile::rewrite` (locked; never written over when it cannot be read, or is in a newer version)". | Absent. `add_key_to`/`forget_in`, `clear_keep_open` and `note_machine_id` are unlocked and check no version. | **Yes**, as a small `textfile::rewrite`-like helper (with `File::lock`). |
| §15 "Don't ignore errors: `let _ =` only for best-effort cleanup, with a comment". | Stix §15 is only "Database: not used", so the general rule was lost with it. | **Yes.** Move it to §4 or keep it under §15 (A-C2). |
| §8 "Closed phases are stable contracts for observable behaviour: CLI output, log lines, file formats, exit codes". | Stix §8 covers the vitals format only. §9 covers the log line. | **Yes.** Name `stix status`'s exit codes 0/1/3 and its output as contracts. |
| §8 "Prefer adding a new function or module over modifying a large existing one when the change is orthogonal". | Absent. | Yes (`setup.rs`, A-C8). |
| §6 Module docs say "when not to use it". Document panics and safety requirements. Prefer examples. | Absent. | Optional. |
| §7 "Test helpers should not hide important setup". "Prefer testing invariants and contracts over implementation details." Integration tests in `tests/` once `lib.rs` exists. | Partly (contracts mentioned). | Yes for the first two. `lib.rs` is not needed. |
| §9 "Distinguish operator-facing messages from internal diagnostics." "Temporary or debug logging is easy to remove." | Absent. | Optional. |
| §20 "The shared keys are handled once, in the shared key layer, never in a screen" (`shared_keys_in_screens` = 0). "A help text has no closing line of its own; the popup adds it." | Partly: F1/? are central, `r` is in two places. | Yes for shared keys. N/A for the closing line. |
| §21 checklist: `tests/compliance.sh` passes (no count rose). Nothing goes around an owner. New public domain items have short docs. Domain logic is testable without the TUI. A second copy was extracted. | Checklist lacks these. | **Yes.** Add a small `tests/compliance.sh` ratchet with the measures that fit stix: `read_errors_as_defaults`, `ignored_results`, `dated_comments`, `errors_matched_by_text`, `bool_parameters`, `value_literals`, `files_over_800_lines`, `functions_over_60_lines`, `commands_outside_cmd`, `cli_uses_tui`. Baselines from this audit: dated comments 2 (plus 7 history references), `let _` 20 outside tests (2 of them commented), text matches 2, files over 800 lines 1. |
| §1 "The formatting rules start after one formatting-only commit". `#[expect]` needs 1.81. MSRV reason `File::lock`. | Stix is formatted from the start. MSRV is the same (1.89). | No change. Note that `File::lock` (1.89) is now available for A-M3. |
| §2 Root helper exception (five files compiled into the root binary). | Not applicable. Stix's root code is `setup.rs`, `sshkey.rs`, `cmd.rs` and `error.rs` in the same binary, plus the bash collector. | Adapt: add one line saying which modules run as root (under `sudo`), so a change there gets root-level review. |
| §10 "Minimise `unsafe`; comment each block." | Stix says "No `unsafe`" (stricter). | Keep stix's. |
| §12–§15 database and serve rules (hash before move, the database wins, one write path through serve, SQL ownership). | Not applicable. | No. |

Stix-only rules (§1 lint settings, §10's tool list, §12 app-health rules, §16 trust rules, §22 collector, §23 packaging) are stricter or not applicable in Magvault. Keep them, and fix the text drift in A-C11.

## Suggested additions to the pending test run

1. **A-S2:** on the hub, `sudo install -d -o vitals -g vitals /var/server-status/files/zz.vitals`. Clients should still show every server, plus one line for `zz`, not HUB.
2. **A-M1:** temporarily `sudo mv /var/server-status/files /var/server-status/files.off`. `stix status` must not say `no problems (0 servers)` with exit 0.
3. **A-M3:** with the dashboard open, run `stix status` in a loop for one refresh. No server should vanish and nothing should be falsely resolved in the log.
4. **A-S1:** after the fix, check the hub's temp file is written under `/var/server-status/`, not in `files/`.
5. **A-S3:** drop a generated 64 KB file with 1,000 units. Each client's log should grow by a bounded amount.
6. **A-M5:** `printf 'x\xc3' >> ~/.local/state/stix/problems.log`, then run two checks. No duplicate headers.
