# Vitalstatistix Test Plan

How each phase of `docs/PLAN.md` is proven before the next starts. This expands §7 of the coding rulebook. The plan and the rulebook win if anything here conflicts.

Machine tests are run by the test bot, following `docs/test-bot.md`, and each run leaves a report in the `odofad/test-evidence` repo.

## Test layers

| Layer | Where | What it covers | When it runs |
|---|---|---|---|
| Lint | `shellcheck scripts/*.sh tests/*.sh`; later `cargo fmt`, `cargo clippy -D warnings` | Script and code hygiene | Every commit |
| Parser tests | `bash tests/collector_test.sh` | Each collector parser against sample tool output | Every commit |
| Contract check | `bash tests/check_vitals.sh FILE...` | A vitals file against the format in `docs/PLAN.md` | Every fixture, every machine run |
| Rust unit tests | `cargo test` (from phase 4) | Parser, state rules, every problem rule, against `tests/fixtures/` | Every commit |
| Machine tests | Real Ubuntu machines, by the test bot | Collector, hub lock-down, package, setup, TUI | At each phase gate, and after any change to the collector, setup or packaging |

## Machines: the VM testbed

Names such as `{HUB}`, `{HUB_HOST}` and `{HUB_IP}` are placeholders; the real values are in `~/STIX_TESTBED.md` on the test machine, which also fills them in (`docs/test-bot.md`, "The placeholders").

Four small Ubuntu Server 26.04.1 VMs on one VM host, joined by WireGuard ({WG_NET}.0/24) with `{HUB}` as the hub. Each has a clean disk image. **It is put back only with the owner's explicit yes for that run,** and no test counts on it: the VMs hold another project's data (`docs/test-bot.md`, the box at the top). A test round upgrades stix in place on the VMs as they are and puts the installed stable version back afterwards. Access details for that host are in the testbed notes, kept outside this public repo.

| VM | `hostname -s` | NAT IP | WireGuard | Phase 1 | Phase 2 | Phase 3 on |
|---|---|---|---|---|---|---|
| `{HUB}` | `{HUB_HOST}` | {HUB_IP} | {HUB_WG} | machine A | hub | hub |
| `{SERVER1}` | `{SERVER1_HOST}` | {SERVER1_IP} | {SERVER1_WG} | machine B | node | node |
| `{SERVER2}` | `{SERVER2_HOST}` | {SERVER2_IP} | {SERVER2_WG} | — | — | second node |
| `{CLIENT}` | `{CLIENT_HOST}` | {CLIENT_IP} | {CLIENT_WG} | — | client | client |

All four have 1 vCPU, 1 GiB RAM and a virtio disk, and no ZFS, GPU or fail2ban. A normal run therefore reports `zfs`, `gpu_util`, `fail2ban` and (with no SMART-capable disk) `smart` as `not_present`. For P1-13, `{SERVER1}` gets `fail2ban` and `smartmontools` installed so the `unknown` cases can be seen. A degraded-ZFS fixture is not possible on this testbed.

`/etc/hostname` holds the underscored VM name, but `hostname -s` drops the underscores, so the vitals files are `{HUB_HOST}.vitals` and so on. That is expected.

A fifth VM, `{INTERIM}`, runs Ubuntu 26.10, the interim release, and stands in for desktops. It is a node, a client or (in the DK tests) a desktop, and only the tests that name it use it. It holds none of the other project's data, so it alone takes the destructive steps: stix removed completely and set up afresh, a disk over `/home`, and last a full root disk on a throwaway hub (`docs/test-bot.md`, "Destructive steps on `{INTERIM}`").

| VM | `hostname -s` | NAT IP | WireGuard | Role |
|---|---|---|---|---|
| `{INTERIM}` | `{INTERIM_HOST}` | {INTERIM_IP} | {INTERIM_WG} | node, client, desktop (DK) |

It is the same size as the others. It has no graphical login, no real SMART, no GPU and no separate `/home`. It has no clean image: it can be power-cycled, not restored, so every test must put it right itself.

Stix is built for Ubuntu 26.04 (resolute), the release of the first four VMs, and for 26.10 (stonking), that of `{INTERIM}`. Tests of a package install it from the experimental component of the owner's archive, added to the VM's package sources beside the stable one (`docs/test-bot.md`, "Testbed").

## Phase gates

Each gate lists the test IDs that must pass. IDs are stable; reports refer to them.

**Named exception** (accepted by the designer). These need clean 26.04 machines, the release that hubs and servers are supported on: the first setup of a hub and of a server (P3-03, P3-07, P3-08, and the fresh-install parts of P3-02 and of the package checks for them), and phase 2 there. The report records them as **not run, accepted by the designer, needs a VM that holds nothing else**, and they don't hold the release gate. The exception ends when such machines exist. The first setups of a hub and of a server are still run on `{INTERIM}`, as are those of a client and a desktop (P3-09, DK-25), AD-07 and MU-17's really full disk, and the report says they ran on 26.10, as it does for a hub set up there. One of them that isn't run is **not run**, with its reason, and holds the gate. The exception also covers AD-07 and the really full disk where their safety net can't be set, since the repository's tests and the small file system cover the readings: **not run, accepted by the designer, the safety net couldn't be set**.

### Phase 1 · Collector and file contract

| ID | Test | Pass when |
|---|---|---|
| P1-01 | `shellcheck` on `scripts/` and `tests/` | no output |
| P1-02 | `bash tests/collector_test.sh`, `bash tests/check_vitals_test.sh`, and as a normal user `bash tests/collector_run_test.sh` | `N passed, 0 failed`; `all fixtures as expected`; `collector_run_test: passed` |
| P1-03 | Hub-mode run as root on each phase 1 machine | exit 0, no output, file written, no `out.*` files left in `/var/lib/stix` |
| P1-04 | File checks out | `check_vitals.sh` prints `OK` |
| P1-05 | File ownership on the hub folder | `vitals:vitals`, mode 640 |
| P1-06 | Values match the machine | hostname, nproc, IPs (wg first), uptime, root %, last login and last upgrade agree with `hostname -s`, `nproc`, `ip -4 addr`, `uptime -p`, `df /`, `last` (the journal where it isn't installed, as on stock 26.04), `/var/log/apt/history.log` |
| P1-07 | History builds up | three runs give `history_count` 0, 1, 2; each `history_1_timestamp` equals the previous run's `timestamp` |
| P1-08 | History stops at 12 | after 14 runs, `history_count=12` and no `history_13_*` |
| P1-09 | One run at a time | two runs started together: one writes, the other exits 0 at once |
| P1-10 | No role set | an empty `/etc/default/stix`, without `/etc/stix/node_key`: exit 0, no output, nothing written; with a node key: exit 1, one stderr line that says the file names no role and to put its `STIX_ROLE=` line right or move it away, nothing written |
| P1-11 | Unknown role | exit 1, one stderr line naming the role |
| P1-12 | Node with no hub host | exit 1, one stderr line |
| P1-13 | Run as a normal user | `fail2ban` and `smart` are `unknown` when those tools are installed; file still checks out |
| P1-14 | Failed unit shows | after `systemd-run --unit=stix-fail false`, `failed_units` contains `stix-fail.service` |
| P1-15 | Truncated file is caught | a copy with the last 3 lines cut fails `check_vitals.sh` with "truncated" |
| P1-16 | Fixtures saved | every file listed in `tests/fixtures/README.md` that the machines allow, each passing P1-04 (except `truncated.vitals`) |

**Gate:** P1-01 to P1-16 pass on `{HUB}` and `{SERVER1}`.

### Phase 2 · Hub lock-down

| ID | Test | Pass when |
|---|---|---|
| P2-01 | `sshd -t` with `stix.conf` installed | no output, exit 0 |
| P2-02 | Node key copies a file in | `scp` exits 0; file lands in `/var/server-status/files/` (`/files` as the account sees it) |
| P2-03 | Node key gets no shell | `ssh vitals@hub` and `ssh vitals@hub id` both fail to run a command |
| P2-04 | No port forwarding | `ssh -W localhost:22 vitals@hub` is refused |
| P2-05 | Password login refused for `vitals` | the server offers only `publickey` to `vitals` |
| P2-06 | Client key copies the folder out (runs after P2-07, which delivers the first file) | `scp -p 'vitals@hub:/files/*.vitals' dir/` keeps modification times |
| P2-07 | Node delivery end to end | `{SERVER1}` in node mode delivers; the hub file passes P1-04 and has mode 640 |
| P2-08 | Unknown hub key refused | with a wrong entry in `/etc/stix/known_hosts`, the collector exits 1 with one stderr line |
| P2-09 | Hub down | with the hub unreachable, the collector exits 1 within 70 s and writes the history anyway |

**Gate:** P2-01 to P2-09 pass.

### Phase 3 · Setup commands, built from git

Machines are installed from git with `scripts/install-from-git.sh`, not from the package.

| ID | Test | Pass when |
|---|---|---|
| P3-01 | Rust checks on `{CLIENT}` | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` all pass |
| P3-02 | Install from git on all four VMs | exit 0; `stix --version` prints `stix <version>`, the version in `Cargo.toml`; the binary, collector, cron file and an empty `/etc/default/stix` are in place with the modes the script sets |
| P3-03 | `sudo stix setup hub` on `{HUB}` | exit 0; prints a fingerprint equal to `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`; `stix.conf` has the block in `docs/PLAN.md` (Hub) for `vitals` and the same for `vitals-desktops`; `sshd -t` clean; the hub's own file passes `check_vitals.sh` |
| P3-04 | `setup hub` again | exit 0; says `stix.conf` is already in place; `authorized_keys` unchanged |
| P3-05 | `sshd -t` failure is rolled back | with a broken extra sshd file present and `stix.conf` removed, `setup hub` exits 1 naming `sshd -t`, and `stix.conf` is absent afterwards; after removing the broken file, `setup hub` exits 0 |
| P3-06 | `hub add-key` refuses bad input | an RSA key, junk, a bad label and a missing argument each exit non-zero; `authorized_keys` unchanged |
| P3-07 | `setup node` over SSH on `{SERVER1}` | exit 0 with `--hub`, `--admin`, `--fingerprint`; `node_key` mode 600; `known_hosts` holds the hub key; `/etc/default/stix` is `STIX_ROLE=node` + `STIX_HUB_HOST={HUB_WG}`; one `stix:node-{SERVER1_HOST}` line on the hub; the delivered file passes `check_vitals.sh` with mode 640 |
| P3-08 | `setup node --no-ssh` on `{SERVER2}` | exit 0; prints a `sudo stix hub add-key` command; after running it on the hub, the collector delivers |
| P3-09 | `setup client` over SSH on `{CLIENT}` | exit 0 as `ubuntu`; config, key and `known_hosts` in `~/.config/stix/`; the test pull reports the vitals files |
| P3-10 | Wrong fingerprint refused | `--fingerprint` with a wrong value exits 1 with "not trusting it"; `known_hosts` unchanged |
| P3-11 | `setup node` again | exit 0; `node_key.pub` unchanged; still exactly one `stix:node-{SERVER1_HOST}` line on the hub |
| P3-12 | Privilege checks | `stix setup node` without sudo and `sudo stix setup client` both exit 1 with a message saying how to run them |
| P3-13 | Cron delivers | 21 minutes after setup, each of `{HUB_HOST}`, `{SERVER1_HOST}`, `{SERVER2_HOST}` has a hub file under 15 minutes old and `history_count` of at least 2 |
| P3-14 | 24-hour soak | over 24 hours, no hub file goes more than 15 minutes without a new modification time |

**Gate:** P3-01 to P3-14 pass. P3-14 needs the VM host and the VMs left running for 24 hours. After the stdin fix found in the first run, P3-01, P3-02, P3-07, P3-09 and P3-11 are rerun on the fixed commit.

### App health (between phases 3 and 4)

Run after the phase 3 soak ends: it reinstalls the collector on `{SERVER1}`. `{SERVER1}` stays a node of `{HUB}`, as phase 3 left it. Spec: `docs/app-health.md`.

| ID | Test | Pass when |
|---|---|---|
| AH-01 | Script tests | `shellcheck` clean; `bash tests/collector_test.sh` passes as `ubuntu` and with `sudo` (the root run reads health files as `nobody`); `check_vitals_test.sh` and `collector_run_test.sh` pass |
| AH-02 | A real app, healthy | with a root-owned `/etc/stix/apps.d/demo` and a fresh `state: ok` health file, the hub file has `app_demo=ok` and `app_demo_problems=none`, and passes `check_vitals.sh` |
| AH-03 | A real app with problems | after writing two `problem:` lines, the hub file has `app_demo=problem` and both records, in order |
| AH-04 | Stale health file | a health file 10 minutes old with `max_age_minutes=5` gives `problem` / `not updating` |
| AH-05 | Missing file, then no registration | a missing health file gives `not updating`; removing the registration removes both keys |
| AH-06 | Health file others can't read | mode `0600` gives `unknown` / `health file not readable by others` |
| AH-07 | Health file swapped for a link to `/etc/shadow` | `unknown` / `health file not readable by others`, and nothing from `/etc/shadow` in the hub file |
| AH-08 | Health file is a FIFO | `unknown` / `health file is not a regular file`, and the collector run finishes within 20 seconds |
| AH-09 | Registration not owned by root | `unknown` / `skipped: registration not owned by root` |
| AH-10 | Unsafe `apps.d` | with the folder group-writable, `apps_dir=unsafe` and no `app_*` keys |

**Gate:** AH-01 to AH-10 pass. The first real app, Magvault on its own server, is tried separately once Magvault writes its health file.

### Phase 4 · Client core

`stix status` gives the dashboard's answer as text, so the client core is tested through it on the real hub. Run after the phase 3 soak; P4-10 needs the app health set-up. `cargo test` covers every fixture, every problem rule and the round-trips of the vitals format and the problem log (rulebook §17).

| ID | Test | Pass when |
|---|---|---|
| P4-01 | Rust checks on `{CLIENT}` | fmt, clippy `-D warnings` and `cargo test` pass |
| P4-02 | All healthy | `stix status` prints `no problems (3 servers)`, exit 0; `~/.local/state/stix/problems.log` holds only its header |
| P4-03 | A failed unit appears and resolves | after a failed unit on `{SERVER1}` and a delivery: a `UNIT` line, then `1 problem (3 servers)`, exit 1, one `appeared` line in the log; after clearing it: exit 0 and one `resolved` line; a second `stix status` adds nothing |
| P4-04 | Stale | with `{SERVER2_HOST}.vitals` dated 20 minutes back on the hub: `STALE  {SERVER2_HOST}  no vitals for 20 min` and a `CLOCK  {SERVER2_HOST}` line (the file was dated back by hand), exit 1 |
| P4-05 | Offline replaces content | with a failed unit on `{SERVER1}` and its file dated 40 minutes back: only `OFFLINE  {SERVER1_HOST}  no vitals for 40 min`, no `UNIT` line |
| P4-06 | Hub unreachable | with the config pointing at an unused address: a `HUB … unreachable:` line carrying ssh's reason, exactly the problems shown last time (even if one was fixed on the server meanwhile), no `STALE` or `OFFLINE`, exit 1, within 30 seconds; the log gains only `appeared HUB`, and on return `resolved HUB` plus the real changes |
| P4-07 | Unreadable needs two bad fetches | a truncated file on the hub: the first `stix status` does not show it; the second shows `UNREADABLE` |
| P4-08 | A server leaving the hub | after that file is removed from the hub, `stix status` no longer lists it and the log resolves its problem |
| P4-09 | Could not check | with the config moved away: `could not check`, exit 3 |
| P4-10 | App problems | with the app health demo in `problem` on `{SERVER1}`: one `DEMO  {SERVER1_HOST}  <record>` line per record |

**Gate:** P4-01 to P4-10 pass.

### Phase 5 · TUI

The mockups in `docs/mockups/stix.md` are drawn by the code with placeholder servers, and the `mockups` test fails when they differ, so P5-01 covers "matches the mockups" for every screen. The testbed runs check the real thing: the dashboard in `tmux` on `{CLIENT}` against the live hub, read with `tmux capture-pane`.

| ID | Test | Pass when |
|---|---|---|
| P5-01 | Rust checks | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (the `mockups` test included) and `tests/third-party.sh` pass |
| P5-02 | Version and About | `stix --version` prints `stix <version> (<commit>)` with the version in `Cargo.toml` and the checkout's short commit; `stix about` shows the logo, the licence and every crate of `share/third-party.txt`; the dashboard's About (F1, then `a`) shows the same logo above its text |
| P5-03 | Dashboard at 150×42 | against the live hub: the top line has `Servers ✓ no problems`, `{CLIENT_HOST}`, `● hub reachable`, `✓ checked HH:MM` and `next HH:MM`; the Hub box `{HUB_HOST} file` with `✓ fresh` and its age, and `Hub problems   none`; `Problems 0` with `✓ Nothing needs attention` and `All 3 servers reported in the last 15 minutes.`; `Servers 3` with the three testbed servers freshest first, each `✓ fresh`; the bottom line only keys: `Tab servers   l log   r check now   F1 all keys   q quit`; the layout as the mockup (titles, borders, columns), every date like `27 Dec 2026` |
| P5-04 | 120×36 and too small | 120×36 draws the same panes; 119×36 shows only `The terminal is 119×36; stix needs at least 120×36. Make the window larger, or press q to quit.`, where `l` does nothing and `q` quits |
| P5-05 | A problem and its detail | a failed unit on `{SERVER1}`, then `r`: under Problems a line `! UNIT  {SERVER1_HOST}  stix-fail.service failed`, with `HH:MM` or `<HH:MM` under SINCE, and `! 1` in the top line; Enter on it opens a page with `Servers > {SERVER1_HOST}` in the top line, `Failed units    ! stix-fail.service` under Health, and `Problems 1` with the same problem; Esc returns |
| P5-06 | Log, Export and Clear | `l` (or `L`) shows the UNIT line as `! APPEARED`; `e` writes `~/stix-log-<date>-<time>.txt` holding it, and a second `e` in the same minute one with `-2` after the time; `c` then `n` keeps the log; `c` then `y` keeps only the open UNIT line; after the unit is reset and `r`, the log shows it as `✓ RESOLVED` |
| P5-07 | Ping | Servers pane, `{SERVER1_HOST}`, `p`: the window `Ping {SERVER1_HOST} {SERVER1_WG}` shows `4 packets transmitted, 4 received, 0% packet loss`; any key closes it |
| P5-08 | Help, About, quit | F1 opens the page `Help` (`Servers > Help` in the top line); PgDn scrolls; `a` opens `About stix` with the same commit as `--version`; Esc twice returns to the dashboard; `q` exits with status 0 and the tmux pane shows the shell again |
| P5-09 | Hub unreachable | with the config at an unused address: the top line shows `✖ hub unreachable`; the Hub box says `✖ The hub {WG_NET}.250 can't be reached.`, ssh's reason, and `F1 says under HUB what to do. r checks again.`; the Problems pane has `✖ HUB`; F1 pressed during the check still opens help (the screen does not freeze) |
| P5-10 | Refreshes by itself | left open 11 minutes with no key: the time after `checked` in the top line has moved on by about 10 minutes |
| P5-11 | `stix status` agrees | after P5-05, `stix status` lists the same problems as the Problems pane, in the same order |

**Gate:** P5-01 to P5-11 pass.

### Small additions before packaging

DISK, CLOCK, `machine_id` with DUPLICATE, and `stix hub forget` (`docs/PLAN.md`).

| ID | Test | Pass when |
|---|---|---|
| SA-01 | Checks | Rust checks; `tests/collector_test.sh` as a user and with sudo; `tests/check_vitals_test.sh` |
| SA-02 | `machine_id` arrives | every hub file has `machine_id` equal to that machine's `/etc/machine-id`, and passes `check_vitals.sh` |
| SA-03 | DISK | a copy of a server's file with `root_pct=93`: `DISK  <name>  root disk 93% full`; with 89 it is gone |
| SA-04 | CLOCK | a server's clock set 10 minutes ahead: `CLOCK  <name>  clock 10 min ahead of the hub's` (9 to 11 min); after the clock is put right and it delivers again, resolved |
| SA-05 | DUPLICATE | one file name written with machine id A, then B: no DUPLICATE (a reinstall); then A again: `DUPLICATE … two machines report as …` |
| SA-06 | `hub forget` | removes the file and the `node-<name>` key; the server leaves `stix status`; its next delivery is refused (`Permission denied (publickey)`); refuses the hub's own name and a bad name; after `setup node` and `add-key` it reports again |

**Gate:** SA-01 to SA-06 pass.

### Misuse and robustness (before the first real server)

The two package runs found bugs only where nothing had looked: misuse, the package's life
cycle, and the command line under strain. This set looks there on purpose. Some pass
conditions describe what stix *should* do and may not do yet; a failure here is a finding
for the next fix, not a broken test.

**General pass rule for every MU test:** no crash (no exit 101, no `panicked`); every refusal
is one `stix:` or `collect_vitals:` line that says what is wrong and what to do; a refused
command changes nothing; whatever a mistake changed is put right by running the documented
command again; nothing from a file or an argument is executed.

| ID | Test | Pass when |
|---|---|---|
| MU-01 | `setup hub` on a node | refused, naming the hub it reports to; nothing changed; the node keeps reporting |
| MU-02 | `setup node` twice in a row, and `setup client` twice | the second run succeeds; one line per machine in a key list on the hub, not two (a client has one in each of the two lists) |
| MU-03 | A node before the hub is set up | stix installed on the hub, `setup hub` not run: `setup node` shows the hub's own message (no key list; run `sudo stix setup hub` first), then says the hub was reached and to run `setup hub` there first; it does not blame a key-only hub. After `setup hub`, running `setup node` again works. With a wrong admin password instead: "Could not log in to the hub as …" and the one line to run |
| MU-04 | Hub stopped, address mistyped | sshd stopped on the hub; `--hub {WG_NET}.99`; `--hub hubb`: each gives the reason (refused, timed out or no route, can't resolve) and writes nothing (`/etc/default/stix`, `/etc/stix/` unchanged) |
| MU-05 | Ctrl-C in the middle of setup | at the fingerprint question and at the admin question: nothing half-written (no `.stix-tmp` files, `/etc/default/stix` as before); the next run works |
| MU-06 | `add-key` misuse | the same key under a second label of the same kind (`node-…`): one line, the newer label; under a label of another kind (`client-…`): refused, nothing changed; an RSA key: refused; a label already used with another key: replaced, and it says "Replaced" |
| MU-07 | `forget` misuse | the hub's own name: refused; a key label (`client-{CLIENT_HOST}-ubuntu`, `node-{SERVER1_HOST}`): refused, keys untouched; a client's host name (`{CLIENT_HOST}`): rc 1, "no file and no key"; the same server twice: the second is rc 1 |
| MU-08 | Broken client config | `~/.config/stix/config` empty, with a garbage line, without `hub=`, made a directory: `stix status` rc 3 with one line naming the file each time; `stix` the same; `stix setup client` puts it right (an empty directory is replaced with a note; one with files in it is refused by name), but stops at the garbage line, names it and changes nothing until it is removed (AD-12), and no `.stix-tmp` file is left |
| MU-09 | Broken `/etc/default/stix` | `STIX_ROLE=banana`; a line `STIX_HUB_HOST=$(touch /tmp/pwned)`; the file made a directory: the collector prints one error line, `/tmp/pwned` never exists; `setup node` puts the second right, but refuses at the first and the third, exit 1, and changes nothing until the role is corrected or the directory removed; each of these two messages names the file, says what is wrong with it (the unknown role; that it is a directory) and says what to do next, and ends with `nothing was changed`; no `.stix-tmp` file is left in `/etc/default` |
| MU-10 | Broken key list on the hub | deleted: every machine is refused, and `sudo stix setup hub` makes a new empty list, says it was missing and to run setup again on EVERY machine that did so before; a garbage line added by hand: `add-key` and `forget` still work and keep the good lines |
| MU-11 | Broken problem log | garbage lines, a wrong first line, deleted, made a directory, mode 000: `stix status` still answers (0 or 1) or says rc 3 with the reason; never crashes; the dashboard the same |
| MU-12 | Broken cache | `~/.cache/stix` deleted while the dashboard is open; mode 000; a file named `x.vitals` that is a directory or a symlink to `/etc/shadow`: the next check copes (rebuilds, or rc 3 with the reason); nothing from `/etc/shadow` is shown |
| MU-13 | Lost node key | `/etc/stix/node_key` deleted on a node: the collector prints one line; `setup node` makes a new key and prints a new `add-key` line |
| MU-14 | Command line under strain | every command with `| head -0`, `> /dev/full` and `< /dev/null`; and odd arguments: `stix status extra`, `stix --version --help`, `stix setup node --hub` (no value), `--hub=` (empty), a 10 000-character argument, non-ASCII text: no crash, a clear line, the documented exit code |
| MU-15 | Dashboard under strain | in tmux: resized 150x42 → 100x30 → 120x36 while running; 200 key presses as fast as tmux sends them; WireGuard down on the hub for two checks and back: the screen follows each size, shows HUB and then clears it, never freezes, and `q` quits |
| MU-16 | A node renamed without new setup | `hostnamectl set-hostname` on a node, no setup: a new server appears under the new name if its key still works, the old name goes OFFLINE; the help's "Rename a server" steps then leave one entry |
| MU-17 | The hub's disk full | **Never fill a disk of the four 26.04 VMs.** The small file system of "How to run MU-17", below, is preferred and may run on them; it passes only if it is removed afterwards. A really full root disk runs on `{INTERIM}` only, last, on a throwaway hub, after a timer is set that removes the fill file ten minutes later. If the timer can't be set, it is **not run, accepted by the designer, the safety net couldn't be set**: the repository's tests and the small file system cover the readings. On the hub, fill the root disk with `fallocate` until nothing is free: `sudo /usr/lib/stix/collect_vitals.sh` prints exactly one line, `collect_vitals: can't write …: disk full`, rc 1, and no `printf: write error`; with under 10 % free but room to write, the hub shows DISK for itself; after the file is deleted, everything recovers within one cycle. (A hub that filled before its last report shows STALE, not DISK: a known limit) |
| MU-18 | The client's clock wrong | on the client, clock 2 hours ahead, then 2 hours behind: every server keeps its real state, and one line `CLOCK <client>  this client's clock is 120 min ahead of/behind the hub's` appears; after the clock is put right it resolves |

| MU-19 | One odd entry on the hub (audit A-S2) | `sudo install -d -o vitals -g vitals /var/server-status/files/zz.vitals` and a server file set to mode 000: clients still show every other server as before, plus UNREADABLE for those two after two checks; never HUB. With the hub's own file as the server file, the dashboard says `✖ unreadable`, and not `fresh`, for it in the Servers pane and the Hub box while its last good report is under 35 minutes old |
| MU-20 | The hub's folder missing (audit A-M1) | `sudo mv /var/server-status/files /var/server-status/files.off`: `stix status` says HUB "folder can't be read", rc 1, never `no problems (0 servers)`; the log shows no servers resolved; after moving it back, all clear |
| MU-21 | Two checks at once (audit A-M3) | the dashboard open while `stix status` runs in a loop for one refresh: no server vanishes, nothing is logged as resolved that wasn't |
| MU-22 | The hub's own file (audit A-S1) | on the hub, `sudo strace -f -e trace=file /usr/lib/stix/collect_vitals.sh 2>&1 \| grep '\.tmp'`: the temp file is in `/var/server-status/`, never in `files/` |
| MU-23 | A flooding file (audit A-S3) | a generated server file near 64 KB with 300 failed units and 30 apps of 10 long records: at most 20 UNIT lines plus one "and N more", at most 80 APP lines; the log grows by a bounded amount per check |
| MU-24 | A damaged log (audit A-M5) | `printf 'x\xc3' >> ~/.local/state/stix/problems.log`, two checks: no second header, nothing logged twice; then cause one new problem: its line is on a line of its own and `stix` shows it in the log; a log whose first line is replaced: `stix status` rc 3 naming the file, the file untouched |
| MU-25 | SFTP restrictions (audit A-S2) | with a node key over `sftp -b -`: `rm`, `mkdir`, `symlink`, `chmod` and `rename` in `/files` are all refused. The node's own delivery prints no "fsetstat" line, and **a shorter file replaces a longer one**: with scp as the node's key, upload 5,000 bytes, then 1,000 bytes, to `/files/mu25.vitals`; the hub's copy is exactly 1,000 bytes and matches (then delete it as root) |
| MU-26 | Quick runs are not 20 minutes | on {SERVER1}, load above 2 × cores (`stress-ng --cpu` or busy loops), then run the collector three times within a minute: no CPU line on the client. Keep the load up through three cron runs (about 20 minutes): `CPU  {SERVER1_HOST}  load N on 1 core` appears, and only the dashboard says since when (`HH:MM` or `<HH:MM` under SINCE); stop the load: it clears on the next report |

**How to run MU-17.** Preferred: fill a small file system mounted at the folders the collector writes, and leave the root disk alone. This may run on the testbed VMs. On the hub:

```
sudo systemctl stop cron
sudo truncate -s 200M /root/mu17.img && sudo mkfs.ext4 -q -F -m 0 /root/mu17.img
sudo mkdir /mnt/mu17 && sudo mount -o loop /root/mu17.img /mnt/mu17
```

Do the next part once with `DIR=/var/lib/stix`, then once with `DIR=/var/server-status`, one at a time:

```
sudo cp -a $DIR /mnt/mu17/copy && sudo mount --bind /mnt/mu17/copy $DIR
sudo dd if=/dev/zero of=/mnt/mu17/fill bs=1M      # ends with "No space left on device"
sudo /usr/lib/stix/collect_vitals.sh; echo "rc=$?"
sudo rm /mnt/mu17/fill && sudo systemctl start cron
# wait one cycle, check that everything has recovered, then:
sudo systemctl stop cron && sudo umount $DIR && sudo rm -r /mnt/mu17/copy
```

**Remove it afterwards, also when a step failed** (`umount` of a folder that isn't mounted only says so):

```
sudo systemctl stop cron
sudo umount /var/lib/stix; sudo umount /var/server-status
sudo umount /mnt/mu17 && sudo rmdir /mnt/mu17 && sudo rm /root/mu17.img
sudo systemctl start cron
```

It passes only if, after that, `for d in /var/lib/stix /var/server-status /mnt/mu17; do findmnt "$d"; done` prints nothing, `/mnt/mu17` and `/root/mu17.img` are gone, cron is running, and one collector run exits 0 and prints nothing.

- The line names `/var/lib/stix/out.…` in the first round and `/var/server-status/.HOST.tmp` in the second (`HOST` is the hub's name). Each round: one line, `disk full`, rc 1, no `printf: write error`.
- Mount over `/var/server-status`, not over `files/`: a report is first written beside `files/` and then moved in. `cp -a` onto a subfolder keeps the owners and modes sshd needs (`root:vitals` 750 on the folder, `vitals:vitals` 750 on `files/`); check them with `stat -c '%U:%G %a'`. The root of a new file system has neither, so don't mount it there directly.
- What this misses: the hub's DISK line, which only reads `/` and `/home`, and whatever else a full root disk breaks outside these two folders (the journal, cron, sshd logins). Reports that nodes deliver during the second round are gone at the unmount; the next cycle brings new ones.

The really full root disk, with the hub's DISK line, runs on `{INTERIM}` (`docs/test-bot.md`, "Destructive steps on `{INTERIM}`"); the report says it ran on 26.10.

**Gate:** every MU test passes, or its failure is fixed and passes in a retest.

### Additions after 0.1.4

MISSING, CHECK, a `/home` disk of its own, the wider count of failed logins and search for the last login, and what is new in the dashboard (`docs/PLAN.md`). Run on the state phase 3 leaves, with every machine built from the commit under test.

| ID | Test | Pass when |
|---|---|---|
| AD-01 | An expected server without a file (`{CLIENT}`) | with `expect=ghost1` in the client config: `MISSING  ghost1  no file on the hub`, exit 1, the server count unchanged; on the dashboard it is `! MISSING`, and `ghost1` has a row in the Servers pane after the servers with a file: its name and `! no file on the hub`, a dash (`—`) for everything else, and not counted in the pane's title; Enter, `d` and `p` on it open nothing, and the bottom line says `! ghost1 has no file on the hub`; `expect={SERVER1_HOST}`, which has a file, adds nothing |
| AD-02 | MISSING resolves and comes back (`{HUB}`, `{CLIENT}`) | once `ghost1.vitals` is on the hub the line is gone and the log has one `resolved` MISSING line; after the file is removed MISSING is back |
| AD-03 | `setup client` again (`{CLIENT}`) | on a client already set up, whose config has comments, `expect=` lines, a blank line and indents around `hub=` and `user=`, and other values for those two: exit 0, `kept its comments and expect= lines`; only the values of `hub=` and `user=` have changed, where they stand, `desktop_user=vitals-desktops` is added at the end when the hub takes desktops, and every other line is as it was |
| AD-04 | A tool that never answers (`{SERVER1}`) | with a stand-in for `zpool` that hangs: the collector exits 0 within 60 s and delivers; the file has `probes_hung=zpool` and `zfs=unknown`, its other readings are as before, and it passes `check_vitals.sh`; the client shows `CHECK  {SERVER1_HOST}  zpool did not answer in 20 s` (`! CHECK` on the dashboard), no ZFS line, exit 1; after a run without the stand-in it resolves |
| AD-05 | A tool still stuck from an earlier run (`{SERVER1}`) | while the process noted in `/var/lib/stix/stuck.zpool` lives, the tool is not started and the file still has `probes_hung=zpool` and `zfs=unknown`; once it is gone, the next run starts the tool again, `probes_hung` is absent and the note is removed |
| AD-06 | Quick tools are never called hung (`{SERVER1}`, one core) | `tests/probe_loop.sh 20000`, alone and beside a busy loop: `hung 0, wrong 0` both times |
| AD-07 | A `/home` disk fills up (`{INTERIM}`) | with a local file system of its own on `/home`: `home_pct` is `df`'s figure and no DISK line while there is room; at 90 % or more `DISK  {INTERIM_HOST}  home disk N% full`, `✖ DISK` on the dashboard like the root disk's, and `home` as the subject in the log; with room again it resolves |
| AD-08 | No `/home` disk (`{SERVER1}`) | no `home_pct` line in the file and no DISK line for it |
| AD-09 | Wrong passwords (`{HUB}`, from `{CLIENT}`) | five wrong passwords, three of them in one connection, raise the hub's `failed_logins` by 5; the client shows `LOGINS  {HUB_HOST}  N failed SSH logins in the last hour` |
| AD-10 | Attempts with only a key (`{HUB}`, from `{CLIENT}`) | each of three connections with a key the hub doesn't know raises `failed_logins` by 1 |
| AD-11 | Last login without `last` (`{INTERIM}`) | `last_login` is the newest session of a person in the login journal, with its time in UTC; a later login of `syncstix` doesn't change it |
| AD-12 | A config line setup doesn't know (`{CLIENT}`) | on a client already set up, with `Expect=web01` added as the last line of the config, line N: `stix setup client` exits 1 with `stix: nothing was changed: PATH: line N: unexpected line in config: "Expect=web01"` (PATH is the config's full path), and the config is the same as before; `stix status` names the same line, exit 3 |
| AD-13 | The splash (`{CLIENT}`) | the first start after a login shows `V I T A L S T A T I S T I X` and what stix is doing for about 3 seconds, then the dashboard; the next start shows none; any key skips it and does nothing else |
| AD-14 | Ctrl-C (`{CLIENT}`) | it quits from the dashboard, a server's page, the log, the question about clearing it, help, About, ping, the splash and a window that is too small, each time with exit status 0 and a shell that works as before; the log is not cleared |
| AD-15 | Serious problems first (`{HUB}`, `{CLIENT}`) | with a DISK and a MISSING problem found by the same check, `stix status` (and so a mail from cron) has DISK above MISSING, and the dashboard `✖ DISK` above `! MISSING`, with `✖ 1 ! 1` in the top line; the log has MISSING first, its order by kind |
| AD-16 | A signal ends the dashboard (`{CLIENT}`) | TERM, HUP, INT and QUIT (from `kill`), each on the dashboard and TERM also on the splash: stix ends within about a second, the shell's own screen, cursor and echo are back, no `sftp` of the check is left, and the exit status names the signal: 143, 129, 130 and 131 |
| AD-17 | Two signals close together (`{CLIENT}`) | HUP and, 0.1 seconds later, TERM: as after the first alone, with exit status 129 |
| AD-18 | A stix that is stuck (`{CLIENT}`) | with a terminal that takes no more output: one TERM ends stix after about 5.5 seconds, status 143; TERM and then HUP 1.5 seconds later end it within a second of the HUP, status 129; both times the terminal's settings are as before. That the old picture stays and the cursor is hidden until `reset` is a known limit, not a failure |
| AD-19 | An ignored HUP stays ignored (`{CLIENT}`) | started with HUP ignored, as `nohup` does it: the dashboard goes on after HUP, and TERM ends it as in AD-16 |
| AD-20 | A signal during `stix status` (`{CLIENT}`) | TERM, HUP, INT and QUIT (from `kill`) and Ctrl-C, each while it copies: it ends within about a second and prints nothing itself, no `sftp` of the check is left, and the exit status is 143, 129, 130, 131 and 130; the cached reports and the problem log are as before, and the next `stix status` works as usual |

**AD-07 runs on `{INTERIM}` only**, never on the four 26.04 VMs: a disk over `/home` hides every user's home and the ssh keys. From a root session that stays open, a timer that unmounts it ten minutes later is set before mounting (`docs/test-bot.md`, D.7). If the timer can't be set, it is **not run, accepted by the designer, the safety net couldn't be set**. The repository's tests also cover the reading with made-up mount lists and a stand-in `df` (`tests/collector_test.sh`) and the DISK line from a saved report (`src/status.rs`).

A network `/home` is not tested: no machine here has one.

**Gate:** AD-01 to AD-20 pass.

### Web pages

The web pages that a server reports, `stix web`, the pane on a server's page, and a server's own list (`docs/PLAN.md`, "Web pages"; `docs/formats.md`). WP-01 to WP-10 run as root on a copy of the collector with made-up settings under `/srv/webtest` and accounts named `webt…`, in this order; a "page" there is one entry of the report. OWN stands for the machine's own address.

| ID | Test | Pass when |
|---|---|---|
| WP-01 | What the reader may do (`{HUB}`) | the settings of each account are read with that account's number and main group only: no other groups, no capabilities, `NoNewPrivs` 1 |
| WP-02 | Settings that belong to somebody else (`{HUB}`) | with a hard link or a symbolic link to another account's settings, or a link to `/etc/shadow`, in place of an account's own: its page is `unknown`, the others are as before |
| WP-03 | Only the main group of a service's account (`{HUB}`) | settings that the service's account can read through its main group give `Forgejo` with `http://OWN:3999`; through another of its groups, or readable by root only, `unknown` |
| WP-04 | A service that runs as root, with a loose folder (`{HUB}`) | `CUPS` with `http://localhost:631` and `local`; `unknown` while its folder, or the one above, can be written by group or others |
| WP-05 | The list by hand, and the journal (`{HUB}`) | good lines are taken as `hand`; a wrong line is skipped; a list that group can write, a link, or one in a loose folder is ignored; the journal gets one line for each change of the file, with the number and the reason and never the text, and the run prints nothing; `hide` leaves an entry out, and a line with a found program's name takes its place |
| WP-06 | A second name for a number (`{HUB}`) | two accounts with one number each keep their own page; a service whose account has root's number is `unknown`, and nobody read its settings |
| WP-07 | A reader that is stopped from its own account (`{HUB}`) | only that account's page is `unknown`, the run takes at most 3 seconds longer, and no process is left |
| WP-08 | More than 20 accounts, and the time (`{HUB}`) | 25 accounts give 20 pages, the first 20; at most 3 seconds more than with none |
| WP-09 | A dead network home, and an automount (`{HUB}`) | both are passed over: no page, nothing mounted, no delay |
| WP-10 | From cron (`{HUB}`) | the same pages as by hand, no mail, nothing from `setpriv` or `runuser` in the journal; afterwards the lists of accounts and groups are as they were |
| WP-11 | A server's own list (`{SERVER1}`, `{CLIENT}`) | with a good and a wrong line in `/etc/stix/web_addresses`: `stix setup node` names the wrong one with its number and reason, `(line skipped)`, exit 0; the journal has it once, however often the collector runs; the collector prints nothing, so there is no mail; the text of the line is nowhere; the client shows the good one as `added by hand` |
| WP-12 | What `stix web` prints (`{CLIENT}`) | one line for each page of all servers, or with a name of that server: server, name, whole address, `reported DATE TIME`, and `this machine only` or `added by hand`; `port unknown` in place of an address that isn't known; `Syncthing (ann)` with its account; 20 for one server at most; a server without pages: `no web pages reported by NAME`, exit 0 |
| WP-13 | Its exit codes, and that it leaves no trace (`{CLIENT}`) | 0 with the list although that server has a problem; 1 for a server without a readable report, and with the hub away, then with the list from the last reports; 2 for wrong use; 3 when not set up; the problem log and the cache are the same before and after |
| WP-14 | The pane "Web pages" (`{CLIENT}`) | on the server's page below the readings, as wide as the screen, with `reported DATE TIME` at the right end of its title's line; name, address, and `this machine only`, `— port unknown` or `added by hand`; a long address stays on one line and ends in `…`; it scrolls with the page; grey when the server is offline; a server without pages has no pane |

**Still to be tested.** WP-01 to WP-10 passed as root on the test hub before the change was merged, but for the last part of WP-05 (`hide`). That run did not cover these, and nobody has run WP-11 to WP-14 on the testbed yet:

| ID | Test | Pass when |
|---|---|---|
| WP-15 | A server that isn't the hub (`{SERVER1}`) | WP-01 to WP-10 pass there; OWN is the address with which it reaches the hub |
| WP-16 | Ubuntu 26.10 (`{INTERIM}`) | the same there |
| WP-17 | Real settings of CUPS (`{SERVER1}`, `{INTERIM}`) | with Ubuntu's package as installed: `CUPS` with `http://localhost:631`, `this machine only`; `CUPS = hide` hides it |
| WP-17a | Syncthing 1.x from Ubuntu's own package, 1.29 on 26.04 (`{SERVER1}`) | `Syncthing (stixsync)` with the address from its own settings, wherever this version puts them: `this machine only` on loopback, the server's own address when it listens on all; the same with the settings in the other place; with settings in both, those in `~/.config/syncthing`, before `~/.local/state/syncthing` |
| WP-17b | Syncthing 2.x from Syncthing's own package source, as on the real installs (`{SERVER1}`, `{INTERIM}`) | as WP-17a |
| WP-18 | A home on real NFS (`{SERVER2}`, `{SERVER1}`) | the Syncthing of an account whose home is on NFS is not listed, whether the NFS server answers or not; the run takes no longer with a dead one, and there is no CHECK; added by hand it is listed |

The tester first notes which Syncthing each VM has. The other version is added only where the owner's rules for that VM allow it; otherwise that case is reported as not run, not as failed.

Real settings of Forgejo, Jellyfin and Open WebUI have no step yet: the testbed has no machine for them. They were checked once by hand on real installs on 27 December 2026, read-only: see `Vitalstatistix/2026-12-27_web_pages_real_installs/REPORT.md` in the `odofad/test-evidence` repo.

**Gate:** WP-01 to WP-14 pass. WP-15 to WP-18 belong to the full round.

### Desktops and unknown readings

Desktops (`vitals-desktops`, `setup desktop`, `stix status --desktops` and the dashboard's desktops page), and what else changed since 0.1.5 in what a reading says: unknown readings, CHECK after three failed reports, SMART warnings and failing drives that disappear (`docs/PLAN.md`, "Desktops" and "When a reading is unknown"). Run on the state phase 3 leaves, with every machine built from the commit under test. `{INTERIM}` stands in for the desktop: it is a node, is made a desktop for these tests and is made a node again after them.

| ID | Test | Pass when |
|---|---|---|
| DK-01 | `setup hub` makes the desktops' side (`{HUB}`) | run twice: exit 0 both times; `/var/desktop-status` is `root:vitals-desktops` 750, `files` in it `vitals-desktops:vitals-desktops` 750, the key list `vitals-desktops` `root:root` 644; the servers' key list is unchanged |
| DK-02 | A server becomes a desktop (`{INTERIM}`, `{HUB}`) | `setup desktop` on a server: exit 1, the three steps, nothing changed; after them its file is in the desktops' folder only, its key in the desktops' list only, and that key is refused for `vitals` |
| DK-03 | The client reads the desktops (`{CLIENT}`) | without a `desktop_user=` line `stix status --desktops` exits 3 and says to run `setup client`; after it: `no problems (1 desktop, 1 reporting)`, exit 0; `stix status` counts the servers only |
| DK-04 | A desktop's problem (`{INTERIM}`, `{CLIENT}`) | a failed unit is in `stix status --desktops` (exit 1) and not in `stix status`; failed logins are no problem on a desktop; `stix web` lists its page as `{INTERIM_HOST} (desktop)` |
| DK-05 | A desktop's ignored units (`{INTERIM}`) | a unit on `/etc/stix/ignored_units` is in `failed_units_ignored` and no problem |
| DK-06 | A desktop switched off with a problem (`{INTERIM}`, `{CLIENT}`) | not listed, exit 0, named as silent with an open problem; no `resolved` line in the log; its row `last seen`, no green tick |
| DK-07 | A client that never saw it, and the desktop back (`{CLIENT}`) | a client with an empty log names the silent problem too; when the desktop reports again the problem is listed, and resolves when fixed |
| DK-08 | One name on both sides (`{HUB}`, `{CLIENT}`) | each side counts its own; `hub forget` asks which, `--desktop` removes the desktop's only |
| DK-09 | An expected desktop that never reported (`{CLIENT}`) | a row `never reported`, no problem; without `desktop_user=` there is no desktops page |
| DK-10 | A desktop gone for 30 days (`{HUB}`, `{CLIENT}`) | its row has `! N days`; no problem |
| DK-11 | A hub that hangs on the desktops (`{CLIENT}`) | the servers show at once and another check doesn't wait; the desktops give up after 15 s with a HUB line |
| DK-12 | A desktop away from its hub (`{INTERIM}`) | exit 75 and nothing said; after a day without a delivery, one journal line a day |
| DK-13 | A login over SSH (`{INTERIM}`, `{CLIENT}`) | `last_login_via=ssh`; the desktop's page says `over ssh` |
| DK-14 | A reading that can't be taken (`{SERVER1}`, `{CLIENT}`) | `unknown`; its problem stays, `reading unknown since`; CHECK at the third report, not before; only a good reading resolves |
| DK-15 | fail2ban stopped, and switched off (`{SERVER1}`) | stopped: CHECK at the third report, saying it isn't running; switched off: unknown, no CHECK |
| DK-16 | A server offline with a problem (`{SERVER1}`, `{HUB}`, `{CLIENT}`) | only OFFLINE is listed; the other problem stays open in the log and is back without a second `appeared` |
| DK-17 | A drive that warns (`{SERVER1}`, `{CLIENT}`) | `! SMART` with the drive's words |
| DK-18 | A failing drive stops answering, then is gone (`{SERVER1}`, `{CLIENT}`) | stays a failure while it gives no answer; gone: a yellow `a drive that was failing is gone` with the day it was last seen; back and well: resolved |
| DK-19 | A drive that answered stops answering (`{SERVER1}`, `{CLIENT}`) | `smart=unknown`; CHECK at the third report |
| DK-20 | A problem log that can't be read (`{CLIENT}`) | `stix status` prints the problems, then `could not read the problem log`, exit 3 |
| DK-21 | The lock-down from outside (`{SERVER1}`, `{INTERIM}`, `{HUB}`) | with a server's and a desktop's key: no shell, no forward, no tunnel, no login as the other account, no write into the other's folder |
| DK-22 | An ssh setting that keeps an account out (`{HUB}`; also the throwaway hub on `{INTERIM}`) | `AllowUsers` without `vitals-desktops`: `setup hub` exits 1 with an error that names it and doesn't say `Hub ready.`; with it added: `Hub ready.`, exit 0 |
| DK-23 | Upgrade from 0.1.5 (`{SERVER1}`, `{CLIENT}`) | the node goes on reporting; an open problem keeps its start and isn't logged as resolved or new |
| DK-24 | A settings file with more lines in it (`{SERVER1}`) | with a bare `export` line and an older role line above: it reports; setup warns of the two role lines |
| DK-25 | A first desktop on a clean machine (`{INTERIM}`, `{HUB}`, `{CLIENT}`) | with stix removed completely and just installed again, `setup desktop` makes a key, saves the hub's host key and `STIX_ROLE=desktop`, and prints the `add-key` line; after it the collector delivers, the file is in the desktops' folder only and the client counts one desktop more |
| DK-26 | A failing drive is gone, then forgotten (`{SERVER1}`, `{CLIENT}`) | yellow `a drive that was failing is gone` with the command on the server's page; `--forget-drives` ends it, and it stays ended |
| DK-27 | The command right after a failing drive is pulled (`{SERVER1}`, `{CLIENT}`) | it asks the drives first and forgets the one just taken out |
| DK-28 | The command with the failing drive still there (`{SERVER1}`, `{CLIENT}`) | nothing forgotten, also when the drive gives no answer; as a normal user exit 1, "run it as root" |
| DK-29 | After 0.1.5 had seen a failing drive, all drives well (`{SERVER1}`, `{CLIENT}`) | yellow `a drive that was failing is gone`; the command ends it |
| DK-30 | The same with a listed drive that gives no verdict (`{SERVER1}`, `{CLIENT}`) | red with `smart_unsure=failing`; after 30 days yellow `a listed drive may be failing`; the command ends it and names the drive |
| DK-31 | A full state folder with a tool that gives no answer (`{SERVER1}`) | one line, `disk full`; the drive notes stay whole (the round number and `ask` may change); what `--forget-drives` says is true: it forgot, or `nothing was forgotten`, and a second run bears that out; on a small file system that is removed afterwards |
| DK-32 | A state folder that can't be written to (`{SERVER1}`) | one line naming the folder and `Read-only file system`, exit 1; on a read-only `tmpfs` over the folder, unmounted afterwards |
| DK-33 | The long run over made-up drive histories (on the build machine) | `bash tests/collector_test.sh --drives`: at most 17 misses and 40,050 false alarms (the accepted limit in `docs/PLAN.md`), about 15 minutes |

**Not covered by a step:** a login at a desktop's login screen (no VM has a screen), real drives that warn, fail or vanish and a real graphics card or ZFS pool (the DK tests use stand-ins), and swapped or renamed failing drives (the collector tests make up such histories).

**Not run:** a full `/var`, because the test VMs hold another project's data; the repository's tests cover only the message for a failed write, not a delivery to a full hub. A random comparison of settings files with 0.1.5: the repository's tests compare a fixed list of files.

**DK-25 runs on `{INTERIM}`** with stix removed completely (`docs/test-bot.md`, "Destructive steps on `{INTERIM}`"). DK-02 makes a desktop out of a server, which is not the same.

**Gate:** DK-01 to DK-32 pass.

### Phase 6 · Release (outline)

Before each release the testbed installs the nightly's build from the archive's experimental component and runs the package checks in `docs/packaging.md` and an upgrade from the version before, on 26.04 and on 26.10. Only when they pass is the stable build started (`docs/PLAN.md`, "Each release"). The package that it publishes gets P6-01, a short check of about ten minutes, not a test round. Then real machines upgrade, and every machine keeps reporting.

| ID | Test | Pass when |
|---|---|---|
| P6-01 | The stable package itself (`{SERVER1}` on 26.04, `{INTERIM}` on 26.10) | installed from the archive's stable component as an upgrade from the previous stable version, which asks nothing and keeps the settings; `stix about` shows the release's version; one collector run ends with exit 0 and prints nothing; `stix status` lists the server count as before, exit 0 or 1. A failure goes to the owner at once, because real machines can already see the package |

## Paused servers (0.1.7)

Hub, clients and `{SERVER1}` on the version under test. "Stop its reports" is moving `/etc/cron.d/stix`
on `{SERVER1}` aside, and starting them is putting it back: do that before ending, and `resume` what is
still paused. A pause ends by a report only when an hour has passed since it was set.

| ID | Test | Pass when |
|---|---|---|
| PA-01 | Set and list (`{HUB}`) | `sudo stix hub pause {SERVER1_HOST}`, then `hub paused` lists it; `stat -c '%U:%G %a' /var/server-status/paused` is `root:vitals 640`, also after `setup hub` |
| PA-02 | No key can change the list (`{HUB}`, `{CLIENT}`) | over `sftp` with a server's and a client's key: writing, removing and renaming `/paused` fail and it is unchanged; the desktops' account can't see it |
| PA-03 | Refusals (`{HUB}`) | the hub's own name and a desktop's are refused; an unknown name is taken with a warning, and `hub forget` of it ends that pause |
| PA-04 | Paused, then silent (`{SERVER1}`, `{CLIENT}`) | paused: its row says `pause set`; reports stopped for over 35 minutes: `paused since`, no OFFLINE or STALE, `stix status` says `no problems (2 servers), 1 paused` and then `paused: {SERVER1_HOST} (since …)`, and the log has one PAUSED line |
| PA-05 | It reports again (`{SERVER1}`, `{HUB}`, `{CLIENT}`) | more than an hour after the pause: fresh, `resolved` PAUSED in the log, and `hub paused` says `No server is paused.` |
| PA-06 | Resumed while silent (`{SERVER1}`, `{HUB}`, `{CLIENT}`) | at the next check OFFLINE is back |

## Rules

- A test that fails is reported with the exact output, never retried until it passes.
- Every bug found on a real machine gets a parser test or a fixture before its fix counts as done.
- Fixtures are real collector output (rulebook §7). The only edited fixtures are history values for the prolonged-high rules, and the test says so.
- A test run never changes code or pushes. The report says what was left on the machines.
