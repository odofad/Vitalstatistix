# Vitalstatistix Coding Rulebook

Standing rules for Stix code. Keep it readable, predictable, and easy to change.

Priority: **readable, predictable, and easy to modify**. Behaviour and safety rules in `docs/PLAN.md` take precedence over style preferences when they conflict.

Sections 1–21 use the same numbers and titles as the Magvault rulebook, so a rule lives in the same place in both projects. A section that does not apply says so in one line. Sections 22–23 are Stix-only.

## 1. Tooling & Enforcement

- Run `cargo fmt` and `cargo clippy --all-targets -- -D warnings` before every commit.
- CI (when present) must fail on formatting or Clippy warnings, and on `shellcheck` warnings in `scripts/`.
- Prefer `#[expect(...)]` with a short `reason` over `#[allow(...)]` when suppressing a lint.
- `rustfmt.toml`: `max_width = 120`, `use_small_heuristics = "Max"`.
- `clippy.toml`: `too-many-lines-threshold = 100`, `allow-unwrap-in-tests = true`, `allow-expect-in-tests = true`.
- `[lints.clippy]` in `Cargo.toml`: `too_many_lines`, `unwrap_used`, `fn_params_excessive_bools` set to `warn`.
- Edition 2021 and `rust-version = "1.89"`, the same as Magvault (ratatui 0.30 needs 1.88). Document both in the README.
- The hub and servers run Ubuntu 26.04 (resolute) only. Desktops may run 26.04 or the newest interim release, 26.10 (stonking) today. So the package must build and pass its tests on both, and every collector reading must be right on both.
- The build uses each release's default `rustc` and `cargo`; `rust-version` stays at 1.89 to match Magvault, and is never raised past what resolute ships.

## 2. Project Structure

Keep it flat while the project is small. A module gets a folder when its file has parts that can be read alone, such as one for each role; what they share stays in the file beside it.

```
src/
  main.rs          # thin: parse args, dispatch to a subcommand or the TUI
  error.rs         # ErrorKind and context
  cmd.rs           # running external tools: argument lists, timeouts (§10)
  sshkey.rs        # ed25519 key and label checks for authorized_keys (§16)
  setup.rs         # what the setup commands share: questions, name checks, writing files
  setup/           # hub, keys (hub add-key|forget), account (the hub's two), login (may they log in), join (what all share), node, client
  smart.rs         # what setup node says about smartmontools' own service
  about.rs         # the About page and `stix about`
  vitals.rs        # parse one .vitals file; key names as constants
  web.rs           # the web pages a server reports, and what `stix web` prints
  since.rs         # when a problem began, from the samples (§17)
  status.rs        # fresh/stale/offline, judging all servers, the order of problems
  status/          # problem (the kinds), rules (about the values in a server's file)
  config.rs        # what stands where the client's config belongs, and its text
  fetch.rs         # client config lines and paths, the locks, cache, last good copy
  pull.rs          # sftp from the hub: list and clock probe, then copy by name
  listing.rs       # the hub's folder listing: which files may be copied
  future.rs        # how long each file date in the future has been seen
  waits.rs         # how long each server has gone without a copy
  private.rs       # files and folders only this user may read
  problemlog.rs    # appeared/resolved log, stix-problems/1
  check.rs         # one check: fetch, judge, log; shared by `stix status` and the TUI
  clock.rs         # UTC parsing and local-time display, without a date library
  signals.rs       # ending properly on TERM, HUP, INT and QUIT
  tui/             # ratatui dashboard: app, desktops, splash, pulse, keys, frame, view, servers, server_page, pages, run,
                   # look, marks, words, widgets, mockups, tests
build.rs           # stamps the commit (STIX_COMMIT) for --version and About
share/
  help.txt         # the help page, compiled in
  third-party.txt  # the crates and their licences, from tests/third-party.sh
scripts/
  collect_vitals.sh
  install-from-git.sh   # build and install from a checkout (development; releases use the package)
packaging/
  stix.cron        # installed as /etc/cron.d/stix
tests/
  fixtures/        # real .vitals files, redacted: healthy, every problem, every unknown
  *.sh             # collector, checker and third-party tests
docs/              # see docs/README.md
debian/            # the package (docs/packaging.md)
```

- `main.rs` stays short.
- Domain logic (parsing, age rules, what counts as broken) lives outside the TUI and is testable without a terminal.
- The TUI only renders state and sends events. Business rules do not live in view functions.
- When you would write the second copy of a helper, extract it instead.
- No multi-crate workspace until there is a clear reason.
- The collector stays plain bash under `scripts/` (§22).

## 3. Naming & Style

Follow the official Rust Style Guide and API Guidelines:

- Types, traits, enums: `UpperCamelCase`
- Functions, methods, modules, variables: `snake_case`
- Constants: `SCREAMING_SNAKE_CASE`
- Conversion methods: `as_` (cheap borrow), `to_` (expensive/owned), `into_` (consumes self)
- Getters: no `get_` prefix
- Prefer methods over free functions when there is a clear receiver
- Use newtypes where the distinction prevents bugs (`Hostname`, `HubAddr`)
- Avoid boolean parameters that are hard to read at the call site; prefer an enum

## 4. Error Handling

Standard library only. Do not add `thiserror` or `anyhow` (§11).

- `error.rs` holds an `ErrorKind` enum and a `.ctx()` helper for human context.
- Callers match on the kind, never on message text.
- Prefer `?`.
- No `unwrap()` / `expect()` outside tests and true invariants; an `expect` message states the invariant.
- Add context at boundaries: scp, ssh, file reads, the config file.
- Never panic on a missing file, bad vitals, an unreachable hub or a failed tool. Show it as a problem or a hub state instead.

## 5. Ownership & Borrowing

- Take `&str`, `&Path`, `&[T]` when the function does not store the value.
- Take ownership when the value is stored or transferred.
- No `.clone()` just to satisfy the borrow checker. Restructure first; make intentional clones obvious.
- Prefer iterators over index loops when the intent is clearer.

## 6. Documentation

- Module docs (`//!`) on anything non-trivial: what it does and its invariants.
- Public items in domain modules: a first sentence of about 15 words or fewer; `# Errors` when they return `Result`.
- Comments explain **why**, not what, and not history. No dates in comments.

## 7. Testing

- Unit tests live next to the code (`#[cfg(test)]`).
- The contracts are the tests: vitals parsing, the age rules and every problem rule, each against `tests/fixtures/`.
- Every fixture is a real collector output, saved from a run, not hand-written.
- One focused test that would have caught a real bug beats broad happy-path coverage. A regression test for every bug found on a real machine.
- Poll instead of fixed sleeps. Test doubles are labelled as such.
- The collector: `shellcheck` clean. Before a release it runs on two 26.04 machines and on one with the newest interim release (26.10 today), and its readings are compared with what the machine itself shows.

## 8. Change & Extensibility

- When behaviour in `docs/PLAN.md` changes, update it in the same commit.
- The vitals file format is a contract once released. A change that an older client would misread (a value with a different unit, range or sense, a key removed or renamed, or a changed order rule for `end=1`) means bumping `schema` (§17) and updating the plan, the collector, the parser and the fixtures together. Measuring the same thing more correctly keeps `schema`, and the changelog names it: the same machine can report a different number after an upgrade (`docs/formats.md`).
- Keep a module's public surface small.
- Avoid deep trait hierarchies and heavy generics; concrete types are easier to read.
- Formatting, refactoring and feature changes go in separate commits. Commit messages follow `docs/commit-rulebook.md` (the same as Magvault's).

## 9. Logging & Observability

- Operator-facing messages go through the TUI or the CLI output helpers, never raw `println!` in library code.
- The problem log (`~/.local/state/stix/problems.log`) line format is a contract: changing it means updating the docs and tests in the same commit.
- Log appearances, resolutions, unreadable files and hub failures with enough context to diagnose later.
- The collector is quiet on success and writes one line to stderr on failure (§22).

## 10. Unsafe & External Commands

- No `unsafe`.
- Allowed external tools: `sftp`, `ssh`, `ping`, `date +%z`, `hostname`, `id` (client); `ssh-keyscan`, `ssh-keygen`, `hostname`, `id` (setup); `systemctl is-failed`, `smartctl --scan` and `-i`, the collector with `--check-web-list` (setup node); the collector with `--settings` (setup hub, node and desktop); `sshd -t` and `-T`, `systemctl try-reload-or-restart ssh`, `useradd`, `install`, `chown` (setup, as root); `kill` (only to stop a timed-out process group). Anything else needs a reason in the plan.
- No shell: run tools with `std::process::Command` and an argument list. No string building of commands.
- Every external tool gets a timeout, and is stopped as a process group when it runs past it.
- Validate hostnames, addresses and paths before passing them to a tool.
- Treat scp'd files and tool output as untrusted.
- Run tools with `LC_ALL=C` when their output is parsed.

## 11. Dependencies

- Ratatui (with its crossterm backend), 0.30, the same as Magvault, and no crate that ratatui doesn't already bring.
- One of those is named in `Cargo.toml` only when stix needs it itself and the standard library can't do it: `signal-hook`, to give the terminal back when a signal ends the dashboard. Its version is the one ratatui brings, so `Cargo.lock` and the vendored crates gain no package.
- Pin in `Cargo.lock`, and commit it.
- Review the features enabled for each dependency.
- Crates are vendored for the package build, by the package server (§23).

## 12. Data Integrity

- Write to a temp file, then rename, on the same filesystem (collector on the hub, client cache, problem log export).
- A vitals file is used only if its last line is `end=1` and every required key is present; otherwise the last good copy stays.
- A check that cannot run reports `unknown`, never `healthy` or `0`.
- App health (`docs/app-health.md`): only root-owned registrations in a root-owned `/etc/stix/apps.d` are read, and health files are read as `nobody`, so an app's file can never show the collector anything a normal user could not read.
- Web pages (`docs/PLAN.md`, "Collector"): a program's settings are read with the rights of the account that runs it, never as root in its place, and an address counts only when the machine has it. Of what they hold, only the address may be printed, kept or passed on.

## 13. One Write Path

- Nodes write only their own file on the hub, through the collector. Clients write only their own empty clock probe (`/files/.clock-<host>-<user>`), nothing else. Only `stix hub add-key` and `stix hub forget` write the key lists, `/etc/stix/authorized_keys/vitals` and `vitals-desktops` (root-owned; neither account ever owns anything it authenticates with). Root never writes through a path that one of these accounts can change.
- A server's key goes only in the servers' list and a desktop's only in the desktops'; only a client's goes in both.

## 14. Typed Vocabulary

- No string literals for states, problem kinds or vitals keys.
- `State` (`Fresh`, `Stale`, `Offline`) and `ProblemKind` (`Hub`, `Offline`, `Missing`, `Stale`, `Unreadable`, `Duplicate`, `Zfs`, `Smart`, `Disk`, `Unit`, `Check`, `Apps`, `App`, `Logins`, `Fail2ban`, `Clock`, `Cpu`, `Mem`, `Gpu`) are enums with `as_str()` for display and the log.
- Vitals key names are constants in `vitals.rs`; the collector's key list matches them.

## 15. Database

- Not used. The vitals files are the only data.

## 16. Trust Boundaries

- Vitals files are untrusted input: parse strictly, cap line and file length, strip control characters.
- `stix hub add-key` runs as root through `sudo`: accept only one well-formed `ssh-ed25519` public key and a label of `[A-Za-z0-9._-]`; refuse everything else.
- Never log or store a password, and never accept one as an argument. Passwords are typed only into `ssh` and `sudo` prompts.
- Never log private keys.
- What a client keeps about the servers is for its user only: the cache folder and the log's folder are mode 700, the problem log and an exported log 600, from the moment they are created (`private.rs`).
- A time limit in the collector counts the time since boot (`uptime_now`), never bash’s `SECONDS`, which jumps when the clock is set. What a limit is around must be all of it: a helper such as `awk` can stall as well as the tool it reads from.
- The collector runs no app code: apps report through health files only (`docs/app-health.md`). Health-file text is untrusted: made ASCII, stripped of `|`, `=` and control characters, and cut to 120 characters before it enters a vitals file.

## 17. File Formats

- A version line at the top: vitals files start with `schema=1`; the problem log starts with a header line naming its version.
- A round-trip test for every format Stix writes or reads.
- Control characters escaped on screen and in the log.

## 18. Size Limits

- Aim for functions under about 60 lines.
- Split anything over 100 (or explain why not).
- Split files over about 800 lines.

## 19. Global State

- Only the documented globals: the output sink and the config path.
- Never cache a failure: "hub unreachable" and "tool not found" are checked again on every refresh.

## 20. TUI

Keyboard first, the same keys as Magvault where they overlap:

| Key | Meaning |
|-----|---------|
| Esc | Back / close detail, log, or ping overlay |
| q | Quit (main screen only, and where the window is too small; there every other key but Ctrl-C is ignored) |
| Ctrl-C | Quit, from every page, window and the splash; not in the foot line |
| ↑↓ | Move in the focused list |
| Tab / ←→ | Switch panes |
| Enter / d | Open detail |
| p | Ping selected server (Servers pane) |
| r | Refresh (re-fetch now) |
| l / L | Full log screen |
| c / e | Clear (asks first) / Export, on the log screen |
| ? / F1 | Help (and `a` there for About) |

- One shared set of widgets. Popups sized from their wrapped lines.
- Every TUI action has a CLI equivalent, or is listed as a gap in `docs/tui-cli-parity.md`. `stix status` prints the current problems and exits non-zero if there are any.
- Colours are named for what they are for, only in `look.rs`: text (values and names, the brightest), quiet (labels, hints, units, times), line (borders and rules, never text), accent (where you are, what runs now, the program's name; little of it), good, look (needs a look) and stop (failed or refused; rare), on one ground, and a bar behind the selected row. There is no setting for any of it.
- `NO_COLOR`, `TERM` and `COLORTERM` decide how many colours the terminal gets: exact, 256, 16 or none. Every screen says the same without colours; there the pane in use has a double border.
- Marks, only in `marks.rs`, each with its word: ✓ done or checked, ● happening now (in the good colour for a link that is up, `Mark::Live`), ○ not yet, `!` needs a look, ✖ failed or refused, ▶ the selected row, — no value. A state that fits none is a question for the design, not a new mark.
- A stored value reaches a screen only through the table in `words.rs`.
- Tables: heads in quiet capitals, columns as wide as their content needs up to a limit, the same in every row. The free text gets the rest; only that and a very long name end in `…`. What a list leaves out is counted (`+2 more`, `3 more below`), and the selected row is always whole on the screen.
- On a server's page a reading takes its mark from `status::content_problems`, the rule that lists the problem; the page has no limits of its own. Readings from before (the server is offline, can't be read or was left out) are all quiet, marks too, under a line with their time. The state of a server whose files can't be read is ✖ unreadable, never ✓ fresh, unless it is offline. A label is quiet, its value in one column with the others, and what is too long goes on under it (`widgets::flow`).
- A server's web pages have a pane of their own under both columns, only when there are any, with the time of the report at the right end of its title's line. No entry has a mark but the — of one without an address: it is a directory, never a state. An address never goes on in a second line, and its host is there whole or not at all.
- Pages cut nothing: they scroll, and where the panes of a page are higher than the screen, the last row counts the lines that don't show. The heads of a table stay.
- A pane in which nothing can be selected is never the one in use, and has no ▶.
- An age on a screen comes from `clock::ago`: just now, 1 min ago, 3 h ago, 2 days ago.
- Dates on screens are 27 Dec 2026, with time 27 Dec 2026 17:22; files, logs, exports and command output keep ISO.
- Widths are columns as ratatui measures them, never a count of characters. No line is longer than its pane.
- The splash (`splash.rs`, its drawing alone in `pulse.rs`) is the first screen of the dashboard, never of a command: 3 seconds, or until a key, which does nothing else but Ctrl-C, which quits. It holds nothing up: the first check starts before it. It ticks only what really is done, and never tells of a failure. It counts as seen once it was drawn, not in a window too small for it. Nothing in it blinks or moves but the ticks and the line under them.
- The header, one line on every page and an empty line under it (`frame.rs`): the program's name, the page, and what is open on it after `>`, on the dashboard the number of serious problems and of warnings instead, for a client that reads desktops of both pages, with the open one's name in bold; then this computer's name, the hub's state, and the last and next check. It claims nothing before the first check ends, and after one that failed the time is that of the last good one. When it is too long, the computer's name is cut first, then the name of what is open.
- The foot line, one on every page: only keys that do something right now, the likeliest first, six at most, three spaces apart. `frame::next` alone decides which, and a test presses each of them. A message takes the line's place, with its mark, until the next key; one about a check goes when the next check starts; nothing else stands there.
- Panes have a rounded border with the title in it and the count after the title (`Problems 14`). The border and title of the one in use are in the accent colour; that is the window, while one is open.
- No mouse required.

## 21. Checklist Before Merging

- [ ] `cargo fmt`, `cargo clippy -D warnings` and `shellcheck` clean
- [ ] Unit tests pass against every fixture
- [ ] No new string literals for states, problem kinds or vitals keys
- [ ] No new `unwrap`/`expect` outside tests/invariants
- [ ] Every new external command has a timeout and an argument list, no shell
- [ ] Format or log wording changes are in the plan, the fixtures and the tests
- [ ] `docs/PLAN.md` updated if observable behaviour changed
- [ ] Collector still uses only ordinary OS tools

---

## 22. Collector Scripts (Stix-only)

- `#!/usr/bin/env bash` with `set -euo pipefail` and `export LC_ALL=C`.
- Every probe runs its tools through `run` or `limited`: one that fails never stops the report, and one that runs past `PROBE_SECONDS`, or writes more than `OUTPUT_MAX`, gives `unknown`.
- A check that cannot run writes `unknown`; an absent optional tool writes `not_present`.
- Every value goes through `kv()`, which strips `=`, newlines and control characters.
- Network steps use `ConnectTimeout`, `BatchMode=yes`, the node's own key and `/etc/stix/known_hosts`; the whole delivery runs under `timeout`.
- One run at a time (`flock`). Quiet on success; one stderr line on failure.
- `shellcheck` clean; no warnings disabled without a comment saying why.

## 23. Packaging & Releases (Stix-only)

- `debian/changelog` is committed before every package build, so git always matches the published package.
- Crates are vendored into the source package; the build runs `cargo build --release --offline --locked`. The package server vendors them (`cargo vendor --locked`) when it makes the orig tarball; nobody does it by hand for a release.
- Every release follows "Each release" in `docs/PLAN.md`: the testbed passes its checks on the nightly's build of `dev`, installed from the archive's experimental component; only then does the maintainer start the stable build, by hand, on the owner's package server. It builds the `main` branch for 26.04 and 26.10 and publishes to the archive's stable component only if both succeed. Real machines upgrade after the short check of that exact package.
- Each release is tagged (`debian/<version>`).

---

Sources: the Magvault coding rulebook (same section layout), Official Rust API Guidelines and Rust Style Guide, and `docs/audits/technical-review-20261217.md`.
