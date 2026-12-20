# Release regression and misuse test of 0.1.3 at a6e7af1 (resolute) — 2026-12-20

Git build of `a6e7af1` swapped onto silly_hub, silly_server1, silly_server2 and silly_client
in place of 0.1.2. Report only. Summary of the test bot's report; the 0.1.3 package was not
yet in stable.

**Verdict: fail.** The new SFTP restrictions corrupted uploads. Fixed in `55332fc`
(`docs/tests/fsetstat-retest-55332fc-20261220.md`). Nothing crashed, and almost everything
else passed.

## Build
- `stix --version`: `stix 0.1.3 (a6e7af1)`, 81 crates.
- 96 Rust tests passed; the three shell test scripts passed; the licence list matches
  `Cargo.lock`.

## The blocker: shorter reports were corrupted
- scp in OpenSSH 10 overwrites the old file, then cuts it to the new length with
  `fsetstat`. The hub's new `internal-sftp -P` list denied `fsetstat`, so when a report was
  shorter than the last one, the end of the old one stayed behind.
- The collector still exited 0. A 1,000-byte upload over a 5,000-byte file left 5,000 bytes.
- Healthy servers were hit: once silly_server2 had its full 12-report history, its next 15
  reports arrived corrupted, and it showed STALE and UNREADABLE ("last line is not end=1").
- Fixed problems could stay on screen: silly_server1 kept showing app problems after the app
  was removed.
- Test gap: MU-25 called the fsetstat message harmless. It now checks that a shorter file
  replaces a longer one.

## Regression

| Section | Result |
|---|---|
| Build, lint, unit and shell tests | Pass |
| Swapping 0.1.2 for this build, then `setup hub` | Settings kept; uploads then hit the blocker |
| Collector | Pass |
| Setup from scratch | Pass; the cron test met its written rule, but server2's file was corrupt |
| App health | Pass |
| `stix status` | Pass |
| Security confinement | Pass |
| Dashboard | Pass |
| DISK, CLOCK, DUPLICATE, `hub forget` | Pass |

The client's one empty `.clock-*` file appeared as expected.

## Misuse tests MU-01 to MU-25

Passed (18): MU-01, 02, 04 to 07, 11 to 16 and 18 to 23.

| Test | What went wrong | Status |
|---|---|---|
| MU-25 | Forbidden actions are refused, but the setting caused the blocker | Fixed in `55332fc` |
| MU-10 | After the key list is deleted, `setup hub` makes an empty one but doesn't say to register every machine again | Open, for 0.1.4 |
| MU-03 | It says to run `setup hub` first, then blames a key-only hub and suggests a command that can't work yet | Open, for 0.1.4 |
| MU-08, MU-09 | If the config path is a directory, setup can't repair it and leaves a `.stix-tmp` file. On the client, the error doesn't name the file | Open, for 0.1.4 |
| MU-17 | With nothing free, the hub's collector fails with a raw `printf: write error`, and no DISK warning appears if the disk filled before its last report | Open, for 0.1.4 |
| MU-24 | The next event is joined onto the damaged line, so that log entry is garbled | Open, for 0.1.4 |

Also found: running setup or the collector three times within a minute or so can show
`CPU … for 30 min`, because the rule counts reports, not time. Open, for 0.1.4.

## Not covered
- The package itself, and its upgrade from 0.1.2.
- The 24-hour soak, password login to the hub, and saving new test fixtures.
- Some collector checks ran on only one machine instead of two.
