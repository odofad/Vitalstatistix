# Phase 3 retest after the stdin fix of db12c8f on silly_hub + silly_server1 + silly_client (resolute) — 2026-12-18

Tested 12:10–12:16 SAST (UTC+2). Report only; no code changed, nothing pushed, this file uncommitted.

**Retest verdict: PASS.** P3-01, P3-07, P3-09 and P3-11 passed. P3-02 passed on silly_client; on silly_server1 every criterion passed except that /etc/default/stix is 39 bytes, not 0, because the VMs were not reset and the file still holds the node role written by the first phase 3 run (see note under P3-02). The stdin fix works: in 3.7, 3.9 and 3.11 the checks after setup ran in the same script, and no "Pseudo-terminal will not be allocated" warning appeared.

Following "Retest after the stdin fix" in docs/test-bot.md (main, db12c8f): "Before every run" was not run (no VM reset), and only 3.1, 3.2 (silly_server1 and silly_client), 3.7, 3.9 and 3.11 were rerun. /etc/cron.d/stix-soak and /var/tmp/stix-soak.log were only inspected read-only; the existing report docs/tests/phase3-1548461-20261218.md was not touched.

## Commit
- Tested commit: db12c8f (full db12c8f54f2aaf0baf4e0c9c4a3920c387761f36) "Fix setup: registration ssh no longer swallows a script's input", on main. It is the commit after 1548461 and changes docs/test-bot.md, docs/test-plan.md, src/cmd.rs and src/setup.rs.
- silly_hub: db12c8f "Fix setup: registration ssh no longer swallows a script's input", Ubuntu 26.04.1 LTS, kernel 7.0.0-48-generic (git pull --ff-only at 12:10:57 SAST, rc=0)
- silly_server1: db12c8f "Fix setup: registration ssh no longer swallows a script's input", Ubuntu 26.04.1 LTS, kernel 7.0.0-48-generic (git pull --ff-only at 12:11:03 SAST, rc=0)
- silly_client: db12c8f "Fix setup: registration ssh no longer swallows a script's input", Ubuntu 26.04.1 LTS, kernel 7.0.0-48-generic (git pull --ff-only at 12:11:10 SAST, rc=0)
- silly_server2: not used by this retest, so not pulled; still on 1548461 "Add Painted Dog TV 2026 copyright to LICENSE".
- All VMs used are on the same commit. Clean backups restored: no, by instruction (the 24-hour soak from the first phase 3 run is still running).
- FP (hub host key, read with sudo ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub on silly_hub): SHA256:APnAcjCjVFvplLNrn6WLeoWadKRxTN9qK9K0DNRYWUM, same as in the first phase 3 run.

## Results
| Step | ID | Test | Where | Result |
|---|---|---|---|---|
| 3.1 | P3-01 | Rust checks (fmt, clippy, test) | silly_client | PASS |
| 3.2 | P3-02 | Install from git | silly_server1 | PASS, with note: /etc/default/stix is 39 bytes (existing node role kept), not 0 |
| 3.2 | P3-02 | Install from git | silly_client | PASS |
| 3.7 | P3-07 | setup node over SSH, checks in the same script | silly_server1 (+ silly_hub) | PASS |
| 3.9 | P3-09 | setup client over SSH, checks in the same script | silly_client (as ubuntu) | PASS |
| 3.11 | P3-11 | setup node again, checks in the same script | silly_server1 (+ silly_hub) | PASS |

## Failures
None.

## Evidence

### P3-01 — Rust checks (silly_client, 12:11 SAST)
```
fmt rc=0
    Checking stix v0.1.0 (/home/ubuntu/vitalstatistix)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 2.26s
clippy rc=0
   Compiling stix v0.1.0 (/home/ubuntu/vitalstatistix)
    Finished `test` profile [unoptimized + debuginfo] target(s) in 3.44s
     Running unittests src/main.rs (target/debug/deps/stix-c63a8f430761db7c)

running 24 tests
test cmd::tests::capture_collects_output_and_status ... ok
test cmd::tests::capture_feeds_stdin ... ok
test cmd::tests::capture_times_out_and_kills_the_group ... ok
test cmd::tests::interactive_leaves_piped_stdin_alone ... ok
test cmd::tests::missing_tool_is_a_command_error ... ok
test cmd::tests::one_line_joins_and_cleans ... ok
test error::tests::ctx_keeps_kind_and_prefixes_message ... ok
test error::tests::io_errors_become_io_kind ... ok
test setup::tests::euid_parsing ... ok
test setup::tests::hosts_users_fingerprints ... ok
test setup::tests::join_opts_errors ... ok
test setup::tests::join_opts_parse_both_forms ... ok
test setup::tests::keyscan_and_fingerprint_parsing ... ok
test setup::tests::registration_uses_t_only_with_a_terminal ... ok
test setup::tests::renders_config_files ... ok
test setup::tests::sshd_block_matches_the_tested_one ... ok
test setup::tests::write_atomic_sets_mode_and_content ... ok
test sshkey::tests::base64_round_trip_and_rejects ... ok
test sshkey::tests::built_key_parses_and_drops_comment ... ok
test sshkey::tests::labels ... ok
test sshkey::tests::rejects_other_key_types_and_junk ... ok
test sshkey::tests::replace_entry_adds_and_replaces ... ok
test sshkey::tests::replace_entry_keeps_unrelated_lines ... ok
test sshkey::tests::standard_format_key_parses ... ok

test result: ok. 24 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.47s

test rc=0
```
All three rc=0, and the 24 tests include the two new regression tests interactive_leaves_piped_stdin_alone and registration_uses_t_only_with_a_terminal, both ok.

### P3-02 — Install from git (12:11 SAST)
silly_server1 (12:11:35 SAST):
```
   Compiling stix v0.1.0 (/home/ubuntu/vitalstatistix)
    Finished `release` profile [optimized] target(s) in 9.27s
installed stix 0.1.0 from db12c8f
next: sudo stix setup hub (on the hub), sudo stix setup node (servers), stix setup client (clients)
rc=0
stix 0.1.0
/usr/bin/stix 755 root
/usr/lib/stix/collect_vitals.sh 755 root
/etc/cron.d/stix 644 root
/etc/default/stix 644 root
39
STIX_ROLE=node
STIX_HUB_HOST=10.77.0.1
```
silly_client (12:11:51 SAST):
```
   Compiling stix v0.1.0 (/home/ubuntu/vitalstatistix)
    Finished `release` profile [optimized] target(s) in 8.68s
installed stix 0.1.0 from db12c8f
next: sudo stix setup hub (on the hub), sudo stix setup node (servers), stix setup client (clients)
rc=0
stix 0.1.0
/usr/bin/stix 755 root
/usr/lib/stix/collect_vitals.sh 755 root
/etc/cron.d/stix 644 root
/etc/default/stix 644 root
0
```
Note on silly_server1: rc=0, stix 0.1.0, modes 755 755 644 644 owned by root all pass. /etc/default/stix is 39 bytes, not the 0 the step expects on a fresh install. The retest runs without a reset, so the file still holds STIX_ROLE=node and STIX_HUB_HOST=10.77.0.1 from the first phase 3 run, and scripts/install-from-git.sh creates /etc/default/stix only if it is missing ("created empty if missing"), so the reinstall keeps it. The two extra cat lines above show its content. This is expected on an un-reset node, not a regression, so it is not counted as a failure. stix was not reinstalled on silly_hub, which the retest does not list.

### P3-07 — setup node over SSH (silly_server1, 12:12:33 SAST)
Setup and the three checks after it ran in one script, fed to bash -s over stdin (so the script itself was bash's stdin, as in the first run). The script also ended with a marker line to show whether the rest of the input survived:
```
hub host key SHA256:APnAcjCjVFvplLNrn6WLeoWadKRxTN9qK9K0DNRYWUM matches --fingerprint
saved the hub's host key to /etc/stix/known_hosts
/etc/default/stix: STIX_ROLE=node, STIX_HUB_HOST=10.77.0.1
Registering the key on 10.77.0.1 as ubuntu; ssh and sudo may ask for ubuntu's password.
Replaced the key for node-sillyserver1
first delivery to the hub worked; cron sends a new file every 10 minutes
Node node-sillyserver1 joined the hub at 10.77.0.1.
rc=0
/etc/stix/node_key 600
10.77.0.1 ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIBCCb4fWZAZ6bXMgch+5No2PKEneJwlgbwRUlUzaPLdo
STIX_ROLE=node
STIX_HUB_HOST=10.77.0.1
end-of-script-marker
```
The three checks ran right after setup in the same script, and the marker printed. No "Pseudo-terminal will not be allocated" warning (0 matches). In the first run (1548461) the registration ssh consumed these checks and printed that warning. The registration line is "Replaced the key for node-sillyserver1" rather than "Added", because the node was already registered from the first run; the step does not require "Added".
On silly_hub (12:12:45 SAST):
```
1
OK /var/server-status/sillyserver1.vitals
check_rc=0
640
```

### P3-09 — setup client over SSH (silly_client as ubuntu, 12:12:56 SAST)
Setup and the checks after it ran in one script fed to bash -s, with the same end marker:
```
hub host key SHA256:APnAcjCjVFvplLNrn6WLeoWadKRxTN9qK9K0DNRYWUM matches --fingerprint
saved the hub's host key to /home/ubuntu/.config/stix/known_hosts
/home/ubuntu/.config/stix/config: hub=10.77.0.1
Registering the key on 10.77.0.1 as ubuntu; ssh and sudo may ask for ubuntu's password.
Replaced the key for client-sillyclient
test pull worked: 3 vitals file(s) in /home/ubuntu/.cache/stix
Client client-sillyclient joined the hub at 10.77.0.1.
rc=0
/home/ubuntu/.config/stix 700
/home/ubuntu/.config/stix/id_ed25519 600
/home/ubuntu/.config/stix/config 600
/home/ubuntu/.config/stix/known_hosts 644
hub=10.77.0.1
user=vitals
sillyhub.vitals
sillyserver1.vitals
sillyserver2.vitals
end-of-script-marker
```
The checks ran in the same script and the marker printed. No "Pseudo-terminal will not be allocated" warning (0 matches; the first run printed it here too). "Replaced the key for client-sillyclient" because the client was already registered.

### P3-11 — setup node again (silly_server1, 12:13:08 SAST)
Both md5sum checks and the setup ran in one script fed to bash -s, with the same end marker:
```
0c5b3dc951de111f14594439a979f57b  /etc/stix/node_key.pub
hub host key SHA256:APnAcjCjVFvplLNrn6WLeoWadKRxTN9qK9K0DNRYWUM matches --fingerprint
saved the hub's host key to /etc/stix/known_hosts
/etc/default/stix: STIX_ROLE=node, STIX_HUB_HOST=10.77.0.1
Registering the key on 10.77.0.1 as ubuntu; ssh and sudo may ask for ubuntu's password.
Replaced the key for node-sillyserver1
first delivery to the hub worked; cron sends a new file every 10 minutes
Node node-sillyserver1 joined the hub at 10.77.0.1.
rc=0
0c5b3dc951de111f14594439a979f57b  /etc/stix/node_key.pub
end-of-script-marker
```
rc=0, "Replaced the key for node-sillyserver1", both checksums match (and match the value before the retest), the second md5sum ran, the marker printed, and no pseudo-terminal warning (0 matches).
On silly_hub (12:13:17 SAST), sudo grep -c ' stix:node-sillyserver1$' /var/lib/vitals/.ssh/authorized_keys:
```
1
```
Hub authorized_keys labels afterwards: stix:node-sillyserver2, stix:client-sillyclient, stix:node-sillyserver1 (3 entries, unchanged).

### Soak and earlier report — untouched
- /etc/cron.d/stix-soak: sha256 97c81a3f...9e53 before (12:10 SAST) and after; mtime 11:53:37 SAST, root:root 644, content unchanged:
```
*/5 * * * * root stat -c "\%n \%Y" /var/server-status/*.vitals >> /var/tmp/stix-soak.log
```
- /var/tmp/stix-soak.log: only appended by its own cron job. Last cron runs in syslog: 12:00:02, 12:05:01, 12:10:01, 12:15:01 SAST. At 12:15:01 SAST it logged again (584 -> 730 bytes, 12 -> 15 lines); last three lines:
```
/var/server-status/sillyhub.vitals 1797588603
/var/server-status/sillyserver1.vitals 1797588792
/var/server-status/sillyserver2.vitals 1797588605
```
- docs/tests/phase3-1548461-20261218.md: sha256 848bd7c43f6299341b20eb0b25f5e64187e06a0d1179a698ac026147702cf002 before and after, mtime 11:57:03 SAST, 18061 bytes.
- Retest deliveries refreshed /var/server-status/sillyserver1.vitals (age 53 s at 12:14 SAST, history_count=7); all three vitals files were fresh (hub 242 s, server2 240 s).

## Fixtures saved
None (the retest section asks for none).

## Left on the machines
- silly_hub: ~/vitalstatistix pulled to db12c8f (stix on the hub not reinstalled, still the 1548461 build); this uncommitted report docs/tests/phase3-retest-db12c8f-20261218.md added next to the untouched phase3-1548461-20261218.md; soak logger /etc/cron.d/stix-soak and /var/tmp/stix-soak.log still in place.
- silly_server1: ~/vitalstatistix pulled to db12c8f; stix reinstalled from db12c8f; node setup rerun twice (3.7, 3.11), key unchanged.
- silly_client: ~/vitalstatistix pulled to db12c8f; stix reinstalled from db12c8f; client setup rerun (3.9).
- silly_server2: not touched (still 1548461).
- elever: nothing left behind. elever and all four silly_* VMs left running.
