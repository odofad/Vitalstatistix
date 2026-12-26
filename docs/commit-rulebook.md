# Stix commit rulebook

Rules for commits to this repository, the same as Magvault's. The coding rulebook and
`docs/PLAN.md` take precedence where behaviour is involved.

## 1. One change per commit

- A commit does one thing: a feature step, a set of related fixes, or a docs update.
- Formatting, refactoring and feature changes stay in separate commits (coding rulebook §8).
- Don't mix a behaviour change with an unrelated clean-up.

## 2. Subject line

- Imperative mood: "Add …", "Fix …", "Update …", "Move …".
- About 50–72 characters; hard limit 72. No trailing full stop.
- A scope is optional (`docs:`, `tests:`, `collector:`, `tui:`); lowercase after its colon.

Examples:
- `Fix the About mockup depending on the build's commit (P5-01)`
- `docs: what the stix package must do, for the maintainer`
- `Move test evidence to the test-evidence repo`

## 3. Body

- Needed when the subject alone doesn't say why, or the change is not trivial.
- Blank line after the subject; wrap at about 72 characters.
- Say why, and what the operator sees, not a line-by-line diff. Bullets are fine.
- Name the test or audit item a change closes (P4-06, SA-02, audit S1).
- For a fix from a testbed run, name the commit that was tested and the issue (`fixes #N`).

## 4. What belongs in the same commit

- Code and the docs that describe what it does (`docs/PLAN.md`, `share/help.txt`,
  `docs/formats.md`).
- A change to the vitals file, the problem log or another format, with its readers, fixtures
  and tests (coding rulebook §17).
- A screen change and the regenerated `docs/mockups/stix.md`
  (`STIX_WRITE_MOCKUPS=1 cargo test mockups`).
- A dependency change and the updated `share/third-party.txt` (`tests/third-party.sh --update`).

## 5. What does not belong

- Secrets, private keys, tokens, real hostnames or addresses beyond the documented testbed.
  Fixtures and reports are redacted first (`tests/fixtures/README.md`).
- Test reports, screenshots and logs: they go to the `odofad/test-evidence` repo
  (`CONTRIBUTING.md`).
- Generated files that are ignored (`target/`).
- A drive-by reformat of unrelated files.
- Comments that record history or test dates (coding rulebook §6).

## 6. Co-authors

- Human commits need no trailer.
- When an agent wrote the change, add `Co-Authored-By: <agent> <noreply@anthropic.com>` on its
  own line at the end.

## 7. Before the commit

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass.
- `shellcheck scripts/*.sh tests/*.sh tools/*.sh`, `bash tests/collector_test.sh` and
  `bash tests/check_vitals_test.sh` pass when the collector or a format changed.
- `bash tests/third-party.sh` passes when `Cargo.lock` changed.
- `docs/PLAN.md` and `share/help.txt` are updated if what the operator sees changed.

## 8. Push

- Work goes to `dev2`, on Forgejo only, when the checks above pass, or for docs-only changes.
- Never commit to `dev` or `main` directly, and never force-push them: `dev2` is merged into
  `dev`, and `main` is built from `dev` by `tools/publish-main.sh` (`DEVELOPMENT.md`).
- A change to the collector, setup or the hub lock-down gets a testbed run
  (`docs/test-bot.md`) before the next release.
