# Package upgrade test of 0.1.4 (b6a833c) on the four silly_* VMs (resolute) — 2026-12-20

Tested 12:28–15:02 SAST (UTC+2). Report only; no code changed, nothing pushed, this file uncommitted.

**Verdict: pass.** The stable PPA package upgrades 0.1.2 cleanly, uploads stay correct over
2 h 10 min of cron with shorter reports after longer ones, and the hub restrictions hold.

## Commit
- Package: `stix 0.1.4-1~resolute1` from `ppa:odofad/stable`, amd64, SHA256
  `7dc8a0b3c8c614305b9469790877af90da01d491ff0de68328f7993abf527e83`
- All four VMs: `stix 0.1.4 (b6a833c)`, Ubuntu 26.04.1 LTS, kernel 7.0.0-48-generic
- Packaging (`a07e612`): `debian/changelog` 0.1.4-1, `STIX_COMMIT = b6a833c`, `Cargo.toml` 0.1.4: all agree
- Clean backups restored: yes, about 03:45 SAST; then 0.1.2 from stable, and over 8 hours of cron on 0.1.2

## Results
| ID | Test | Result |
|---|---|---|
| UPG-1 | `apt-get upgrade` 0.1.2 -> 0.1.4, four VMs | PASS: exit 0, only stix upgraded, `dpkg -V` clean |
| UPG-2 | Settings, keys and state over the upgrade | PASS: contents, owners and modes unchanged |
| UPG-3 | Before `setup hub` is run again | PASS: deliveries rc 0, `no problems (3 servers)` |
| UPG-4 | `sudo stix setup hub` on silly_hub | PASS: rc 0, new `ForceCommand` in use, three keys kept, no false "key list was missing" |
| MU-25 | Forbidden SFTP actions | PASS: `rm`, `mkdir`, `rmdir`, `symlink`, `chmod`, `rename` refused; hard link not offered |
| MU-25 | Shorter file over a longer one | PASS: 5,000 then 1,000 bytes; hub copy 1,000 bytes, same SHA256; no fsetstat line |
| SOAK | 14 cron runs, 12:50–15:00 | PASS: 42 of 42 reports valid (see Evidence) |
| SEC-04 | Node key sees only `/files` | PASS |
| SEC-05 | No shell, `-W` or `-L` forwarding, no password login | PASS |
| SEC-06 | Key in `/var/lib/vitals/.ssh` | PASS: refused |
| SEC-07 | Symlink at the key list's temp name | PASS: target `UNCHANGED`, list a plain file, root, 644 |
| SEC-08 | No commands in `sudo_recent` | PASS |
| P5 (quick) | Dashboard: main, detail, log, export, ping, help, about, quit, 120x36, 80x24 message | PASS |
| P4 (quick) | `stix status`: 0 with no problems, 1 with a failed unit, into a closed pipe | PASS |

## Failures
None.

## Observations (not failures)
- silly_client still prints `next: sudo stix setup hub (on the hub), ...` on upgrade, although it
  is already set up as a client. The hub and the servers don't. Known since 0.1.2.
- The package has no man page (`No manual entry for stix`); help is F1 and `stix --help`.

## Evidence
**SOAK.** silly_server2 gained three demo apps (nine problems) at one `:x5` and lost them at the
next, so cron sent long and short reports in turn. Each hub copy was checked 30 s after the tick
with `tests/check_vitals.sh`, and for duplicate keys.

| | Reports | Size | `stix status` |
|---|---|---|---|
| Long | 7 | 4,729–4,745 bytes | rc 1, the nine app problems |
| Short | 7 (6 of them after a long one) | 3,844–3,861 bytes | rc 0, `no problems (3 servers)` |

Every timestamp was from the current tick. UNREADABLE and STALE never appeared, and no collector
error was logged on any VM.

**First soak attempt discarded.** The test's own logging services failed to start at 12:30 (wrong
log folder, not stix), so the 12:40 tick was not recorded. They were restarted at 12:41. stix
correctly listed them as `UNIT ... stix-soak.service failed` and cleared them at 12:50.

## Not covered
- The rest of the regression on the package. MU-03, 08, 09, 10, 17, 24 and 26 passed earlier the
  same day on a git build of the same commit.
- The 24-hour soak, a fresh install of the 0.1.4 package, and other Ubuntu releases or
  architectures.

## Fixtures saved
None.

## Left on the machines
- All four VMs: the stable PPA and stix 0.1.4, set up as hub, two nodes and a client; no problems.
- silly_client: `problems.log` holds this run's test events.
- Removed: demo apps, test services, `mu25.vitals`, `sec-test.txt`, temporary keys and scripts.
