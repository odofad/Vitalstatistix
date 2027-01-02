# Architecture

How stix is put together: the pieces, how data moves between them, and where everything
lives. Behaviour is specified in `docs/PLAN.md`; file formats in `docs/formats.md`.

## The three roles

```text
Server (node), and the hub too          Hub                               Client
cron as root, every 10 min              /var/server-status/files/         stix / stix status
/usr/lib/stix/collect_vitals.sh         one <host>.vitals per server      sftp: list, probe, get
writes <host>.vitals         --scp-->   account `vitals`: SFTP only,  --> judge every file
12-sample history inside       as       chrooted, keys owned by root      problem log
last line end=1              vitals                                       dashboard
```

- **Collector** (bash, root, every server): gathers the vitals, keeps 12 samples of history in
  `/var/lib/stix/history`, writes the file through a temp file, and delivers it. Quiet on
  success; one stderr line on failure. Reads app health files as `nobody`, and the settings of
  programs with a web page as the account that runs them.
- **Hub**: a folder and a locked-down account. It judges nothing.
- **Client** (Rust, the user): fetches, judges, logs and shows. `stix` and `stix status` run the
  same check, so they always agree. `stix web` only copies and lists; it is no check.

## Rust modules

| Module | Does |
| --- | --- |
| `main.rs` | reads the command line and dispatches; nothing else |
| `check.rs` | one check: fetch, judge (with clock skew), record in the log; shared by `stix status` and the dashboard |
| `desktops.rs` | the rest of a check: fetches the desktops after the servers, judges them by their own rules about silence, and records them |
| `side.rs` | servers or desktops: which of the two a report, a cached copy or a log line is about |
| `fetch.rs` | client config and paths; the locks; takes in what `pull.rs` copied: keeps the last good copy, counts bad fetches (`.bad`), tracks machine ids (`.ids`), drops servers the hub no longer has |
| `pull.rs` | the two `sftp` sessions (list and clock probe, then copy by name) into `.incoming.<pid>`, within one time limit |
| `listing.rs` | reads the hub's folder listing: which files are regular, small enough and safely named, and which servers are not gone |
| `future.rs` | how long each file date in the future has been seen (`.future`); the same one for 35 minutes is offline |
| `paused.rs` | the list of paused servers: reading, writing and when a pause is over |
| `setup/pause.rs` | `stix hub pause`, `resume` and `paused` |
| `waits.rs` | how many checks and how long each server has gone without a copy (`.waits`); sets the copy order, and when an old copy is judged by age again |
| `vitals.rs` | parses one vitals file (size and line caps, control characters stripped, `schema=1` first, `end=1` last, required keys); key names as constants |
| `status.rs` | states (fresh, stale, offline), judging all servers, and the order of problems |
| `status/` | `problem` (the kinds of problem, and what makes two the same one), `rules` (the rules about the values in a server's file) and `held` (problems that stay open while their reading is unknown) |
| `config.rs` | what stands where the client's config belongs (a file, a link, a pipe, nothing), and its text; setup and the checks both ask here |
| `private.rs` | reads a file that something else could stand in for; creates the cache folder, the log's folder (both 700) and the log (600) for this user only, and closes ones an older stix left open |
| `problemlog.rs` | the appeared/resolved log: append changes, replay open problems, clear keeping open ones |
| `clock.rs` | UTC parsing and local-time display without a date library |
| `web.rs` | the web pages in a server's file, checked again, and what `stix web` prints |
| `since.rs` | when a problem began, from the samples in its server's file; the time in a log line |
| `setup.rs` | what the setup commands share: questions, checks of names, writing a file as root |
| `setup/` | `hub` (`setup hub`), `keys` (`hub add-key`, `hub forget`), `account` (the hub's two accounts, for servers and for desktops), `stix.conf` (the sshd text for them), `login` (whether the hub's ssh settings let both in), `join` (what `setup node`, `setup desktop` and `setup client` share: the key, the hub's fingerprint, registering), `node` (a node or a desktop) and `client` (what each writes) |
| `smart.rs` | what `setup node` says about the service that comes with smartmontools |
| `sshkey.rs` | ed25519 key and label checks; key-list lines |
| `cmd.rs` | runs external tools: argument lists, timeouts, process-group kill, one-line errors |
| `signals.rs` | TERM, HUP, INT and QUIT end the dashboard, `stix status`, `stix web` and setup’s test fetch properly: their tools are stopped, the terminal is as before |
| `error.rs` | error kinds and context |
| `about.rs` | the About page and `stix about` |
| `tui/` | the dashboard: `app` (state) with `desktops` (that of the desktops' page), `splash` (the first screen) and `pulse` (its drawing), `keys`, `frame` (header and foot line), `view` (dashboard) and `servers` (its list of servers or desktops), `server_page` (one of them), `pages` (log, help, About, overlays), `run` (terminal loop, background check and ping), `look` (colours), `marks`, `words` (what screens say for stored values), `widgets`, `mockups` and the tests |

The help text is `share/help.txt` and the crate list `share/third-party.txt`; both are compiled
into the binary. `build.rs` stamps the commit (`STIX_COMMIT`, `STIX_COMMIT_DATE`).

## One check, step by step

0. Take the check lock (`~/.cache/stix/.lock`): one check at a time per user. It waits
   for another check for as long as one can take that is all right (`fetch::Limits`: 124
   seconds). One that holds the lock longer hangs: this check names it and ends.
1. Two `sftp` sessions within one 90-second limit. The first lists `/files` with sizes, and
   writes and reads back this client's probe file (its time is the hub's clock). The second
   copies, by name, the regular files of at most 64 KB into `~/.cache/stix/.incoming.<pid>/`, at
   about 1 MB/s: at most 500, servers with a good copy in the cache before the rest. Those the
   time ran out for last time are copied first, the longest without a copy ahead
   (`~/.cache/stix/.waits`); then the one that was being copied, and any too large last. If
   the limit passes while copying, what arrived whole is used and one HUB line says "fetch
   did not finish" and how many servers are missing; it is not "unreachable". Exit 255 (no
   connection or login) is HUB "unreachable"; exit 1 (the folder can't be listed) is HUB
   "folder can't be read"; either way the cache stays as it was. Never decided by sftp's
   message text.
2. Each listed file is parsed. A good one replaces the cached copy and its machine id is
   noted; a bad one, one that is too large, or one that couldn't be copied, is counted, and
   two bad fetches in a row make that server UNREADABLE.
   Nothing over 64 KB or unfinished is taken in, and `.incoming.<pid>/` is removed.
3. Servers the hub no longer lists are dropped from the cache. One that was listed but not
   copied (too large, over the 500, out of time) keeps its last good copy. One that was only
   passed over (over the 500, or its turn never came) is not judged either, and keeps the
   state and problems shown last time.
4. Every cached server is judged: state from the file's age, problems from its values and
   history, CLOCK from its timestamp against its arrival (or from a file dated in the
   future), DUPLICATE from its machine ids. A server on an `expect=` line of the config
   that the hub doesn't list is MISSING, and the dashboard gives it a row after the servers with
   a file. Ages and future dates use the hub's clock from
   the probe, or this client's when the probe could not be read (a HUB line says so); a
   client clock more than 5 minutes off gets its own CLOCK line.
   With the hub unreachable, only HUB is new; the problems shown last time are kept as they
   were.
5. Changes against the log's open problems are appended to the log, under the log's own lock.
6. `stix status` prints the list; the dashboard draws it.
   Then, with a `desktop_user=` line in the config, steps 1 to 5 once more for the desktops, in
   `~/.cache/stix/desktops/`, under a lock there, with a shorter time for the listing and the desktops' rules
   (docs/PLAN.md, "Desktops"). The check lock is let go of before that. `stix status --desktops` prints after that; the dashboard shows the
   servers as soon as they are known, and the desktops when they are. In the dashboard the check runs in a
   background thread, and another one reads the keys, so the screen keeps working whatever
   either of them waits for.

`stix web` takes the locks and copies as in steps 0 and 1, prints the web pages of what arrived, and
of the cached copy for what didn't, and removes `.incoming.<pid>/`. The rest it leaves out: nothing
is judged, and the cache, its records and the log stay as they are.

## Where things live

| Where | What | Owner |
| --- | --- | --- |
| `/usr/bin/stix` | the program | package |
| `/usr/lib/stix/collect_vitals.sh` | the collector | package |
| `/etc/cron.d/stix` | runs the collector every 10 minutes | package |
| `/etc/default/stix` | the machine's role and hub | `stix setup` |
| `/etc/stix/node_key`, `known_hosts` | a node's or desktop's key and the hub's host key | `stix setup node`, `stix setup desktop` |
| `/etc/stix/apps.d/` | app health registrations | other packages, root |
| `/etc/stix/web_addresses` | the server's own list of web pages, if it has one | an admin, by hand |
| `/etc/stix/ignored_units` | a desktop's failed units that are no problem, if it has any | an admin, by hand |
| `/var/lib/stix/` | the collector's history, daily SMART result, which tools are stuck (`stuck.<tool>`), and which own list of web pages the journal was told about | collector |
| `/var/server-status/files/` | every server's file (hub) | `vitals` account |
| `/var/desktop-status/files/` | every desktop's file (hub) | `vitals-desktops` account |
| `/etc/stix/authorized_keys/vitals`, `vitals-desktops` | the hub's key lists | `hub add-key`, `hub forget` |
| `/etc/ssh/sshd_config.d/stix.conf` | the lock-down of both accounts | `stix setup hub` |
| `~/.config/stix/` | a client's config, key and hub host key | `stix setup client` |
| `~/.cache/stix/` | last good copies, `.bad`, `.ids`, `.waits`, `.future`, and the same for desktops in `desktops/`; mode 700 | client |
| `~/.local/state/stix/problems.log` | the problem log; mode 600, its folder 700 | client |

## Trust boundaries

- Vitals files are untrusted everywhere they are read: sizes and lines are capped, control
  characters stripped, names checked, and nothing from a file is passed to a tool unless it is
  checked first (ping takes only a parsed IP address).
- A desktop's key and a server's open different accounts on the hub, each locked into its own
  folder; only a client's key opens both (`docs/PLAN.md`, "Hub").
- Root never writes through a path that one of those accounts can change (security audits S1 and
  A-S1: the hub's own file is written in the root-owned folder above `files/`, then moved in).
- App health files are read as `nobody`, so they show nothing a normal user could not read.
- The settings of a program with a web page are read with the rights of the account that runs it,
  and only the address leaves the reading (`docs/PLAN.md`, "Web pages").
- What a stolen node or client key can still do: `docs/PLAN.md`, "Accepted risks".
