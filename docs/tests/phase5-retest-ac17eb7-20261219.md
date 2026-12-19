# Phase 5 retest of P5-01 and P5-02 at ac17eb7 on silly_client (resolute) — 2026-12-19

Tested 18:16–18:18 SAST (UTC+2). Report only; no code changed, nothing pushed.

Times: silly_client runs in UTC, so the `date -Is` stamps below (`+00:00`) are UTC; run times are given in SAST.

## Commit
- Target: `ac17eb7c49a3f84ab487a788a26b37bbd3409c32` `ac17eb7` "Fix the About mockup depending on the build's commit (P5-01)"
- silly_client: checkout `ac17eb7` (detached HEAD, clean), rebuilt with `scripts/install-from-git.sh` (18:16–18:17 SAST), installed `stix 0.1.0 (ac17eb7)`; Ubuntu 26.04.1 LTS, kernel 7.0.0-48-generic
- No reset: started from the state left by the Phase 5 run at 9eb53f3; all four `silly_*` VMs running. Only silly_client was rebuilt; silly_server1 and silly_server2 stay at 9eb53f3, silly_hub at 7378f92.
- Change since 9eb53f3 (code): `src/about.rs` now uses fixed `abc1234` / `2026-12-19` only in test builds (`#[cfg(test)]`) and the real `STIX_COMMIT` / `STIX_COMMIT_DATE` otherwise; the after-the-fact `steady()` replacement in `src/tui/mockups.rs` is gone; the About mockup line 455 in `docs/mockups/stix.md` now has the padding the code draws. Also a docs/PLAN.md note and the committed first-run report (7a5b578).

```text
$ bash scripts/install-from-git.sh
install rc=0
   Compiling stix v0.1.0 (/home/ubuntu/vitalstatistix)
    Finished `release` profile [optimized] target(s) in 44.13s
installed stix 0.1.0 (ac17eb7) from ac17eb7
next: sudo stix setup hub (on the hub), sudo stix setup node (servers), stix setup client (clients)
```

## Results
| ID | Test | Result |
|---|---|---|
| P5-01 | Rust checks (fmt, clippy, `cargo test` 77 tests incl. `mockups`) and `tests/third-party.sh` | PASS |
| P5-02 | `stix --version` and `stix about` show the checkout's commit `ac17eb7` | PASS |
| P5-03 … P5-11 | dashboard tests | stand from the 9eb53f3 run (all PASS) |

Nothing else changed in the dashboard, so P5-03 to P5-11 stand from the 9eb53f3 run (`docs/tests/phase5-9eb53f3-20261219.md`, committed as `7a5b578`), where all nine passed. With P5-01 and P5-02 passing here, P5-01 to P5-11 all pass.

## Failures
None.

## Evidence

### P5-01 · Rust checks (silly_client)
```bash
cargo fmt --check; echo "fmt rc=$?"
cargo clippy --all-targets -- -D warnings; echo "clippy rc=$?"
cargo test; echo "test rc=$?"
bash tests/third-party.sh; echo "third-party rc=$?"
```
```text
ac17eb7c49a3f84ab487a788a26b37bbd3409c32 ac17eb7 Fix the About mockup depending on the build's commit (P5-01)
2026-12-19T16:17:11+00:00
fmt rc=0
clippy rc=0
   Compiling stix v0.1.0 (/home/ubuntu/vitalstatistix)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 4.77s
test rc=0
running 77 tests
test tui::mockups::mockups ... ok
test result: ok. 77 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.97s
third-party: share/third-party.txt matches Cargo.lock
third-party rc=0
2026-12-19T16:17:24+00:00
```
All 77 tests passed, `tui::mockups::mockups` among them (77 lines `test … ok`).

### P5-02 · Version and About (silly_client)
```text
2026-12-19T16:17:33+00:00
$ stix --version
stix 0.1.0 (ac17eb7)
rc=0
$ git rev-parse --short HEAD
ac17eb7
$ stix about
rc=0
                      /\
                     /  \          /\
   _________________/    \        /  \    ____________________
                          \      /    \  /
                           \    /      \/
                            \__/

   V I T A L S T A T I S T I X      exception-only server monitor

Version    0.1.0, built from commit ac17eb7 of 2026-12-19
Copyright  © 2026 Painted Dog TV (Pty) Ltd
Licence    Apache License 2.0, the LICENSE file in the source
Source     https://github.com/odofad/Vitalstatistix
Family     Magvault (camera media archive), MagPlay (player), MagStudio (rules, backups)

Built from 163 Rust crates, each under its own licence:
```
The real build shows the real commit: `stix about` says `built from commit ac17eb7`, and `abc1234` does not appear anywhere in its output. All 163 crates of `share/third-party.txt` are listed in `stix about` (0 missing).

## Fixtures saved
None.

## Left on the machines
- silly_client: `~/vitalstatistix` at `ac17eb7` (detached HEAD, clean), `stix 0.1.0 (ac17eb7)` installed. Temporary logs `/tmp/p5r_install.log`, `/tmp/p5r_clippy.log`, `/tmp/p5r_cargo_test.log`, `/tmp/p5r_about.txt`.
- silly_server1, silly_server2: unchanged (9eb53f3). silly_hub: unchanged install (7378f92); this report uncommitted at `docs/tests/phase5-retest-ac17eb7-20261219.md`.
- All four `silly_*` VMs left running. `magvault-client` untouched, `libvirtd` not restarted.
