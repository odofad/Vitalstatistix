# Stix app health specification

Status: **locked**, 18 December 2026, agreed with the Magvault side. The collector side is built and tested: AH-01 to AH-10 passed on 19 December 2026 at `c77c696` (report `app-health-c77c696-20261219.md`, kept with the project's test evidence). The client's APP and APPS rules are part of phase 4 (`src/status.rs`) and passed P4-10; APP lines keep the app's own order (retested at `6a085d3`).

## Summary

Any program reports its health to stix by keeping one small **health file** and registering it once with stix. The collector reads each registered file every 10 minutes and writes the result as two optional keys in the vitals file; the client shows an APP problem next to ZFS and SMART. Stix runs no app code and knows nothing about any particular program.

**Status: approved 18 December 2026.** This replaced the executable “app checks” draft and the earlier Magvault-only proposal. It folds in the Magvault side’s reply (stable lines, ASCII records, no logging on every write) and the eight decisions listed under Decisions made. Built and tested; see the status line at the top.

## How it works

Everything is a file: the app writes its state, root says where to find it, and stix only reads.

1. **The app keeps a health file**, for example `/run/magvault/health`, rewriting it as its own user while it runs, or at the end of each run for a tool that only runs now and then.
2. **The app is registered once**: its package (or an admin) installs a root-owned `/etc/stix/apps.d/<name>` that names the file and how old it may get.
3. **The collector reads it** every 10 minutes, as the user `nobody`, and judges it: fresh and ok, fresh with problems, too old or missing, or unreadable.
4. **The result goes into the vitals file** as `app_<name>` and `app_<name>_problems`.
5. **The file reaches the hub and the clients** as now.
6. **The client shows** one APP problem line per problem, such as `MAGVAULT  store01  pool-02 drive EXAMPLE0001 failing`, until the app reports it gone.

Removing the registration removes the keys, and any open APP problems for that app clear.

## The health file (for app authors)

The health file says what is wrong **now**, not what happened: its answer is right again after any restart. Its first line names the format, and stix reads only three kinds of line.

```text
format: app-health/1
at: 2026-12-18T11:40:00Z
state: problem
problem: serve not accepting commits
problem: pool-02 drive EXAMPLE0001 failing
```

| Line | Rule |
| --- | --- |
| `format: app-health/1` | Required, and must be the first line |
| `state: ok` or `state: problem` | Required, once |
| `problem: <text>` | One per current problem, most serious first. Only the first 5 are used |
| `at: <UTC time>` | Optional, for people reading the file; stix does not use it |
| anything else | Ignored, so an app can add its own lines |

**Rules for apps**

- **Keep it fresh.** Rewrite the file at least as often as the `max_age_minutes` you register, even when nothing changed: its modification time is how stix knows the app is alive. A long-running app rewrites it every minute or so; a tool that runs nightly writes it at the end of each run.
- **Write it atomically**: write a temporary file in the same folder, then rename it over the old one, so stix never reads half a file.
- **Make it world-readable** (mode `0644`). Stix reads it as `nobody`, so it must hold nothing secret, and every folder above it must let others pass through (the x permission, as /run/magvault with mode 755 does).
- **Keep it small**: stix reads at most the first 4 KB.
- **The same problem prints the same line on every run.** Stix matches problems by their text, so a time, count or percentage in a line makes the problem log fill with appear/resolve pairs.
- **Write problem lines in plain ASCII.** Stix turns other bytes into `?`, removes `|`, `=` and control characters, and cuts each line to 120 characters.
- **Put the broken thing first and keep it short**: `pool-02 drive EXAMPLE0001 failing`, not `ERROR at 14:02: …`. Don’t repeat the app or host name; stix shows both.
- **Writing the file must not add to the app’s own logs or state.** It happens every minute or every run.

## Registering an app

Root decides which apps are watched and where their files are, with one file per app in `/etc/stix/apps.d/`. Usually the app’s package installs it; by hand it is one `install` command.

```text
# /etc/stix/apps.d/magvault
health=/run/magvault/health
max_age_minutes=5
```

| Item | Rule |
| --- | --- |
| File name | The app’s name: 1–32 characters of `[a-z0-9-]`, starting with a letter or digit, and not ending in `-problems` (its key would be another app’s problems key). No dots, so `magvault.dpkg-old` and editor backups are ignored |
| Owner and mode | A regular file owned by `root`, not writable by group or others (mode `644`) |
| `health=` | Required. An absolute path of `[A-Za-z0-9._/-]`, at most 1,024 characters, with no `..`. The file can live anywhere; `/run/<app>/health` is suggested |
| `max_age_minutes=` | Optional, whole minutes from 2 to 2880 (48 hours); default 15. A nightly tool uses about `1560` (26 hours) |
| Other lines | Blank lines and lines starting `#` are ignored; anything else makes the registration invalid |
| Folder | `/etc/stix/apps.d/` owned by `root`, not writable by group or others (mode `755`) |
| Count | Up to 16 apps |

## Collector behaviour

The collector trusts only what root set up, and reads each app’s file with no more rights than any user on the machine. It runs no app code, so there is nothing to time out except one bounded read.

1. **Find registrations.** List `/etc/stix/apps.d/` in name order. No folder means no apps and no keys.
2. **Check the folder.** It must be owned by root and not writable by group or others. If not, no registration is read and the collector writes `apps_dir=unsafe`.
3. **Check each registration.** A name that breaks the naming rule is ignored with no key. A registration that is not a regular file, not owned by root, writable by group or others, or invalid is reported as `unknown` with its reason (`skipped: registration not owned by root`, `bad registration: health= missing`). Past 16 apps, each extra one is `unknown` with `skipped: more than 16 apps`.
4. **Check the health file exists**, as root (no contents are read), under a 5-second limit of its own: on a dead network folder the answer is `unknown`, and the file is left alone until the stuck process is gone. Missing means `problem` with the record `not updating`.
5. **Read it as `nobody`**, under a 5-second limit: the file’s modification time and at most its first 4 KB, only if it is a regular file. Because `nobody` can read only what anyone can, a health file replaced by a link to `/etc/shadow` or any private file yields nothing; no link checks are needed and there is no race between checking and reading. Not readable by `nobody`, not a regular file, or too slow gives `unknown` with the reason.
6. **Judge the age.** Older than `max_age_minutes` means `problem` with `not updating`.
7. **Judge the contents.** A first line other than `format: app-health/1` gives `unknown` (`unknown format`). `state: ok` gives `ok` and `none`. `state: problem` gives `problem` and the cleaned `problem:` lines; with none, the record is `problem reported, no details`. A missing or other `state:` gives `unknown` (`no state`).
8. **Clean the records.** Non-ASCII bytes become `?`; `|`, `=` and control characters are removed; trimmed; blank ones dropped; cut to 120 characters; first 5 kept; joined with `|`.

When the collector runs as a normal user (only in tests), it accepts registrations and a folder owned by that user and reads health files directly. The cron run is always root. App states are not kept in the history block.

## Vitals file keys

Each registered app adds two keys after `smart` and before `history_count`; a machine with no registrations has none, so every existing file stays valid.

| Key | Values | Example |
| --- | --- | --- |
| `app_<key-name>` | `ok`, `problem`, `unknown` | `app_magvault=problem` |
| `app_<key-name>_problems` | 1–5 records separated by `\|`, or `none` | `app_magvault_problems=serve not accepting commits\|pool-02 drive EXAMPLE0001 failing` |
| `apps_dir` | `unsafe`; present only when the folder failed its check | `apps_dir=unsafe` |

- **Key names.** `<key-name>` is the app’s name with `-` turned into `_`: `resolve-sync` becomes `app_resolve_sync`. App names never contain `_`, so the client turns it back for display: `RESOLVE-SYNC`.
- **Value rules.** `ok` pairs with `none`; `problem` has at least one record; `unknown` has exactly one record giving the reason.

**Contract changes** in `docs/PLAN.md`:

1. **Clients ignore keys they don’t know.** The parser was written that way from the start (phase 4).
2. **Adding an optional key stays `schema=1`.** `schema` changes when an older client would misread a file, such as when a key is removed or renamed or its values get a different unit, range or sense (rulebook §8).

`tests/check_vitals.sh` learns the new keys; files without them check exactly as today.

## Client rules

App problems behave like ZFS and SMART: a state shown while it lasts, with no “three drops in a row” rule, one Problems line per problem.

| Problem | Raised when | Cleared when | Problems line |
| --- | --- | --- | --- |
| APP | `app_<name>=problem`; one per record | that record is gone, the app is `ok`, or its keys are gone | `MAGVAULT  store01  pool-02 drive EXAMPLE0001 failing` |
| APPS | `apps_dir=unsafe` | the key is gone | `APPS  store01  /etc/stix/apps.d is unsafe; no app health read` |

- **Typed vocabulary (rulebook §14):** `ProblemKind::App` and `ProblemKind::Apps` are fixed variants; the app name and record are data carried with them.
- **Identity:** server + app + record text. The problem log records each appearance and resolution.
- **`unknown`** shows in the detail view, with its reason (`MAGVAULT health: unknown — unknown format`). It ends no problem: an APP problem that was open stays, with `reading unknown since …` after it, also while `apps_dir` is unsafe. After three reports in a row without an answer there is a CHECK, `magvault gave no answer`, as for every other reading (`docs/PLAN.md`).
- **Stale and offline vitals files:** APP problems follow the rule phase 4 sets for ZFS and SMART.
- **Servers pane:** no colour change.
- **Detail view:** one line per app with its state and records.
- **`stix status`** lists APP problems and exits non-zero while any exist.

## Magvault as the first app

Magvault’s own reply already designed its side as a health file; under this specification only the format name changes and the check script becomes a two-line registration.

- **The health file:** serve rewrites `/run/magvault/health` every 60 seconds, atomically, even when nothing changed, mode `0644`, in a folder others can pass through (`/run/magvault`, mode `755`). First line `format: app-health/1`, then `at:`, `state:` and up to 5 `problem:` lines, most serious first.
- **What serve reports:** not accepting commits; a failed encode or zmag copy (until retried or succeeded, or for 7 days); an integrity error; a zmag pool not ONLINE; a drive marked failing; a missing root.
- **The registration**, installed by hand on the Magvault server until Magvault’s package exists:

```text
# /etc/stix/apps.d/magvault
health=/run/magvault/health
max_age_minutes=5
```

- **A stopped or hung serve** stops rewriting the file; within 5 minutes plus up to one 10-minute collector cycle, stix shows `MAGVAULT  store01  not updating`. That catches a hung serve, which `failed_units` cannot.
- **The same file for every reader:** `magvault status --check` and Magvault’s remote `health` request read it too, so stix, Magvault’s screens and remote tools always agree.

* **The folder comes and goes with serve:** serve’s systemd unit creates it (`RuntimeDirectory=magvault`, `RuntimeDirectoryMode=0755`), so when serve stops the file disappears and stix reads it as `not updating`, the right answer.
* **Wording when serve is down:** stix shows `not updating`; Magvault’s own readers keep their own 5-minute rule and say `serve not running`. Same meaning, different words, kept on purpose: the one exception to “every reader agrees”.

**First trial on the Magvault server**, once both sides are built: a healthy Magvault gives `app_magvault=ok`; a failed copy gives its record; stopping serve gives `not updating` within 15 minutes; starting it again clears it.

## Tests and rollout

The stix side was a small step of its own between phases 3 and 4: the collector and its tests first, the client rules with the other problem rules in phase 4. Both are done and tested.

### Tests

- **Parser checks** in `tests/collector_test.sh`: record cleaning (non-ASCII, `|`, `=`, control characters, 120 characters, 5 records), app-name and key-name rules, registration parsing (`health=`, `max_age_minutes=` limits, comments, bad lines), and health-file parsing (format line, states, problem lines).
- **A full run** in `tests/collector_run_test.sh`, as a normal user with a temporary `apps.d` and health files: fresh `ok`; `problem` with 7 long and non-ASCII lines (5 kept, cleaned, cut); stale; missing; wrong format; no state; a group-writable registration (skipped); a bad name (no key); 17 registrations (the 17th skipped). The output passes `check_vitals.sh`.
- **Testbed steps** on a test server, as root: a real registration in each state; a health file with mode `0600` and one in a `0700` folder (both `unknown`, not readable by others); a health file replaced by a link to `/etc/shadow` (`unknown`, and nothing of `/etc/shadow` in the vitals file); a FIFO (`unknown` within 5 seconds, no hang); a group-writable `apps.d` (`apps_dir=unsafe`); the keys arriving on the hub.
- **Phase 4:** fixtures with app keys captured on the testbed, and unit tests for the APP and APPS rules.

### Rollout

1. **This specification:** approved. *(done)*
2. **Magvault side:** agreed to `format: app-health/1` and the registration (18 December 2026). *(done)*
3. **Collector:** `docs/PLAN.md`, the rulebook (§12 and §16), `check_vitals.sh`, the collector and its tests; testbed run AH-01 to AH-10 at `c77c696`. *(done)*
4. **Magvault** builds its health file; first trial on the Magvault server. *(Magvault's side)*
5. **Client:** the APP and APPS rules, P4-10. *(done)*

Stix ships a commented example registration and health file (`packaging/examples/`, installed as `/usr/share/doc/stix/examples/`) for other apps to copy.

## Decisions made

All questions are settled, and the Magvault side confirmed the format name on 18 December 2026.

| # | Question | Decision |
| --- | --- | --- |
| 1 | Executable checks or files? | Health files only; the collector runs no app code |
| 2 | How age is measured | The health file’s modification time; `at:` is for people |
| 3 | `max_age` | `max_age_minutes`, whole minutes, 2–2880, default 15 |
| 4 | Missing health file | A problem, `not updating`, same as too old |
| 5 | States | `ok` or `problem`; anything else, or a wrong format, is `unknown` |
| 6 | Safety | Root-owned registrations and folder; health files read as `nobody`, at most 4 KB, regular files only, 5-second limit |
| 7 | Limits | 16 apps, 5 records per app, 120 ASCII characters per record |
| 8 | Format name | `app-health/1` (confirmed by the Magvault side; listed in Magvault’s formats as an outside format owned by stix) |
| — | Stable problem lines | A contract rule (Magvault reply) |
| — | Bytes or characters in the 120 cut | Records are ASCII, so both are the same (Magvault reply) |
| — | Writing the file and the app’s logs | Writing the file must not add to them (Magvault reply) |
| — | `unknown` | Detail view only for v1; since 0.1.6 it keeps an open problem and leads to a CHECK |
| — | Normal-user tests | Accept registrations owned by that user; cron always runs as root |
| — | Where it sits in the plan | Its own step between phases 3 and 4, after the soak |
