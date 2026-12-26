# Developing stix

This file is on the `dev` branch only.

## Branches

- **`dev`**: all work happens here: code, the working documents, the test scripts and every
  test report. The test bot tests `dev` commits, and the maintainer commits `debian/` changes
  here too.
- **`main`**: the public branch. It is built from `dev` by `tools/publish-main.sh`, which
  leaves out the paths in `tools/dev-only.txt`. Nobody commits to `main` by hand; a change
  made there is lost at the next publish.

To publish a release, on a clean checkout with both branches up to date:

    git checkout dev
    tools/publish-main.sh
    git log --stat -1 main        # check what changed
    git push origin main dev

`tests/fixtures/` and `docs/mockups/stix.md` stay on `main`: the package build runs
`cargo test`, and the unit tests read them.

## Working documents

- `docs/PLAN.md`: the design. The vitals file contract, states and problem rules, hub,
  collector, client, setup commands, packaging, the phase record, deferred work and accepted
  risks. The source of truth for behaviour.
- `docs/tui-cli-parity.md`: every dashboard action and its command-line equivalent.
- `docs/coding-rulebook.md`: coding rules for all new and changed code (Magvault's layout).
- `docs/commit-rulebook.md`: how commits are written and what they contain.
- `docs/testing-guidelines.md`: how tests are run, from one unit test to a release.
- `docs/test-plan.md`: the tests for each phase and step, with their pass conditions.
- `docs/test-bot.md`: the testbed and the steps the test bot runs.
- `docs/packaging.md`: what the package must do, for the maintainer.
- `docs/audits/`: the technical review that started the plan, and the audits with what
  happened to each finding.
- `docs/tests/`: every testbed report, named `<step>-<commit>-<date>.md`.

## Repository housekeeping

- `CONTRIBUTING.md` and `.forgejo/ISSUE_TEMPLATE/`: how bugs and failed test steps are
  reported.
- `.github/workflows/junk-check.yml`: fails a push or pull request to `main` or `dev` that
  adds large files, media, archives, database dumps, logs, key files or build output.

## Checks before a commit

    cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
    shellcheck scripts/*.sh tests/*.sh tools/*.sh
    bash tests/collector_test.sh && bash tests/check_vitals_test.sh && bash tests/third-party.sh

`tests/collector_run_test.sh` runs the collector end to end as a normal user
(`docs/testing-guidelines.md`).
