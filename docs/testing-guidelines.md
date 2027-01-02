# Testing guidelines

How stix is tested, from a single unit test to a release. Rules for writing tests are in the
coding rulebook (§7); the list of tests per phase is `docs/test-plan.md`; the steps for the
testbed are `docs/test-bot.md`.

## 1. On your machine (every change)

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                                  # unit tests, draw tests, the mockups test
shellcheck scripts/*.sh tests/*.sh tools/*.sh
bash tests/collector_test.sh                # collector functions, 2 to 3 minutes because of its
                                            # wide time limits; run once as root too
bash tests/web_pages_test.sh                # the search for web pages, with made-up settings (not as root)
bash tests/check_vitals_test.sh             # the vitals checker against every fixture
bash tests/collector_run_test.sh            # a full collector run in a temp folder (not as root)
bash tests/sshd_test.sh                     # what sshd makes of the hub's two accounts (needs openssh-server)
bash tests/third-party.sh                   # share/third-party.txt matches Cargo.lock
```

`bash tests/collector_test.sh --drives` is not part of the normal run: it plays 240,000 made-up drive
histories in about 15 minutes, and fails above 17 misses (the report looks well while a failing drive
is unaccounted for) or 40,050 false alarms. Run it after a change to how drives are judged. The
accepted limit behind the 17 is in `docs/PLAN.md`, "Accepted risks".

The two collector tests send signals, so run them in the foreground and without `nohup`. Where
Ctrl-C, or for `collector_test.sh` SIGHUP, is ignored, they stop at once with exit 2 and say so.

None of these touch the system: setup commands and root-only paths are tested against temp
folders, and `stix setup` itself is never run on a developer machine.

## 2. What the Rust tests cover

- **Contracts:** vitals parsing, every state and problem rule, the problem log's format and
  replay, against the real files in `tests/fixtures/`.
- **Regressions:** a test for every bug found on the testbed, named after it (for example the
  P4-06 unreachable-hub log test, the audit S1 symlink test).
- **Screens:** the dashboard and every page drawn into ratatui's test backend at 150 x 42 and
  120 x 36, plus the keys.
- **Mockups:** `docs/mockups/stix.md` is drawn by the code; the `mockups` test fails when the
  file and the screens differ. After a deliberate screen change:
  `STIX_WRITE_MOCKUPS=1 cargo test mockups`, and commit the file with the change.

## 3. Fixtures

`tests/fixtures/*.vitals` are real collector output, saved on the testbed, with hostnames,
addresses, login names and sudo records redacted (`tests/fixtures/README.md`). A new problem
rule gets a fixture, or a test that edits one, never a hand-written file from scratch.

## 4. The testbed

Names such as `{HUB}` are placeholders (`docs/test-bot.md`, "The placeholders").

Four Ubuntu 26.04 VMs on one VM host: `{HUB}` ({HUB_WG} on WireGuard), `{SERVER1}`
(.2), `{SERVER2}` (.3) and `{CLIENT}` (.4). They hold another project's data:
they are restored only with the owner's explicit yes for that run, and their disks are never filled. A round upgrades stix in place and puts
the installed stable version back (`docs/test-bot.md`). A test
bot runs the steps in `docs/test-bot.md` against a named commit and writes a report, which goes
to the `odofad/test-evidence` repo. Each failed step becomes a Forgejo issue
(`CONTRIBUTING.md`).

A fifth VM, `{INTERIM}` (.5), runs Ubuntu 26.10 and stands in for desktops on the interim
release. It is a node, a desktop or a client. It holds none of the other
project's data, so destructive steps run there and only there, on a throwaway hub where they need one
(`docs/test-bot.md`). It has no graphical login, no real SMART, no
GPU and no separate `/home`. It has no clean image, so a
test there puts back what it changed.

- Every report names the commit, quotes the output it relies on, lists failures with their
  evidence, and says what was left on the machines.
- A failure is fixed in the code, then retested at the new commit; the bot never retries a
  failure until it passes.
- The dashboard is tested in `tmux`, read with `tmux capture-pane`.

## 5. Before a release

- Everything in section 1 passes at the release commit.
- The nightly has built that code for 26.04 and 26.10 on the owner's package server, and the
  package checks in `docs/packaging.md` pass on testbed machines that installed it from the
  archive's experimental component, including an upgrade from the version before.
- Only then is the stable build started (`docs/PLAN.md`, "Each release"). The package it
  publishes gets the short check P6-01 (`docs/test-plan.md`) before real machines upgrade.
