# Small additions test of 8186a05 on silly_hub + silly_server1 + silly_server2 + silly_client (resolute) — 2026-12-19

Tested 18:39–18:54 SAST (UTC+2). Report only; no code changed, nothing pushed.

Times: the VMs run in UTC, so the `+00:00` / `Z` stamps quoted below are UTC (add 2 h for SAST). Run times in the text are given in SAST.

## Commit
- Target: `8186a054762084c82b2e590920c48aaefd772015` `8186a05` "Small additions: DISK, CLOCK, machine_id with DUPLICATE, stix hub forget"
- silly_hub: checkout `8186a05` (detached HEAD, clean apart from this report); was `7378f92` before; Ubuntu 26.04.1 LTS, kernel 7.0.0-48-generic
- silly_server1: checkout `8186a05` (detached HEAD, clean); was `9eb53f3`; Ubuntu 26.04.1 LTS, kernel 7.0.0-48-generic
- silly_server2: checkout `8186a05` (detached HEAD, clean); was `9eb53f3`; Ubuntu 26.04.1 LTS, kernel 7.0.0-48-generic
- silly_client: checkout `8186a05` (detached HEAD, clean); was `ac17eb7`; Ubuntu 26.04.1 LTS, kernel 7.0.0-48-generic
- No reset: started from the state left by the Phase 5 retest at `ac17eb7`; all four `silly_*` VMs running; WireGuard pings from the hub to 10.77.0.2/.3/.4 all answered (18:39 SAST).
- Checkout note (silly_hub): three earlier reports sat untracked in `~/vitalstatistix/docs/tests/` and `git checkout 8186a05` refused because the target commit has tracked files with those names. They were copied to `~/sa_saved_reports_8186a05/` (sha256 verified) and moved there, then the checkout succeeded. `phase5-9eb53f3-20261219.md` is identical to the committed copy; `phase5-retest-ac17eb7-20261219.md` and `security-7378f92-20261219.md` differ from the committed versions (the committed ones were presumably edited before commit). Nothing was deleted.

### Rebuild (all four VMs, `scripts/install-from-git.sh`)
| VM | started (UTC) | finished (UTC) | result |
|---|---|---|---|
| silly_server1 | 16:42:05 | 16:42:52 | `installed stix 0.1.0 (8186a05) from 8186a05`, install rc=0 |
| silly_server2 | 16:42:05 | 16:42:52 | `installed stix 0.1.0 (8186a05) from 8186a05`, install rc=0 |
| silly_client | 16:42:06 | 16:42:52 | `installed stix 0.1.0 (8186a05) from 8186a05`, install rc=0 |
| silly_hub | 16:42:05 | 16:46:08 | `installed stix 0.1.0 (8186a05) from 8186a05`, install rc=0 (1 vCPU, 4m 02s build) |

Installed files identical on all four VMs (checked 18:47 SAST):
```text
sillyhub     stix 0.1.0 (8186a05)
bd5f22f53efebf921b1535d2326422a9969b2a1e8ce5966de11eb4b6b7f635f0  /usr/bin/stix
9ea7754de402ccec7f54f4308913532c52838f39727391d5f4c7979fa01605e8  /usr/lib/stix/collect_vitals.sh
sillyserver1 stix 0.1.0 (8186a05)   (same two sha256 values)
sillyserver2 stix 0.1.0 (8186a05)   (same two sha256 values)
sillyclient  stix 0.1.0 (8186a05)   (same two sha256 values)
```

### One delivery from every server (collector run by hand, as the section allows)
```text
sillyhub     2026-12-19T16:47:51+00:00  deliver rc=0
sillyserver1 2026-12-19T16:48:00+00:00  deliver rc=0
sillyserver2 2026-12-19T16:48:08+00:00  deliver rc=0
```
Hub files afterwards (`sudo ls -la --time-style=full-iso /var/server-status/files/`):
```text
-rw-r----- 1 vitals vitals 3841 2026-12-19 16:47:54.745533329 +0000 sillyhub.vitals
-rw-r----- 1 vitals vitals 3855 2026-12-19 16:48:03.688935840 +0000 sillyserver1.vitals
-rw-r----- 1 vitals vitals 3845 2026-12-19 16:48:12.034311437 +0000 sillyserver2.vitals
```
```text
-- sillyhub
machine_id=b938cab61e1144c1a362a4cf18559b16
timestamp=2026-12-19T16:47:52Z
root_pct=36
-- sillyserver1
machine_id=077b31f04c164b31b8b88cb58d3d135a
timestamp=2026-12-19T16:48:00Z
root_pct=36
-- sillyserver2
machine_id=4f0a283f80f94da6b188bf6589527799
timestamp=2026-12-19T16:48:09Z
root_pct=36
```
`stix status` on silly_client: `no problems (3 servers)`, rc=0.

## Results
| ID | Test | Result |
|---|---|---|
| SA-01 | Rust checks (fmt, clippy, `cargo test` 81 tests), `tests/collector_test.sh` as `ubuntu` and with `sudo`, `tests/check_vitals_test.sh` | PASS |
| SA-02 | `machine_id` in each hub file equals that VM's `/etc/machine-id`; files pass `check_vitals.sh` | PASS (see note on the command as written) |
| SA-03 | DISK: fake file with `root_pct=93` shows DISK; with 89 it is gone | PASS |
| SA-04 | CLOCK: silly_server2 clock +10 min shows CLOCK (9–11 min); after restore it resolves | PASS |
| SA-05 | DUPLICATE: machine id A, B, A: no DUPLICATE after B, DUPLICATE after A returns | PASS |
| SA-06 | `hub forget`: refuses hub's own name and bad name; removes file and key; server leaves `stix status`; delivery refused; reports again after re-registering | PASS |

**Gate:** SA-01 to SA-06 pass (6/6).

## Failures
None.

## Evidence

### SA-01 · Checks (silly_client)
```bash
cargo fmt --check; echo "fmt rc=$?"
cargo clippy --all-targets -- -D warnings; echo "clippy rc=$?"
cargo test; echo "test rc=$?"
bash tests/collector_test.sh        # as ubuntu
sudo bash tests/collector_test.sh
bash tests/check_vitals_test.sh
```
```text
8186a054762084c82b2e590920c48aaefd772015 8186a05 Small additions: DISK, CLOCK, machine_id with DUPLICATE, stix hub forget
2026-12-19T16:44:53+00:00
== fmt
fmt rc=0
== clippy
   Compiling stix v0.1.0 (/home/ubuntu/vitalstatistix)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 8.07s
clippy rc=0
== test
running 81 tests
test status::tests::failed_unit_fixture_gives_unit ... ok
test tui::mockups::mockups ... ok
test result: ok. 81 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.11s
test rc=0
== collector user
97 passed, 0 failed
collector user rc=0
== collector sudo
97 passed, 0 failed
collector sudo rc=0
== check_vitals_test
check_vitals_test: all fixtures as expected
check_vitals_test rc=0
2026-12-19T16:45:27+00:00
```
(The `cargo test` listing is shortened to the mockups line and the summary; 81 lines `test … ok` were counted.)

### SA-02 · machine_id arrives (silly_hub)
```text
2026-12-19T16:48:34+00:00
-- sillyhub.vitals
machine_id=b938cab61e1144c1a362a4cf18559b16
-- sillyserver1.vitals
machine_id=077b31f04c164b31b8b88cb58d3d135a
-- sillyserver2.vitals
machine_id=4f0a283f80f94da6b188bf6589527799
-- sillyhub /etc/machine-id
b938cab61e1144c1a362a4cf18559b16
-- sillyserver1 /etc/machine-id
077b31f04c164b31b8b88cb58d3d135a
-- sillyserver2 /etc/machine-id
4f0a283f80f94da6b188bf6589527799
```
All three match.

`sudo bash tests/check_vitals.sh` as written in the step (no file arguments):
```text
usage: tests/check_vitals.sh FILE...
check rc=2
```
The checker requires `FILE...` (its usage line), so it was run again with the three hub files:
```text
$ cd ~/vitalstatistix; sudo bash tests/check_vitals.sh /var/server-status/files/sillyhub.vitals /var/server-status/files/sillyserver1.vitals /var/server-status/files/sillyserver2.vitals
OK /var/server-status/files/sillyhub.vitals
OK /var/server-status/files/sillyserver1.vitals
OK /var/server-status/files/sillyserver2.vitals
check rc=0
```
Note: the step's command as written cannot print `OK` because no files are named; this is a wording gap in the test steps, not a product failure. With the files named, all three say `OK`.

### SA-03 · DISK (fake file on silly_hub, `stix status` on silly_client)
```text
2026-12-19T16:49:35+00:00
root_pct=93
total 16
-rw-r----- 1 vitals vitals 3845 Dec 19 16:49 fake-disk.vitals
-rw-r----- 1 vitals vitals 3841 Dec 19 16:47 sillyhub.vitals
-rw-r----- 1 vitals vitals 3855 Dec 19 16:48 sillyserver1.vitals
-rw-r----- 1 vitals vitals 3845 Dec 19 16:48 sillyserver2.vitals
-- client, root_pct=93
2026-12-19T16:49:41+00:00
DISK  fake-disk  root disk 93% full
rc=1
-- set 89
root_pct=89
-- client, root_pct=89
2026-12-19T16:49:53+00:00
no problems (4 servers)
rc=0
-- remove
total 12
-rw-r----- 1 vitals vitals 3841 Dec 19 16:47 sillyhub.vitals
-rw-r----- 1 vitals vitals 3855 Dec 19 16:48 sillyserver1.vitals
-rw-r----- 1 vitals vitals 3845 Dec 19 16:48 sillyserver2.vitals
```
The fake file was made from a copy of `sillyserver2.vitals` with `root_pct` replaced, installed with `sudo install -o vitals -g vitals -m 640`.

### SA-04 · CLOCK (silly_server2)
```text
-- before
2026-12-19T16:50:13+00:00
               Local time: Sat 2026-12-19 16:50:13 UTC
           Universal time: Sat 2026-12-19 16:50:13 UTC
                 RTC time: Sat 2026-12-19 16:50:13
                Time zone: Etc/UTC (UTC, +0000)
System clock synchronized: yes
              NTP service: active
          RTC in local TZ: no
$ sudo timedatectl set-ntp false; sudo date -s '+10 min'
2026-12-19T17:00:14+00:00
               Local time: Sat 2026-12-19 17:00:14 UTC
           Universal time: Sat 2026-12-19 17:00:14 UTC
                 RTC time: Sat 2026-12-19 16:50:14
                Time zone: Etc/UTC (UTC, +0000)
System clock synchronized: no
              NTP service: inactive
          RTC in local TZ: no
deliver rc=0
-- client after clock ahead
2026-12-19T16:50:24+00:00
CLOCK  sillyserver2  clock 9 min ahead of the hub's
rc=1
-- hub file
2026-12-19T16:50:30+00:00
-rw-r----- 1 vitals vitals 3846 2026-12-19 16:50:19.045027745 +0000 /var/server-status/files/sillyserver2.vitals
timestamp=2026-12-19T17:00:14Z
```
9 min is within 9 to 11 (the file's timestamp is 17:00:14Z, its arrival mtime 16:50:19Z).
```text
-- restore
$ sudo timedatectl set-ntp true
2026-12-19T16:50:48+00:00
               Local time: Sat 2026-12-19 16:50:48 UTC
           Universal time: Sat 2026-12-19 16:50:48 UTC
                 RTC time: Sat 2026-12-19 16:50:48
                Time zone: Etc/UTC (UTC, +0000)
System clock synchronized: yes
              NTP service: active
          RTC in local TZ: no
deliver rc=0
-- client after restore
2026-12-19T16:51:09+00:00
no problems (3 servers)
rc=0
```

### SA-05 · DUPLICATE (fake file on silly_hub, `stix status` on silly_client)
```text
-- fake-dup machine_id=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
2026-12-19T16:51:22+00:00
machine_id=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
-- client: after A
2026-12-19T16:51:28+00:00
no problems (4 servers)
rc=0
-- fake-dup machine_id=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb
2026-12-19T16:51:35+00:00
machine_id=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb
-- client: after B
2026-12-19T16:51:42+00:00
no problems (4 servers)
rc=0
-- fake-dup machine_id=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
2026-12-19T16:51:48+00:00
machine_id=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
-- client: after A again
2026-12-19T16:51:53+00:00
DUPLICATE  fake-dup  two machines report as fake-dup (machine ids aaaaaaaa…, bbbbbbbb…)
rc=1
-- remove
total 12
-rw-r----- 1 vitals vitals 3841 Dec 19 16:50 sillyhub.vitals
-rw-r----- 1 vitals vitals 3855 Dec 19 16:50 sillyserver1.vitals
-rw-r----- 1 vitals vitals 3847 Dec 19 16:51 sillyserver2.vitals
-- client: after removal
2026-12-19T16:52:05+00:00
no problems (3 servers)
rc=0
```

### SA-06 · `stix hub forget` (silly_hub)
```text
2026-12-19T16:52:15+00:00
-- hub fingerprint
256 SHA256:APnAcjCjVFvplLNrn6WLeoWadKRxTN9qK9K0DNRYWUM root@ubuntu (ED25519)
-- keys before
restrict stix:node-sillyserver2
restrict stix:client-sillyclient
restrict stix:node-sillyserver1
-rw-r--r-- 1 root root 340 Dec 19 14:35 /etc/stix/authorized_keys/vitals
```
Refusals (in the combined capture the stderr lines arrived out of order, so each stream was captured separately a few seconds later; nothing changed on the hub):
```text
-- forget sillyhub (stdout only)
rc=1
-- forget sillyhub (stderr only)
stix: sillyhub is this hub; it can't be forgotten
rc=1
-- forget ../x (stderr only)
stix: bad server name "../x"
rc=1
-- after refusals
restrict stix:node-sillyserver2
restrict stix:client-sillyclient
restrict stix:node-sillyserver1
total 12
-rw-r----- 1 vitals vitals 3841 Dec 19 16:50 sillyhub.vitals
-rw-r----- 1 vitals vitals 3855 Dec 19 16:50 sillyserver1.vitals
-rw-r----- 1 vitals vitals 3847 Dec 19 16:51 sillyserver2.vitals
```
```text
-- forget sillyserver2
2026-12-19T16:52:33+00:00
removed /var/server-status/files/sillyserver2.vitals
removed the key node-sillyserver2: sillyserver2 can't report again
Clients drop it at their next check.
rc=0
total 8
-rw-r----- 1 vitals vitals 3841 Dec 19 16:50 sillyhub.vitals
-rw-r----- 1 vitals vitals 3855 Dec 19 16:50 sillyserver1.vitals
$ sudo grep -c node-sillyserver2 /etc/stix/authorized_keys/vitals
0
grep rc=1
restrict stix:client-sillyclient
restrict stix:node-sillyserver1
-rw-r--r-- 1 root root 227 Dec 19 16:52 /etc/stix/authorized_keys/vitals
-- client after forget
2026-12-19T16:52:40+00:00
no problems (2 servers)
rc=0
-- sillyserver2 delivery after forget
2026-12-19T16:52:48+00:00
collect_vitals: scp to vitals@10.77.0.1 failed: vitals@10.77.0.1: Permission denied (publickey).; scp: Connection closed
deliver rc=1
```
Re-register:
```text
-- re-register sillyserver2
2026-12-19T16:52:59+00:00
$ sudo stix setup node --hub 10.77.0.1 --fingerprint SHA256:APnAcjCjVFvplLNrn6WLeoWadKRxTN9qK9K0DNRYWUM --no-ssh
hub host key SHA256:APnAcjCjVFvplLNrn6WLeoWadKRxTN9qK9K0DNRYWUM matches --fingerprint
saved the hub's host key to /etc/stix/known_hosts
/etc/default/stix: STIX_ROLE=node, STIX_HUB_HOST=10.77.0.1
Skipping registration (--no-ssh). On the hub, run:
  sudo stix hub add-key 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIE3zxA6N5TtpirfeCvzgbkFo8VS8oKhbFKn0fj2kLZsz' node-sillyserver2
Then test delivery here with:  sudo /usr/lib/stix/collect_vitals.sh
setup rc=0
-- add-key on hub
2026-12-19T16:53:08+00:00
Added the key for node-sillyserver2
add-key rc=0
restrict stix:client-sillyclient
restrict stix:node-sillyserver1
restrict stix:node-sillyserver2
-rw-r--r-- 1 root root 340 Dec 19 16:53 /etc/stix/authorized_keys/vitals
-- sillyserver2 delivery after re-register
2026-12-19T16:53:14+00:00
deliver rc=0
-- client after re-register
2026-12-19T16:53:23+00:00
no problems (3 servers)
rc=0
total 12
-rw-r----- 1 vitals vitals 3841 2026-12-19 16:50:04.262362429 +0000 sillyhub.vitals
-rw-r----- 1 vitals vitals 3855 2026-12-19 16:50:05.771430347 +0000 sillyserver1.vitals
-rw-r----- 1 vitals vitals 3847 2026-12-19 16:53:18.000081886 +0000 sillyserver2.vitals
/var/server-status/files/sillyserver2.vitals:machine_id=4f0a283f80f94da6b188bf6589527799
```
(The `add-key` line shows silly_server2's public key, which is not a secret.)

## Cleanup (checked 18:53 SAST)
```text
== sillyhub
2026-12-19T16:53:40+00:00
/var/server-status/:
total 12
drwxr-x---  3 root   vitals 4096 Dec 19 14:33 .
drwxr-xr-x 14 root   root   4096 Dec 19 14:33 ..
drwxr-x---  2 vitals vitals 4096 Dec 19 16:53 files

/var/server-status/files/:
total 20
drwxr-x--- 2 vitals vitals 4096 Dec 19 16:53 .
drwxr-x--- 3 root   vitals 4096 Dec 19 14:33 ..
-rw-r----- 1 vitals vitals 3841 Dec 19 16:50 sillyhub.vitals
-rw-r----- 1 vitals vitals 3855 Dec 19 16:50 sillyserver1.vitals
-rw-r----- 1 vitals vitals 3847 Dec 19 16:53 sillyserver2.vitals
restrict stix:client-sillyclient
restrict stix:node-sillyserver1
restrict stix:node-sillyserver2
== sillyserver2
2026-12-19T16:53:45+00:00
               Local time: Sat 2026-12-19 16:53:45 UTC
           Universal time: Sat 2026-12-19 16:53:45 UTC
                 RTC time: Sat 2026-12-19 16:53:45
                Time zone: Etc/UTC (UTC, +0000)
System clock synchronized: yes
              NTP service: active
          RTC in local TZ: no
STIX_ROLE=node
STIX_HUB_HOST=10.77.0.1
== sillyclient
2026-12-19T16:53:53+00:00
no problems (3 servers)
rc=0
```
No `fake-*` files remain, and no `/tmp/sa_fake-*` sources remain on the hub. silly_server2's clock is back in sync with NTP active.

## Fixtures saved
None.

## Left on the machines
- All four VMs: checkout `~/vitalstatistix` at `8186a05` (detached HEAD), `stix 0.1.0 (8186a05)` and the 8186a05 collector installed; build directories `target/` updated.
- silly_hub: earlier untracked reports moved to `~/sa_saved_reports_8186a05/` (phase5-9eb53f3, phase5-retest-ac17eb7, security-7378f92); this report uncommitted at `docs/tests/small-additions-8186a05-20261219.md`. Key list `/etc/stix/authorized_keys/vitals` holds the same three entries as before (client-sillyclient, node-sillyserver1, node-sillyserver2), rewritten by `forget` + `add-key`.
- silly_client: `/tmp/sa_cargo_test.log`; `~/.cache/stix/.ids/` holds records for sillyhub, sillyserver1, sillyserver2 only (no fake-dup).
- silly_server2: clock synced, NTP active (as before the run).
- All four `silly_*` VMs left running. `magvault-client` untouched (shut off), `libvirtd` on elever not restarted (active since 2026-12-18 10:14 SAST).
