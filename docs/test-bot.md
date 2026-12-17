# Test Bot Instructions

Step-by-step instructions for the test bot that runs the machine tests in `docs/test-plan.md`. Follow them in order, record exact output, and write one report per run.

## Rules

1. **Report only.** Do not change code, docs or scripts, do not commit, do not push. If a test fails, record it and carry on; do not fix anything.
2. **Never retry a failure until it passes.** Run a failed step a second time only to confirm it; report both results.
3. **Exact text.** Quote command output exactly, in code blocks. Shorten only long, repetitive output, and say where.
4. **One phase per run** unless told otherwise. Run only the phase you were asked for.
5. **Leave machines usable.** Back up any file you change (`<file>.bak-stixtest`), restore it in the clean-up step, and list everything you left behind in the report.
6. **No secrets in reports or fixtures.** Never paste private keys, passwords, or full `sudo_recent` values. Redact fixtures as described in step 1.16.
7. **Stop and report** if a step would wipe data, touch a disk, change `sshd` on a machine not named as the hub, or needs a password you were not given.

## Before every run

On each test machine (machine A: noble, machine B: resolute; host names are in the test plan):

```bash
lsb_release -ds; uname -r; hostname -s; date -Is
sudo apt-get update -qq && sudo apt-get install -y git shellcheck
[ -d ~/vitalstatistix ] || git clone https://github.com/odofad/Vitalstatistix.git ~/vitalstatistix
cd ~/vitalstatistix && git fetch -q && git checkout -q main && git pull -q --ff-only
git log -1 --format='%h %s'
```

Record the commit hash; every result in the report refers to it. If the two machines are on different commits, stop and report.

Set these for the rest of the run:

```bash
cd ~/vitalstatistix
H=$(hostname -s)
F=/var/server-status/$H.vitals
run() { sudo bash scripts/collect_vitals.sh; echo "rc=$?"; }
```

## Phase 1 · Collector and file contract

Run every step on machine A, then on machine B. Each machine acts as its own hub in this phase.

**Set up (once per machine):**

```bash
[ -f /etc/default/stix ] && sudo cp -a /etc/default/stix /etc/default/stix.bak-stixtest
id vitals 2>/dev/null || sudo useradd -r -m -d /var/lib/vitals -s /usr/sbin/nologin vitals
sudo install -d -o vitals -g vitals -m 750 /var/server-status
printf 'STIX_ROLE=hub\n' | sudo tee /etc/default/stix >/dev/null
sudo rm -f /var/lib/stix/history /var/lib/stix/smart
```

| Step | Test ID | Do | Pass when |
|---|---|---|---|
| 1.1 | P1-01 | `shellcheck scripts/*.sh tests/*.sh; echo "rc=$?"` | no warnings, `rc=0` |
| 1.2 | P1-02 | `bash tests/collector_test.sh` | last line `N passed, 0 failed` |
| 1.3 | P1-03 | `run` | no output except `rc=0` |
| 1.4 | P1-04 | `sudo bash tests/check_vitals.sh "$F"` | `OK /var/server-status/<host>.vitals` |
| 1.5 | P1-05 | `sudo stat -c '%U:%G %a' "$F"` | `vitals:vitals 640` |
| 1.6 | P1-06 | `sudo cat "$F"`, then compare with the commands below | every value agrees (see notes) |
| 1.7 | P1-07 | `sudo rm -f /var/lib/stix/history`, then three times: `run; sudo grep -e '^timestamp=' -e '^history_count=' -e '^history_1_timestamp=' "$F"; sleep 2` | counts are 0, 1, 2; each `history_1_timestamp` equals the previous run's `timestamp` |
| 1.8 | P1-08 | `for i in $(seq 14); do run >/dev/null; sleep 1.1; done; sudo grep -c '^history_.*_timestamp=' "$F"; sudo grep -c '^history_13_' "$F"` | `12`, then `0`; file still passes 1.4 |
| 1.9 | P1-09 | `sudo flock /run/stix.lock sleep 6 & sleep 1; before=$(sudo md5sum "$F"); run; after=$(sudo md5sum "$F"); [ "$before" = "$after" ] && echo unchanged; wait` | `rc=0` at once, `unchanged` |
| 1.10 | P1-10 | `sudo truncate -s 0 /etc/default/stix; before=$(sudo md5sum "$F"); run; [ "$before" = "$(sudo md5sum "$F")" ] && echo unchanged` | only `rc=0`, then `unchanged` |
| 1.11 | P1-11 | `sudo sh -c 'echo STIX_ROLE=bogus > /etc/default/stix'; run` | one line naming `bogus`, `rc=1` |
| 1.12 | P1-12 | `sudo sh -c 'echo STIX_ROLE=node > /etc/default/stix'; run` | one line about `STIX_HUB_HOST`, `rc=1` |
| — | — | `sudo sh -c 'echo STIX_ROLE=hub > /etc/default/stix'` | restore hub mode before going on |
| 1.13 | P1-13 | see "Normal user run" below | `fail2ban` and `smart` are `unknown` if those tools are installed (else `not_present`); `check_vitals.sh` says `OK` |
| 1.14 | P1-14 | `sudo systemd-run --unit=stix-fail false; sleep 2; run; sudo grep '^failed_units=' "$F"; sudo systemctl reset-failed stix-fail.service` | `failed_units` contains `stix-fail.service` |
| 1.15 | P1-15 | `sudo head -n -3 "$F" > /tmp/truncated.vitals; bash tests/check_vitals.sh /tmp/truncated.vitals; echo "rc=$?"` | a line containing `truncated`, `rc=1` |
| 1.16 | P1-16 | save fixtures, see below | each saved file passes 1.4 (except `truncated.vitals`) |

**Notes for 1.6.** Compare against:

```bash
hostname -s; nproc; ip -4 -o addr show; uptime -p; df -P /; last -n 5 -w --time-format iso
grep -E '^(Start-Date|Upgrade):' /var/log/apt/history.log | tail -n 6
```

- `ips`: every non-loopback, non-Docker/bridge IPv4 address, `wg*` addresses first.
- `uptime`: days and hours match `uptime -p`.
- `root_pct`: the `Use%` of `/` without the `%`.
- `last_login`: the newest login that is not `vitals`, `stix` or `reboot`, with its time converted to UTC (`Z`).
- `last_upgrade`: the newest `Start-Date` that has an `Upgrade:` line, converted from local time to UTC. `unknown` is right only if no such entry exists in `history.log` or `history.log.1.gz`.
- `zfs`, `smart`, `gpu_util`, `fail2ban`: `not_present` when the tool is not installed.
- Record any value that disagrees, with both outputs.

**Normal user run (1.13).** Run as your own user, not root:

```bash
T=$(mktemp -d); mkdir "$T/out"; printf 'STIX_ROLE=hub\n' > "$T/stix"
STIX_CONFIG="$T/stix" STIX_STATE_DIR="$T/state" STIX_HUB_DIR="$T/out" STIX_LOCK="$T/lock" \
  bash scripts/collect_vitals.sh; echo "rc=$?"
grep -E '^(fail2ban|smart|failed_logins)=' "$T/out/$H.vitals"
bash tests/check_vitals.sh "$T/out/$H.vitals"
command -v fail2ban-client smartctl
```

**Fixtures (1.16).** Save into `~/vitalstatistix/tests/fixtures/` (leave them uncommitted):

| Fixture | From |
|---|---|
| `healthy-noble.vitals` / `healthy-resolute.vitals` | a normal `run` on machine A / B (note any problems it shows) |
| `first-run.vitals` | `sudo rm -f /var/lib/stix/history; run`, then copy |
| `failed-unit.vitals` | the file from step 1.14 (copy it before the reset) |
| `unknowns.vitals` | the file from step 1.13 |
| `truncated.vitals` | `/tmp/truncated.vitals` from step 1.15 |
| `zfs-degraded.vitals` | only if a machine already has a degraded pool; never degrade a pool to make one |

Copy with `sudo cat "$F" > tests/fixtures/<name>.vitals`. The repository is public, so redact each fixture before saving, keeping the format:

- `hostname` → `test-a` or `test-b`
- each IP address → `10.8.0.1x` for `wg*` addresses, `192.0.2.x` for others
- the user in `last_login` → `testuser`
- `sudo_recent` → keep the number of `|`-separated records, replace each with `<redacted>`

Then run `bash tests/check_vitals.sh tests/fixtures/*.vitals` and record the output (only `truncated.vitals` may fail).

**Clean up (per machine):**

```bash
if [ -f /etc/default/stix.bak-stixtest ]; then sudo mv /etc/default/stix.bak-stixtest /etc/default/stix; else sudo rm -f /etc/default/stix; fi
sudo systemctl reset-failed stix-fail.service 2>/dev/null; rm -rf "$T" /tmp/truncated.vitals
```

Leave the `vitals` user, `/var/server-status`, `/var/lib/stix` and the fixtures in place; list them in the report.

## Phase 2 · Hub lock-down

Run only when asked. Machine A is the hub, machine B is the node; the client can be a third machine or your own user on machine B. Replace `HUB` with machine A's WireGuard address.

**On the hub (A):**

```bash
sudo cp -a /etc/ssh/sshd_config.d /etc/ssh/sshd_config.d.bak-stixtest
sudo tee /etc/ssh/sshd_config.d/stix.conf >/dev/null <<'EOF'
Match User vitals
    ForceCommand internal-sftp -u 0027
    PasswordAuthentication no
    PermitTTY no
    AllowTcpForwarding no
    X11Forwarding no
EOF
sudo sshd -t; echo "rc=$?"                         # P2-01
sudo systemctl reload ssh
sudo install -d -o vitals -g vitals -m 700 /var/lib/vitals/.ssh
sudo install -o vitals -g vitals -m 600 /dev/null /var/lib/vitals/.ssh/authorized_keys
sudo ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub   # record the fingerprint
```

If key logins are later refused with "account is locked", run `sudo usermod -p '*' vitals` and note it in the report.

**On the node (B):**

```bash
sudo install -d -m 700 /etc/stix
sudo ssh-keygen -q -t ed25519 -N '' -C "node:$(hostname -s)" -f /etc/stix/node_key
sudo cat /etc/stix/node_key.pub     # add to the hub as: restrict <this line>
ssh-keyscan -t ed25519 HUB 2>/dev/null | sudo tee /etc/stix/known_hosts
sudo ssh-keygen -lf /etc/stix/known_hosts   # must match the hub fingerprint above
```

For the client, after its first `scp`, compare `ssh-keygen -lF HUB` with the hub fingerprint above. On the hub, append `restrict ` followed by the node's public key line to `/var/lib/vitals/.ssh/authorized_keys`. Do the same for the client key (made with `ssh-keygen -t ed25519 -N '' -C "client:$(hostname -s)" -f ~/.config/stix/id_ed25519` as the client user).

Set `NK="sudo ssh -i /etc/stix/node_key -o BatchMode=yes -o UserKnownHostsFile=/etc/stix/known_hosts"` on the node.

| Step | Test ID | Do (on B unless stated) | Pass when |
|---|---|---|---|
| 2.1 | P2-01 | `sudo sshd -t` on A (above) | `rc=0` |
| 2.2 | P2-02 | `sudo scp -i /etc/stix/node_key -o BatchMode=yes -o UserKnownHostsFile=/etc/stix/known_hosts /etc/hostname vitals@HUB:/var/server-status/p2-test.txt; echo "rc=$?"`, then on A `sudo ls -l /var/server-status/p2-test.txt` and `sudo rm /var/server-status/p2-test.txt` | `rc=0`, file present |
| 2.3 | P2-03 | `timeout 15 $NK vitals@HUB id </dev/null; echo "rc=$?"` and `timeout 15 $NK vitals@HUB 'echo SHELL-OK' </dev/null; echo "rc=$?"` | no `uid=` line and no `SHELL-OK` line (any `rc`) |
| 2.4 | P2-04 | `$NK -W localhost:22 vitals@HUB </dev/null; echo "rc=$?"` | `administratively prohibited` (or similar refusal), non-zero `rc` |
| 2.5 | P2-05 | `sudo ssh -o BatchMode=yes -o PubkeyAuthentication=no -o UserKnownHostsFile=/etc/stix/known_hosts vitals@HUB true; echo "rc=$?"` | `Permission denied (publickey)` — `password` must not be in the list |
| 2.6 | P2-06 | as the client user: `mkdir -p /tmp/pull && scp -p -o StrictHostKeyChecking=accept-new -i ~/.config/stix/id_ed25519 'vitals@HUB:/var/server-status/*.vitals' /tmp/pull/ && stat -c '%n %Y' /tmp/pull/*`, then on A `sudo stat -c '%n %Y' /var/server-status/*.vitals` | modification times are identical |
| 2.7 | P2-07 | `sudo sh -c 'printf "STIX_ROLE=node\nSTIX_HUB_HOST=HUB\n" > /etc/default/stix'; run`, then on A `sudo bash tests/check_vitals.sh /var/server-status/<B>.vitals` | `rc=0`, then `OK` |
| 2.8 | P2-08 | the "Wrong hub key" block below | one stderr line, `rc=1` |
| 2.9 | P2-09 | the "Hub down" block below | `rc=1` within 70 s; `history_1_timestamp` changed |

**Wrong hub key (2.8)** — puts B's own host key in place of the hub's:

```bash
sudo cp /etc/stix/known_hosts /etc/stix/known_hosts.bak-stixtest
sudo sh -c "echo HUB \$(cut -d' ' -f1,2 /etc/ssh/ssh_host_ed25519_key.pub) > /etc/stix/known_hosts"
run
sudo mv /etc/stix/known_hosts.bak-stixtest /etc/stix/known_hosts
```

**Hub down (2.9)** — 192.0.2.1 is a documentation address that never answers:

```bash
sudo sh -c 'printf "STIX_ROLE=node\nSTIX_HUB_HOST=192.0.2.1\n" > /etc/default/stix'
sudo grep -m1 history_1_timestamp /var/lib/stix/history
time run
sudo grep -m1 history_1_timestamp /var/lib/stix/history
```

**Clean up:** set `/etc/default/stix` on B back to `STIX_ROLE=node` and the real hub, or restore its backup. Keep `stix.conf`, the keys and `authorized_keys` (phase 3 builds on them) and list them in the report. If anything in phase 2 failed on the hub, restore `/etc/ssh/sshd_config.d.bak-stixtest`, run `sudo sshd -t` and reload ssh before leaving.

## Report

Write one Markdown file per run: `docs/tests/phase<N>-<commit>-<YYYYMMDD>.md`, uncommitted. Use this layout:

```markdown
# Phase 1 test of <commit> on <machine A> (noble) + <machine B> (resolute) — <date>

Tested <start>–<end> SAST (UTC+2). Report only; no code changed, nothing pushed, this file uncommitted.

## Commit
- <machine A>: <hash> "<subject>", <lsb_release -ds>, kernel <uname -r>
- <machine B>: ...

## Results
| ID | Test | Machine A | Machine B |
|---|---|---|---|
| P1-01 | shellcheck | PASS | PASS |
| ... | ... | ... | ... |

## Failures
### <ID> — <one-line summary>
<exact command, exact output, what was expected>

## Evidence
<one short block per test that needs it: values compared in P1-06, history counts in P1-07, fixtures checked>

## Fixtures saved
<file list and the check_vitals.sh output>

## Left on the machines
<users, folders, files, keys, config changes still in place>
```

Mark a test **PASS**, **FAIL**, or **SKIP** (with the reason, e.g. "no ZFS on this machine"). The phase gate passes only when every test is PASS on both machines; SKIP counts as not passed unless the test plan marks the test optional.
