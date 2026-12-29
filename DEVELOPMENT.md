# Developing stix

This file is on `dev2` and `dev` only; it is not published to `main`.

## Branches

The repository lives on a private Forgejo server; GitHub has a public copy.

- **`dev2`**: all work happens here: code, the working documents, the test scripts and the
  `debian/` changes. It is on Forgejo only.
- **`dev`**: takes finished work from `dev2` by a merge. Nobody commits to it directly.
  Forgejo's `dev` and GitHub's `dev` are kept in sync, so everything on it is public.
- **`main`**: the public branch. It is built from `dev` by `tools/publish-main.sh`, which
  leaves out the paths in `tools/dev-only.txt`. Nobody commits to `main` by hand; a change
  made there is lost at the next publish.

To publish a release, once `dev2` is merged into `dev`, on a clean checkout with `dev` and
`main` up to date:

    git checkout dev
    tools/publish-main.sh
    git log --stat -1 main        # check what changed
    git push origin main dev

Do this only when the testbed has passed the build from the experimental component of the owner's
archive. Publishing the `main` branch builds no package: the maintainer starts the stable build by
hand, and that one publishes to the archive's stable component. That package gets a short check on
two test VMs before real machines upgrade. A merge into `dev` is picked up by
the nightly, which publishes to the experimental component only, and only if the version in
`debian/changelog` is higher than the one there (`docs/PLAN.md`, "Packaging and releasing").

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

Testbed reports are not kept here. They go to the private `odofad/test-evidence` repo; the
older ones, which some documents still name as `docs/tests/<report>.md`, are there under
`Vitalstatistix/docs/tests/`.

## Repository housekeeping

- `CONTRIBUTING.md` and `.forgejo/ISSUE_TEMPLATE/`: how bugs and failed test steps are
  reported, as Forgejo issues.
- `.github/workflows/junk-check.yml`: fails a push or pull request to `main` or `dev` that
  adds large files, media, archives, database dumps, logs, key files or build output.

## Checks before a commit

    cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
    shellcheck scripts/*.sh tests/*.sh tools/*.sh
    bash tests/collector_test.sh && bash tests/web_pages_test.sh
    bash tests/check_vitals_test.sh && bash tests/third-party.sh

`tests/collector_run_test.sh` runs the collector end to end as a normal user
(`docs/testing-guidelines.md`).
