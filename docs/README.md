# Stix docs

Living documents stay in this folder. Reviews, test reports and mockups live in subfolders.

## Reference

- `PLAN.md` — the design: the vitals file contract, states and problem rules, hub, collector,
  client, setup commands, packaging, the phase record, deferred work and accepted risks. The
  source of truth for behaviour.
- `design-philosophy.md` — the principles stix is built around
- `glossary.md` — every term used in the project
- `architecture.md` — the pieces, how one check runs, where everything lives
- `formats.md` — every file stix writes or reads, and how each is versioned
- `app-health.md` — how other programs report their health to stix (locked specification)
- `tui-cli-parity.md` — every dashboard action and its command-line equivalent
- `../share/help.txt` — the operations guide, shown in the dashboard with F1

## Working on stix

- `coding-rulebook.md` — coding rules for all new and changed code (Magvault's layout)
- `commit-rulebook.md` — how commits are written and what they contain
- `testing-guidelines.md` — how tests are run, from one unit test to a release
- `test-plan.md` — the tests for each phase and step, with their pass conditions
- `test-bot.md` — the testbed and the steps the test bot runs
- `packaging.md` — what the package must do, for the maintainer

## Subfolders

- `audits/` — the technical review that started the plan, and the security audit with what
  happened to each finding
- `tests/` — every testbed report, named `<step>-<commit>-<date>.md`
- `mockups/` — the dashboard's screens, drawn by the code (a test keeps them in step)

The family's shared documents are in `odofad/MagStudio`; Magvault is `odofad/magvault`.
