# Retest of the upload fix at 55332fc (resolute) — 2026-12-20

Git build of `55332fc` swapped onto all four silly_* VMs, then `sudo stix setup hub` on
silly_hub. Three goals only. Report only. Summary of the test bot's report.

**Verdict: pass.** `55332fc` fixes the corrupted uploads found at `a6e7af1`
(`docs/tests/release-0.1.3-a6e7af1-20261220.md`).

| Goal | Result |
|---|---|
| 1. Hub setting | Pass. The denied list in `/etc/ssh/sshd_config.d/stix.conf` no longer has `fsetstat`, and sshd uses the new list |
| 2. MU-25: forbidden actions | Pass. `rm`, `mkdir`, `symlink`, `chmod` and `rename` were all refused |
| 2. MU-25: shorter file | Pass. After 5,000 bytes and then 1,000, the hub's copy was exactly 1,000 bytes with a matching checksum. No fsetstat message |
| 3. Shorter report from silly_server2 | Pass. The report went from 1,642 bytes with the app to 1,382 without it; both hub copies were valid |
| 3. `stix status` | Pass. Five app problems, then `no problems (3 servers)`, exit 0. UNREADABLE never appeared |

Apart from docs, nothing else changed since `a6e7af1`. All 96 Rust tests and the three shell
test scripts pass.

## Not covered
- The rest of the regression and the cron soak: shorter reports over hours of normal cron.
- The package itself and its upgrade from 0.1.2.
