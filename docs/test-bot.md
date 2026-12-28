# Test Bot Instructions

Step-by-step instructions for the test bot that runs the machine tests in `docs/test-plan.md`. Follow them in order, record exact output, and write one report per run.

## Rules

1. **Report only.** Do not change code, docs or scripts, and do not commit or push to this repo. If a test fails, record it and carry on; do not fix anything. After the run, each failed step becomes one Forgejo issue labelled `test-failure` (`CONTRIBUTING.md`).
2. **Never retry a failure until it passes.** Run a failed step a second time only to confirm it; report both results.
3. **Exact text.** Quote command output exactly, in code blocks. Shorten only long, repetitive output, and say where.
4. **One phase per run** unless told otherwise. Run only the phase you were asked for.
5. **Leave machines usable.** Back up any file you change (`<file>.bak-stixtest`), restore it in the clean-up step, and list everything you left behind in the report.
6. **apt runs with `NEEDRESTART_MODE=l`** (`sudo NEEDRESTART_MODE=l apt-get ...`), so needrestart only lists services and never restarts them or prompts. Use it for every `apt-get` call, including any not written out here.
7. **No secrets in reports or fixtures.** Never paste private keys, passwords, or full `sudo_recent` values. Redact fixtures as described in step 1.16.
8. **Stop and report** if a step would wipe data, touch a disk, change `sshd` on a machine not named as the hub, or needs a password you were not given.
9. **On elever, touch only the four `silly_*` VMs** and their files in `/var/lib/libvirt/images/`. elever is also the Magvault server: never touch another VM, ZFS pool, service or file there. Restoring the `silly_*` disks from their clean backups (below) is the one allowed disk change. No `virsh destroy` unless a VM will not shut down; if you use it, say why in the report.

## Testbed

The tests run on the Silly-VM testbed described in `docs/test-plan.md` (Machines). You work from elever; reach each VM with:

```bash
K=~/.ssh/silly_vms_ed25519
ssh -i $K ubuntu@192.168.122.10   # silly_hub      (WireGuard 10.77.0.1)
ssh -i $K ubuntu@192.168.122.11   # silly_server1  (10.77.0.2)
ssh -i $K ubuntu@192.168.122.12   # silly_server2  (10.77.0.3)
ssh -i $K ubuntu@192.168.122.13   # silly_client   (10.77.0.4)
```

The `ubuntu` user has passwordless sudo on every VM.

A fifth VM, `silly_2610` (Ubuntu 26.10, WireGuard 10.77.0.5), is used only by the steps that name it, as a node or a client, never as the hub. Reach it from claude-vm, not with the key above:

```bash
ssh -i ~/.ssh/id_ed25519 ubuntu@192.168.122.14   # silly_2610
```

It doesn't start by itself with its host. It has no clean backup and is not part of the reset below: put back everything you change on it. It has no graphical login, no real SMART, no GPU and no separate `/home`.

## Before every run

**1. Reset the VMs (on elever).** Every run starts from the clean backups, so results do not depend on an earlier run. Follow "Restore all four VMs" in the testbed notes exactly: check `SHA256SUMS` first, shut the VMs down gracefully, wait for "shut off", convert each `*_clean.qcow2` back, fix owner and mode, start them. Do not detach the seed ISOs or redefine the VMs. If a checksum fails or a VM will not shut off, stop and report.

**2. Check the network (on elever).**

```bash
virsh -c qemu:///system list --all
ssh -i $K ubuntu@192.168.122.10 'for i in 2 3 4; do ping -c2 -W2 10.77.0.$i; done'
```

Every ping must answer. If one does not, run `sudo systemctl restart wg-quick@wg0` on that VM once, then report if it still fails.

**3. Prepare each VM the run uses (on the VM).**

```bash
lsb_release -ds; uname -r; hostname -s; date -Is
sudo NEEDRESTART_MODE=l apt-get update -qq && sudo NEEDRESTART_MODE=l apt-get install -y git shellcheck
[ -d ~/vitalstatistix ] || git clone https://github.com/odofad/Vitalstatistix.git ~/vitalstatistix
cd ~/vitalstatistix && git fetch -q && git checkout -q dev && git pull -q --ff-only
git log -1 --format='%h %s'
```

`silly_client` already has a clone at `/home/ubuntu/Vitalstatistix`; use the fresh `~/vitalstatistix` clone so all VMs match. Record the commit hash; every result in the report refers to it. If the VMs end up on different commits, stop and report.

Then, on each VM, set these for the rest of the run:

```bash
cd ~/vitalstatistix
H=$(hostname -s)
F=/var/server-status/files/$H.vitals
run() { sudo bash scripts/collect_vitals.sh; echo "rc=$?"; }
```

## Phase 1 · Collector and file contract

Run every step on `silly_hub` (machine A), then on `silly_server1` (machine B). Each VM acts as its own hub in this phase.

**Set up (once per machine):**

```bash
[ -f /etc/default/stix ] && sudo cp -a /etc/default/stix /etc/default/stix.bak-stixtest
id vitals 2>/dev/null || sudo useradd -r -m -d /var/lib/vitals -s /usr/sbin/nologin vitals
sudo install -d -o root -g vitals -m 750 /var/server-status
sudo install -d -o vitals -g vitals -m 750 /var/server-status/files
printf 'STIX_ROLE=hub\n' | sudo tee /etc/default/stix >/dev/null
sudo rm -f /var/lib/stix/history /var/lib/stix/smart
```

On `silly_server1` only, also install the tools that P1-13 needs: `sudo NEEDRESTART_MODE=l apt-get install -y fail2ban smartmontools`.

| Step | Test ID | Do | Pass when |
|---|---|---|---|
| 1.1 | P1-01 | `shellcheck scripts/*.sh tests/*.sh; echo "rc=$?"` | no warnings, `rc=0` |
| 1.2 | P1-02 | `bash tests/collector_test.sh; bash tests/check_vitals_test.sh; bash tests/collector_run_test.sh` (as `ubuntu`, not root) | `N passed, 0 failed`, then `check_vitals_test: all fixtures as expected`, then `collector_run_test: passed` |
| 1.3 | P1-03 | `run; sudo ls /var/lib/stix` | no output except `rc=0`; the listing has no `out.*` files |
| 1.4 | P1-04 | `sudo bash tests/check_vitals.sh "$F"` | `OK /var/server-status/files/<host>.vitals` |
| 1.5 | P1-05 | `sudo stat -c '%U:%G %a' "$F"` | `vitals:vitals 640` |
| 1.6 | P1-06 | `sudo cat "$F"`, then compare with the commands below | every value agrees (see notes) |
| 1.7 | P1-07 | `sudo rm -f /var/lib/stix/history`, then three times: `run; sudo grep -e '^timestamp=' -e '^history_count=' -e '^history_1_timestamp=' "$F"; sleep 2` | counts are 0, 1, 2; each `history_1_timestamp` equals the previous run's `timestamp` |
| 1.8 | P1-08 | `for i in $(seq 14); do run >/dev/null; sleep 1.1; done; sudo grep -c '^history_.*_timestamp=' "$F"; sudo grep -c '^history_13_' "$F"` | `12`, then `0`; file still passes 1.4 |
| 1.9 | P1-09 | `sudo flock /run/stix.lock sleep 6 & sleep 1; before=$(sudo md5sum "$F"); run; after=$(sudo md5sum "$F"); [ "$before" = "$after" ] && echo unchanged; wait` | `rc=0` at once, `unchanged` |
| 1.10 | P1-10 | `sudo truncate -s 0 /etc/default/stix; before=$(sudo md5sum "$F"); run; [ "$before" = "$(sudo md5sum "$F")" ] && echo unchanged` | On a machine without `/etc/stix/node_key`: only `rc=0`, then `unchanged`. With a node key: one line that says to run `sudo stix setup node --hub ADDR` again, `rc=1`, then `unchanged` |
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
- `last_login`: the newest login that is not `vitals`, `stix`, `syncstix` or `reboot`, with its time converted to UTC (`Z`). Stock 26.04 and 26.10 have no `last`; then compare with the newest session of class `user` in the journal (`journalctl -r -t systemd-logind`); your own SSH login is the expected value.
- `last_upgrade`: the newest `Start-Date` that has an `Upgrade:` line, converted from local time to UTC. `unknown` is right only if no such entry exists in `history.log` or `history.log.1.gz`.
- `zfs`, `gpu_util`, `fail2ban`: `not_present` when the tool is not installed. `smart`: `not_present` when `smartctl` is missing or finds no SMART-capable disk (the VMs' virtio disk has none).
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
| `healthy-resolute.vitals` | a normal `run` on `silly_hub` (note any problems it shows) |
| `healthy-f2b-resolute.vitals` | a normal `run` on `silly_server1`, with fail2ban installed |
| `first-run.vitals` | `sudo rm -f /var/lib/stix/history; run`, then copy |
| `failed-unit.vitals` | the file from step 1.14 (copy it before the reset) |
| `unknowns.vitals` | the file from step 1.13 |
| `truncated.vitals` | `/tmp/truncated.vitals` from step 1.15 |
| `zfs-degraded.vitals` | not possible on this testbed; SKIP |

Copy with `sudo cat "$F" > tests/fixtures/<name>.vitals`. The repository is public, so redact each fixture before saving, keeping the format:

- `hostname` → `test-a` (silly_hub) or `test-b` (silly_server1)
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

> **Historical.** Phase 2 was run by hand at `fb66dd1`, before the security audit moved the key list to `/etc/stix/authorized_keys/vitals` and chrooted the account to `/var/server-status` (data in `files/`, seen as `/files`). Its steps below use the old layout; later runs set the hub up with `sudo stix setup hub` (phase 3), never by hand.

Run only when asked. `silly_hub` is the hub, `silly_server1` the node, `silly_client` the client (as `ubuntu`). Replace `HUB` with `10.77.0.1`.

Start from reset VMs ("Before every run"), then on `silly_hub` run the phase 1 **Set up** block (it creates the `vitals` user and `/var/server-status`).

To copy public keys onto the hub, run these on elever once the keys exist (each adds one `restrict` line):

```bash
ssh -i $K ubuntu@192.168.122.11 'sudo cat /etc/stix/node_key.pub' | sed 's/^/restrict /' | ssh -i $K ubuntu@192.168.122.10 'sudo tee -a /var/lib/vitals/.ssh/authorized_keys >/dev/null'
ssh -i $K ubuntu@192.168.122.13 'cat ~/.config/stix/id_ed25519.pub' | sed 's/^/restrict /' | ssh -i $K ubuntu@192.168.122.10 'sudo tee -a /var/lib/vitals/.ssh/authorized_keys >/dev/null'
ssh -i $K ubuntu@192.168.122.10 'sudo cat /var/lib/vitals/.ssh/authorized_keys'
```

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

For the client, after its first `scp`, compare `ssh-keygen -lF HUB` with the hub fingerprint above. On the hub, append `restrict ` followed by the node's public key line to `/var/lib/vitals/.ssh/authorized_keys`. Do the same for the client key, made on `silly_client` as `ubuntu` with `mkdir -p ~/.config/stix && ssh-keygen -q -t ed25519 -N '' -C "client:$(hostname -s)" -f ~/.config/stix/id_ed25519` (the elever commands above do both).

Set `NK="sudo ssh -i /etc/stix/node_key -o BatchMode=yes -o UserKnownHostsFile=/etc/stix/known_hosts"` on the node.

Run the steps in the order below. Node delivery (P2-07) comes before the client pull (P2-06), because the pull needs at least one `.vitals` file on the hub.

| Step | Test ID | Do (on B unless stated) | Pass when |
|---|---|---|---|
| 2.1 | P2-01 | `sudo sshd -t` on A (above) | `rc=0` |
| 2.2 | P2-02 | `sudo scp -i /etc/stix/node_key -o BatchMode=yes -o UserKnownHostsFile=/etc/stix/known_hosts /etc/hostname vitals@HUB:/var/server-status/p2-test.txt; echo "rc=$?"`, then on A `sudo ls -l /var/server-status/p2-test.txt` and `sudo rm /var/server-status/p2-test.txt` | `rc=0`, file present |
| 2.3 | P2-03 | `timeout 15 $NK vitals@HUB id </dev/null; echo "rc=$?"` and `timeout 15 $NK vitals@HUB 'echo SHELL-OK' </dev/null; echo "rc=$?"` | no `uid=` line and no `SHELL-OK` line (any `rc`) |
| 2.4 | P2-04 | `$NK -W localhost:22 vitals@HUB </dev/null; echo "rc=$?"` | `administratively prohibited` (or similar refusal), non-zero `rc` |
| 2.5 | P2-05 | `sudo ssh -o BatchMode=yes -o PubkeyAuthentication=no -o UserKnownHostsFile=/etc/stix/known_hosts vitals@HUB true; echo "rc=$?"` | `Permission denied (publickey)` — `password` must not be in the list |
| 2.6 | P2-07 | `sudo sh -c 'printf "STIX_ROLE=node\nSTIX_HUB_HOST=HUB\n" > /etc/default/stix'; run`, then on A `sudo bash tests/check_vitals.sh /var/server-status/<B>.vitals; sudo stat -c '%a' /var/server-status/<B>.vitals` | `rc=0`, then `OK`, then `640` |
| 2.7 | P2-06 | as the client user: `mkdir -p /tmp/pull && scp -p -o StrictHostKeyChecking=accept-new -i ~/.config/stix/id_ed25519 'vitals@HUB:/var/server-status/*.vitals' /tmp/pull/ && stat -c '%n %Y' /tmp/pull/*`, then on A `sudo sh -c 'stat -c "%n %Y" /var/server-status/*.vitals'` (the folder is 750, so the glob must expand under sudo) | modification times are identical |
| 2.8 | P2-08 | the "Wrong hub key" block below | one stderr line starting `collect_vitals: scp to vitals@HUB failed:` and containing `Host key verification failed`, `rc=1` |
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

## Phase 3 · Setup commands, built from git

Run only when asked. Start from reset VMs ("Before every run"), with the repo cloned on all four. `silly_hub` is the hub, `silly_server1` and `silly_server2` are nodes, `silly_client` is the client. Each step says where to run it.

**Toolchain (each VM):**

```bash
sudo NEEDRESTART_MODE=l apt-get install -y cargo rustc
```

On `silly_client` also install `rustfmt` and `rust-clippy` (record the exact package names if they differ).

**Admin access for the SSH steps (on elever).** `setup node` and `setup client` register their key by logging in to the hub as `ubuntu`. On a real network that is your own admin login; on the testbed, give `root` on `silly_server1` and `ubuntu` on `silly_client` a key the hub's `ubuntu` user accepts. This is test scaffolding only; stix never sees these keys, and the next reset removes them.

```bash
K=~/.ssh/silly_vms_ed25519
ssh -i $K ubuntu@192.168.122.11 'sudo ssh-keygen -q -t ed25519 -N "" -f /root/.ssh/id_ed25519 <<<y >/dev/null; sudo cat /root/.ssh/id_ed25519.pub' | ssh -i $K ubuntu@192.168.122.10 'cat >> ~/.ssh/authorized_keys'
ssh -i $K ubuntu@192.168.122.13 'ssh-keygen -q -t ed25519 -N "" -f ~/.ssh/id_ed25519 <<<y >/dev/null; cat ~/.ssh/id_ed25519.pub' | ssh -i $K ubuntu@192.168.122.10 'cat >> ~/.ssh/authorized_keys'
```

#### 3.1 · P3-01 · Rust checks (`silly_client`)

```bash
cd ~/vitalstatistix
cargo fmt --check; echo "fmt rc=$?"
cargo clippy --all-targets -- -D warnings; echo "clippy rc=$?"
cargo test; echo "test rc=$?"
```

Pass when all three are `rc=0` and `cargo test` ends with `test result: ok`.

#### 3.2 · P3-02 · Install from git (all four VMs)

```bash
cd ~/vitalstatistix && bash scripts/install-from-git.sh; echo "rc=$?"
stix --version
stat -c '%n %a %U' /usr/bin/stix /usr/lib/stix/collect_vitals.sh /etc/cron.d/stix /etc/default/stix
wc -c < /etc/default/stix
```

Pass when `rc=0`, `stix <version>` (the version in `Cargo.toml`), modes `755 755 644 644` owned by `root`, and `/etc/default/stix` is 0 bytes.

#### 3.3 · P3-03 · `setup hub` (`silly_hub`)

```bash
cd ~/vitalstatistix
sudo stix setup hub; echo "rc=$?"
sudo ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub
sudo cat /etc/ssh/sshd_config.d/stix.conf
sudo sshd -t && echo sshd-ok
sudo bash tests/check_vitals.sh /var/server-status/files/sillyhub.vitals
```

Pass when `rc=0`, the `Hub ready. Host key fingerprint:` line equals the `ssh-keygen -lf` fingerprint, `stix.conf` matches the block in `docs/PLAN.md` (Hub), `sshd-ok`, and `OK`. **Record the fingerprint as `FP`**; later steps use it.

#### 3.4 · P3-04 · `setup hub` again (`silly_hub`)

```bash
sudo md5sum /etc/stix/authorized_keys/vitals
sudo stix setup hub; echo "rc=$?"
sudo md5sum /etc/stix/authorized_keys/vitals
```

Pass when `rc=0`, the output says `stix.conf already in place`, and both checksums match.

#### 3.5 · P3-05 · `sshd -t` failure is rolled back (`silly_hub`)

Run this as **one command in one SSH session**. While the broken file exists (a few seconds), new SSH logins to the hub fail; the existing session is not affected. If you lose access anyway, use `virsh -c qemu:///system console silly_hub` or restore the hub from its clean backup, and report it.

```bash
sudo sh -c '
  echo "BogusDirective yes" > /etc/ssh/sshd_config.d/zz-stix-broken.conf
  rm -f /etc/ssh/sshd_config.d/stix.conf
  stix setup hub; echo "rc=$?"
  [ -e /etc/ssh/sshd_config.d/stix.conf ] && echo "stix.conf present" || echo "stix.conf absent"
  rm -f /etc/ssh/sshd_config.d/zz-stix-broken.conf
  sshd -t && echo sshd-ok
  stix setup hub >/dev/null; echo "rc2=$?"
  sshd -t && echo sshd-ok-after'
```

Pass when `rc=1` with a line containing `sshd -t rejected`, then `stix.conf absent`, `sshd-ok`, `rc2=0`, `sshd-ok-after`.

#### 3.6 · P3-06 · `hub add-key` refuses bad input (`silly_hub`)

```bash
A=/etc/stix/authorized_keys/vitals
sudo md5sum $A
sudo stix hub add-key 'ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABAQ== x' node-x; echo "rc=$?"
sudo stix hub add-key 'not a key' node-x; echo "rc=$?"
sudo stix hub add-key "$(sudo cut -d' ' -f1,2 /etc/ssh/ssh_host_ed25519_key.pub)" 'bad;label'; echo "rc=$?"
sudo stix hub add-key onlyone; echo "rc=$?"
sudo md5sum $A
```

Pass when the four results are `rc=1`, `rc=1`, `rc=1`, `rc=2`, each with one `stix:` message, and both checksums match.

#### 3.7 · P3-07 · `setup node` over SSH (`silly_server1`)

```bash
FP=<fingerprint from 3.3>
sudo stix setup node --hub 10.77.0.1 --admin ubuntu --fingerprint "$FP"; echo "rc=$?"
sudo stat -c '%n %a' /etc/stix/node_key
sudo cat /etc/stix/known_hosts
cat /etc/default/stix
```

Then on `silly_hub`:

```bash
cd ~/vitalstatistix
sudo grep -c ' stix:node-sillyserver1$' /etc/stix/authorized_keys/vitals
sudo bash tests/check_vitals.sh /var/server-status/files/sillyserver1.vitals
sudo stat -c '%a' /var/server-status/files/sillyserver1.vitals
```

Pass when `rc=0` and the output ends with `Node node-sillyserver1 joined the hub at 10.77.0.1.`; `node_key` is `600`; `known_hosts` has one `ssh-ed25519` line for `10.77.0.1`; `/etc/default/stix` is exactly `STIX_ROLE=node` and `STIX_HUB_HOST=10.77.0.1`; on the hub `1`, `OK`, `640`. Run the setup and the checks after it in one script or session: the checks must still run (before the fix in phase 3's first run, `ssh` consumed the rest of the input). No "Pseudo-terminal will not be allocated" warning should appear.

#### 3.8 · P3-08 · `setup node --no-ssh` (`silly_server2`)

```bash
FP=<fingerprint from 3.3>
sudo stix setup node --hub 10.77.0.1 --fingerprint "$FP" --no-ssh; echo "rc=$?"
```

Copy the printed `sudo stix hub add-key '...' node-sillyserver2` line and run it on the hub from elever: `ssh -i $K ubuntu@192.168.122.10 "<that line>"`. Then on `silly_server2`: `sudo /usr/lib/stix/collect_vitals.sh; echo "rc=$?"`, and on the hub `sudo bash tests/check_vitals.sh /var/server-status/files/sillyserver2.vitals`.

Pass when every `rc=0`, the hub prints `Added the key for node-sillyserver2`, and `OK`.

#### 3.9 · P3-09 · `setup client` over SSH (`silly_client`, as `ubuntu`)

```bash
FP=<fingerprint from 3.3>
stix setup client --hub 10.77.0.1 --admin ubuntu --fingerprint "$FP"; echo "rc=$?"
stat -c '%n %a' ~/.config/stix ~/.config/stix/id_ed25519 ~/.config/stix/config ~/.config/stix/known_hosts
cat ~/.config/stix/config
ls ~/.cache/stix/
```

Pass when `rc=0`, the output says `test fetch worked: 3 server(s) on the hub`, modes `700 600 600 644`, the config is `hub=10.77.0.1` and `user=vitals`, and the cache holds `sillyhub.vitals`, `sillyserver1.vitals`, `sillyserver2.vitals`.

#### 3.10 · P3-10 · Wrong fingerprint refused (`silly_server1`)

```bash
sudo md5sum /etc/stix/known_hosts
sudo stix setup node --hub 10.77.0.1 --fingerprint SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA --no-ssh; echo "rc=$?"
sudo md5sum /etc/stix/known_hosts
```

Pass when `rc=1` with `not trusting it`, and both checksums match.

#### 3.11 · P3-11 · `setup node` again (`silly_server1`)

```bash
sudo md5sum /etc/stix/node_key.pub
sudo stix setup node --hub 10.77.0.1 --admin ubuntu --fingerprint "$FP"; echo "rc=$?"
sudo md5sum /etc/stix/node_key.pub
```

Then on the hub: `sudo grep -c ' stix:node-sillyserver1$' /etc/stix/authorized_keys/vitals`. Pass when `rc=0`, the output includes `Replaced the key for node-sillyserver1`, both checksums match, and the count is `1`.

#### 3.12 · P3-12 · Privilege checks

On `silly_server1`: `stix setup node --hub 10.77.0.1; echo "rc=$?"` (no sudo). On `silly_client`: `sudo stix setup client --hub 10.77.0.1; echo "rc=$?"`. Pass when both are `rc=1`, the first says `needs root; run it with sudo`, the second says `runs as your normal user, not root`.

#### 3.13 · P3-13 · Cron delivers (`silly_hub`)

Wait at least 21 minutes after the last setup step, then:

```bash
sudo sh -c 'now=$(date +%s); for f in /var/server-status/files/*.vitals; do echo "$f age=$(( now - $(stat -c %Y "$f") ))s $(grep ^history_count= "$f")"; done'
```

Pass when `sillyhub`, `sillyserver1` and `sillyserver2` each show `age` under `900s` and `history_count` of at least `2`.

#### 3.14 · P3-14 · 24-hour soak (`silly_hub`)

Start a logger (test scaffolding) right after 3.13. Leave elever and all four VMs running, and do **not** run "Before every run" when you come back.

```bash
echo '*/5 * * * * root stat -c "\%n \%Y" /var/server-status/files/*.vitals >> /var/tmp/stix-soak.log' | sudo tee /etc/cron.d/stix-soak
```

After at least 24 hours:

```bash
head -n 1 /var/tmp/stix-soak.log; tail -n 1 /var/tmp/stix-soak.log
awk '{ if (($1 in last) && $2 != last[$1]) { g = $2 - last[$1]; if (g > max[$1]) max[$1] = g } last[$1] = $2 }
     END { for (f in max) printf "%s max gap %d s\n", f, max[f] }' /var/tmp/stix-soak.log
sudo rm /etc/cron.d/stix-soak
```

Pass when the log spans at least 24 hours and every file's `max gap` is at most `900 s`.

**Report for phase 3:** write the report after 3.13 with P3-14 marked `PENDING`, then add the 3.14 result to the same report when the soak ends.

**Retest after the stdin fix.** The first phase 3 run (`1548461`) passed, but showed that registration over SSH swallowed the rest of a script. After that fix, rerun only 3.1 (Rust checks), 3.2 (reinstall from git on `silly_server1` and `silly_client`), 3.7, 3.9 and 3.11, without resetting the VMs or touching the soak, and add the results to a short report `<YYYY-MM-DD>_phase3_retest_<commit>/REPORT.md`.

## App health (between phases 3 and 4)

Run only when asked, and only **after the phase 3 soak has ended**: it reinstalls the collector on `silly_server1`. Do not reset the VMs: `silly_server1` must still be a node of `silly_hub` from phase 3. Spec: `docs/app-health.md`.

**Set up on `silly_server1`:**

```bash
cd ~/vitalstatistix && git pull -q --ff-only && git log -1 --format='%h %s'
bash scripts/install-from-git.sh
sudo install -d -m 755 /etc/stix/apps.d
sudo install -d -o ubuntu -g ubuntu -m 755 /run/stix-demo
printf 'health=/run/stix-demo/health\nmax_age_minutes=5\n' | sudo tee /etc/stix/apps.d/demo >/dev/null
sudo chmod 644 /etc/stix/apps.d/demo
put() {   # put STATE [PROBLEM...]: write the demo health file atomically, as ubuntu
  local st="$1"; shift
  { printf 'format: app-health/1\nstate: %s\n' "$st"; for p in "$@"; do printf 'problem: %s\n' "$p"; done; } > /run/stix-demo/.health.tmp
  chmod 644 /run/stix-demo/.health.tmp && mv -f /run/stix-demo/.health.tmp /run/stix-demo/health
}
deliver() { sudo /usr/lib/stix/collect_vitals.sh; echo "rc=$?"; }
```

**On `silly_hub`**, to look at what arrived:

```bash
cd ~/vitalstatistix
keys() { sudo grep -E '^(app_|apps_dir)' /var/server-status/files/sillyserver1.vitals; echo "--"; }
chk() { sudo bash tests/check_vitals.sh /var/server-status/files/sillyserver1.vitals; }
```

After every `deliver` on `silly_server1`, run `keys` (and `chk` where the step says) on `silly_hub`.

| Step | Test ID | Do (on `silly_server1` unless stated) | Pass when (`keys` on the hub) |
|---|---|---|---|
| AH.1 | AH-01 | `shellcheck scripts/*.sh tests/*.sh; bash tests/collector_test.sh; sudo bash tests/collector_test.sh; bash tests/check_vitals_test.sh; bash tests/collector_run_test.sh` | no shellcheck output; both collector test runs end `0 failed`; `all fixtures as expected`; `collector_run_test: passed` |
| AH.2 | AH-02 | `put ok; deliver`, then `chk` on the hub | `rc=0`; `app_demo=ok`, `app_demo_problems=none`; `OK` |
| AH.3 | AH-03 | `put problem "serve not accepting commits" "drive EXAMPLE0001 failing"; deliver` | `app_demo=problem`, `app_demo_problems=serve not accepting commits\|drive EXAMPLE0001 failing` |
| AH.4 | AH-04 | `put ok; touch -d '-10 min' /run/stix-demo/health; deliver` | `app_demo=problem`, `app_demo_problems=not updating` |
| AH.5 | AH-05 | `rm /run/stix-demo/health; deliver`; then `sudo mv /etc/stix/apps.d/demo /tmp/demo.reg; deliver`; then `sudo mv /tmp/demo.reg /etc/stix/apps.d/demo` | first `not updating`; then no `app_` lines at all |
| AH.6 | AH-06 | `put ok; chmod 600 /run/stix-demo/health; deliver` | `app_demo=unknown`, `app_demo_problems=health file not readable by others` |
| AH.7 | AH-07 | `rm -f /run/stix-demo/health; ln -s /etc/shadow /run/stix-demo/health; deliver`; on the hub also `sudo grep -c 'root:' /var/server-status/files/sillyserver1.vitals`; then `rm /run/stix-demo/health` | `unknown`, `health file not readable by others`; the count is `0` |
| AH.8 | AH-08 | `mkfifo -m 644 /run/stix-demo/health; time deliver; rm /run/stix-demo/health` | `rc=0` with `real` under 20 s; `unknown`, `health file is not a regular file` |
| AH.9 | AH-09 | `put ok; sudo chown ubuntu /etc/stix/apps.d/demo; deliver; sudo chown root /etc/stix/apps.d/demo` | `unknown`, `skipped: registration not owned by root` |
| AH.10 | AH-10 | `sudo chmod 775 /etc/stix/apps.d; deliver; sudo chmod 755 /etc/stix/apps.d` | only `apps_dir=unsafe`, no `app_` lines |

The `\|` in AH.3 is a plain `|` in the file (escaped only for this table).

**Clean up:** `sudo rm -rf /etc/stix/apps.d /run/stix-demo; deliver`. On the hub, `keys` then shows nothing. Write `<YYYY-MM-DD>_app_health_<commit>/REPORT.md` in the report layout below, with one column (`silly_server1`).

## Phase 4 · Client core (`stix status`)

Run only when asked, **after the phase 3 soak has ended and after the app health run** (it reuses that set-up for P4-10). Do not reset the VMs: phase 3 left `silly_hub` as the hub, both servers as nodes and `silly_client` set up as a client.

**Set up on `silly_client` (as `ubuntu`):**

```bash
cd ~/vitalstatistix && git pull -q --ff-only && git log -1 --format='%h %s'
bash scripts/install-from-git.sh
rm -rf ~/.cache/stix ~/.local/state/stix      # start with an empty cache and log
st()  { stix status; echo "rc=$?"; }
plog() { cat ~/.local/state/stix/problems.log; }
```

On `silly_server1` and `silly_server2`: `cd ~/vitalstatistix && git pull -q --ff-only && bash scripts/install-from-git.sh`, and define `deliver() { sudo /usr/lib/stix/collect_vitals.sh; echo "rc=$?"; }`.

`stix status` lines are `LABEL  server  detail` with the columns padded to the widest label and server listed, so when several problems show, the gaps can be wider than two spaces. Compare the words, not the spacing. The serious kinds (HUB, OFFLINE, UNREADABLE, DUPLICATE, ZFS, SMART, DISK) come before all others. After the problems comes one line with the counts, such as `2 problems (3 servers)`; with the hub unreachable there is none.

#### 4.1 · P4-01 · Rust checks (`silly_client`)

```bash
cargo fmt --check; echo "fmt rc=$?"
cargo clippy --all-targets -- -D warnings; echo "clippy rc=$?"
cargo test; echo "test rc=$?"
```

Pass when all three are `rc=0`.

#### 4.2 · P4-02 · All healthy (`silly_client`)

`st; plog`. Pass when it prints `no problems (3 servers)` and `rc=0`, and the log is just `# stix-problems/1`.

#### 4.3 · P4-03 · A failed unit appears and resolves

On `silly_server1`: `sudo systemd-run --unit=stix-fail false; sleep 2; deliver`. On `silly_client`: `st; plog`.
Then on `silly_server1`: `sudo systemctl reset-failed stix-fail.service; deliver`. On `silly_client`: `st; st; plog`.

Pass when the first `st` shows `UNIT  sillyserver1  stix-fail.service failed` with `rc=1` and the log gains one `appeared` line; then both `st` give `rc=0` and the log has exactly one `resolved` line after it, and nothing more.

#### 4.4 · P4-04 · Stale

On `silly_hub`: `sudo touch -d '-20 min' /var/server-status/files/sillyserver2.vitals`, then **at once** on `silly_client`: `st`. Then on `silly_server2`: `deliver`.

Pass when `st` shows `STALE  sillyserver2  no vitals for 20 min` and a `CLOCK  sillyserver2` line, `rc=1`. The CLOCK line is there because the file was dated back by hand, so its own timestamp no longer fits.

#### 4.5 · P4-05 · Offline replaces content

Deliver on `silly_server2` first, as 4.4 says. On `silly_server1`: `sudo systemd-run --unit=stix-fail false; sleep 2; deliver`. On `silly_hub`: `sudo touch -d '-40 min' /var/server-status/files/sillyserver1.vitals`, then at once on `silly_client`: `st`. Then on `silly_server1`: `sudo systemctl reset-failed stix-fail.service; deliver`.

Pass when `st` shows `OFFLINE  sillyserver1  no vitals for 40 min` and **no** `UNIT` line, `rc=1`.

#### 4.6 · P4-06 · Hub unreachable

Shows that an unreachable hub repeats what was shown last time and logs nothing but HUB, even when a problem was fixed on the server in the meantime.

1. On `silly_server1`: `sudo systemd-run --unit=stix-fail false; sleep 2; deliver`. On `silly_client`: `st` shows `UNIT  sillyserver1  stix-fail.service failed`.
2. On `silly_server1`: `sudo systemctl reset-failed stix-fail.service; deliver` (fixed on the server; the client has not looked yet).
3. On `silly_client`:

```bash
L=~/.local/state/stix/problems.log; n=$(wc -l < "$L")
cp ~/.config/stix/config ~/stix-config.bak
sed -i 's/^hub=.*/hub=10.77.0.250/' ~/.config/stix/config
time st
tail -n +$((n + 1)) "$L"; n=$(wc -l < "$L")
mv ~/stix-config.bak ~/.config/stix/config
st
tail -n +$((n + 1)) "$L"
```

Pass when the first `st` shows `HUB  10.77.0.250  unreachable:` followed by ssh's own reason (a `ssh:` text such as `No route to host` or `Connection timed out`, not only `scp: Connection closed`), plus the `UNIT  sillyserver1  stix-fail.service failed` line shown in step 1, no `STALE` or `OFFLINE` lines, `rc=1`, `real` under 30 s; the log gains exactly one line, `appeared HUB`. The second `st` is `rc=0`, and the log gains exactly `resolved HUB` and `resolved UNIT … stix-fail.service`.

#### 4.7 · P4-07 · Unreadable needs two bad fetches

On `silly_hub`: `sudo sh -c 'head -n -3 /var/server-status/files/sillyhub.vitals > /var/server-status/files/fake.vitals; chmod 644 /var/server-status/files/fake.vitals'`. On `silly_client`: `st; st`.

Pass when the first `st` has no `fake` line, and the second shows `UNREADABLE  fake  last line is not end=1 (incomplete upload)`.

#### 4.8 · P4-08 · A server leaving the hub

On `silly_hub`: `sudo rm /var/server-status/files/fake.vitals`. On `silly_client`: `st; grep -c 'resolved.UNREADABLE.fake' ~/.local/state/stix/problems.log`.

Pass when `st` no longer mentions `fake` (`rc=0`) and the count is `1`.

#### 4.9 · P4-09 · Could not check (`silly_client`)

`mv ~/.config/stix/config ~/stix-config.bak; st; mv ~/stix-config.bak ~/.config/stix/config`. Pass when it says `could not check` and `rc=3`.

#### 4.10 · P4-10 · App problems

On `silly_server1`, repeat the app health **Set up** block (registration and `put`), then `put problem "serve not accepting commits" "drive EXAMPLE0001 failing"; deliver`. On `silly_client`: `st`. Then on `silly_server1`: `sudo rm -rf /etc/stix/apps.d /run/stix-demo; deliver`, and on `silly_client`: `st`.

Pass when the first `st` shows `DEMO  sillyserver1  serve not accepting commits` and then `DEMO  sillyserver1  drive EXAMPLE0001 failing`, in that order (the app's own order), `rc=1`; the second is `rc=0`.

Write `<YYYY-MM-DD>_phase4_<commit>/REPORT.md` in the report layout below, with one column.

## Phase 4 fix retest

Run only when asked. No reset: start from the state phase 4 left. Rebuild from the target commit with `scripts/install-from-git.sh` on `silly_server1`, `silly_server2` and `silly_client` (the hub keeps its install).

| Step | Test ID | Goal |
|---|---|---|
| R.1 | P4-01 | Rust checks (fmt, clippy, test) and `tests/collector_test.sh` as `ubuntu` and with `sudo` |
| R.2 | P2-08 | the wrong-hub-key block from phase 2, on `silly_server1`: the single error line now contains `Host key verification failed` |
| R.3 | P4-06 | the new 4.6 steps above |
| R.4 | P4-10 | 4.10 as written: the two `DEMO` lines in the app's order |

Write `<YYYY-MM-DD>_phase4_retest_<commit>/REPORT.md`, one column, quoting both new log tails from P4-06 in full.

At `6a085d3` the hub still uses the old layout: vitals files sit directly in `/var/server-status/` (not `files/`). Read any hub path in these steps that way.

## Security fix retest

Run only when asked, after the phase 4 fix retest. It checks the fixes from the security audit (`docs/audits/security-audit-6a085d3.md`). Hub layout now: the `vitals` account is chrooted to `/var/server-status` (root:vitals 750), the files are in `/var/server-status/files` (seen by the account as `/files`), and its key list is root's, in `/etc/stix/authorized_keys/vitals`.

**Part A · Upgrade in place** (no reset; start from the state the phase 4 retest left). Rebuild all four VMs from the target commit, then:

| Step | Test ID | Goal |
|---|---|---|
| A.1 | SEC-01 | `sudo stix setup hub` again on `silly_hub`: exit 0; it prints the note that keys in `/var/lib/vitals/.ssh` are no longer used; the old `*.vitals` files are gone from `/var/server-status` itself; owners and modes as above; `sudo sshd -T -C user=vitals,host=x,addr=10.77.0.2` shows `chrootdirectory /var/server-status` and `authorizedkeysfile /etc/stix/authorized_keys/%u` |
| A.2 | SEC-02 | until machines register again, a node's delivery fails with one error line (`Permission denied (publickey)`) and `stix status` on the client shows `HUB … unreachable:` with ssh's reason |
| A.3 | SEC-03 | `sudo stix setup node --hub 10.77.0.1` on both servers and `stix setup client --hub 10.77.0.1` on `silly_client`, registering each key with `hub add-key` as setup prints it: deliveries land in `/var/server-status/files/`, and `stix status` gives `rc=0` |

**Part B · Confinement** (as Part A left things; on `silly_server1`, using the node key with `sftp -b -`):

| Step | Test ID | Goal |
|---|---|---|
| B.1 | SEC-04 | `ls -la /` shows only `files`; `get /etc/passwd` fails; `put` to `/etc/stix/authorized_keys/vitals` fails; `put` to `/x` fails (permission denied); `put` to `/files/sec-test.txt` works (then remove it from the hub) |
| B.2 | SEC-05 | `ssh` as `vitals` gets no shell (`sftp connections only`); `ssh -N -L 2999:127.0.0.1:22` is refused (look for `refused local port forward` in the hub journal or a failed connection on the forwarded port) |
| B.3 | SEC-06 | a key added only to `/var/lib/vitals/.ssh/authorized_keys` on the hub (by hand, as root, for this test; remove it afterwards) is refused |
| B.4 | SEC-07 | S1 regression on the hub: as root, create `/root/sec-target` holding `UNCHANGED` and a symlink `/etc/stix/authorized_keys/.vitals.stix-tmp -> /root/sec-target`, then run any `hub add-key` that setup printed: `/root/sec-target` still reads `UNCHANGED`, the symlink is gone, and the key list is a plain file, root, 644 |
| B.5 | SEC-08 | after a `sudo` command on `silly_server1` and a delivery, `sudo_recent` in its hub file holds `<user> <UTC time>` records and no `COMMAND`, no `/usr/bin` path |
| B.6 | SEC-09 | for the record, on `silly_server1` (no pass or fail): whether `/usr/lib/update-notifier/apt-check` exists, `updates_available` in the file, and the output of `sudo smartctl --scan` and `sudo smartctl --scan-open` |

**Part C · Fresh setup.** Reset all four VMs ("Before every run"), build from the target commit, and run the phase 3 setup tests P3-01 to P3-14 as written (they now use the new paths). Skip the 24-hour soak.

Write `<YYYY-MM-DD>_security_<commit>/REPORT.md`, one column per part.

## Phase 5 · Dashboard

Run only when asked. No reset: start from the fresh setup the security retest left (all four VMs at the phase 3 state, cron running). Rebuild `silly_client`, `silly_server1` and `silly_server2` from the target commit with `scripts/install-from-git.sh` (the build now downloads ratatui's crates, so the VMs need internet); the hub keeps its install. On `silly_client`, `sudo NEEDRESTART_MODE=l apt-get install -y tmux`.

Drive the dashboard in tmux on `silly_client` and read it as text:

```bash
show() { tmux capture-pane -p -t stix; }             # the screen as text
k() { tmux send-keys -t stix "$@"; sleep 1; }        # press keys, let it redraw
start() { tmux kill-session -t stix 2>/dev/null; tmux new-session -d -s stix -x "$1" -y "$2" stix; sleep "${3:-5}"; }
```

Key names for `k`: `Enter`, `Escape`, `Tab`, `Up`, `Down`, `PageDown`, `F1`, `C-c`, and plain letters (`k l`, `k q`). Quote every `show` you rely on in the report.

The first start after a login shows a splash for about 3 seconds, and the first key in that time only skips it. `start` waits 5 seconds, so the dashboard is there after it. Where a step gives `start` a shorter time, its first key is `x`, which skips the splash and does nothing on the dashboard.

What to find on every screen: the top line says where you are, and on the right this computer's name, the hub's state and the check times; the bottom line has only keys, or for a moment a message. A state has its mark in front of its word (`✓` fine, `!` needs a look, `✖` failed, `●` now, `○` not yet, `—` no value), so no colours are needed to read it. A count stands after a title without brackets, `Servers 3`. Dates are written `27 Dec 2026`.

| Step | Test ID | Goal |
|---|---|---|
| 5.1 | P5-01 | on `silly_client`: fmt, clippy, `cargo test` (77 tests or more, `mockups` among them) and `bash tests/third-party.sh` |
| 5.2 | P5-02 | `stix --version` matches `git rev-parse --short HEAD`; `stix about` head and crate count |
| 5.3 | P5-03 | `start 150 42`; `show` |
| 5.4 | P5-04 | `start 120 36`, `show`; `start 119 36`, `show`; `k l`, `show`; `k q`; `tmux has-session -t stix` should fail |
| 5.5 | P5-05 | on `silly_server1`: `sudo systemd-run --unit=stix-fail false; sleep 2; sudo /usr/lib/stix/collect_vitals.sh`; then `start 150 42`, `k r`, wait 5 s, `show`; select the UNIT line (`k Down` as needed) and `k Enter`; `show`; `k Escape` |
| 5.6 | P5-06 | `k l`, `show`; `k e`, `show`, `k e`, then `ls ~/stix-log-*.txt` (two files, the second with `-2` if both were in one minute) and `cat` the first; `k c`, `show` (the question), `k n`; `k c`, `k y`, `show`, and `cat ~/.local/state/stix/problems.log`; then on `silly_server1` `sudo systemctl reset-failed stix-fail.service` and deliver; `k Escape`, `k r`, wait 5 s, `k L`, `show` |
| 5.7 | P5-07 | `k Escape`; `k Tab`, move to `sillyserver1`, `k p`, wait 10 s, `show`; `k x` |
| 5.8 | P5-08 | `k F1`, `show`; `k PageDown`, `show`; `k a`, `show`; `k Escape`, `k Escape`, `show`; `k q`; `tmux has-session -t stix` should fail (the program ended) |
| 5.9 | P5-09 | back up `~/.config/stix/config`, set `hub=10.77.0.250`; `start 150 42 1`; at once `k x F1` and `show` (help opens; the top line says `● checking` if the check still runs); `k Escape`, wait 15 s, `show`; `k q`; restore the config |
| 5.10 | P5-10 | `start 150 42`; `show` (note the time after `checked` in the top line); wait 11 minutes with no keys; `show`; `k q` |
| 5.11 | P5-11 | after 5.5 (before the reset in 5.6): `stix status` lists the same problems as the Problems pane, in the same order |

Write `<YYYY-MM-DD>_phase5_<commit>/REPORT.md`. Remove `~/stix-log-*.txt` afterwards and list anything else left on the machines.

## Small additions

Run only when asked. No reset. Rebuild **all four** VMs from the target commit with `scripts/install-from-git.sh` (the hub too: its collector now sends `machine_id`), then wait for one cron delivery from every server (or run the collector by hand on each). Use `stix status` on `silly_client` unless a step says otherwise. Fake files on the hub are written as root: `sudo install -o vitals -g vitals -m 640 <src> /var/server-status/files/<name>.vitals`, and removed at the end.

| Step | Test ID | Goal |
|---|---|---|
| S.1 | SA-01 | on `silly_client`: fmt, clippy, `cargo test` (81 tests or more); `bash tests/collector_test.sh` as `ubuntu` and with `sudo`; `bash tests/check_vitals_test.sh` |
| S.2 | SA-02 | on the hub, for each of the three files: `machine_id=` equals `cat /etc/machine-id` on that VM; `sudo bash tests/check_vitals.sh /var/server-status/files/*.vitals` (the glob under `sudo sh -c`) says `OK` for each |
| S.3 | SA-03 | on the hub: copy `sillyserver2.vitals` to `fake-disk.vitals` with `root_pct=93`; `stix status` shows `DISK  fake-disk  root disk 93% full`; set it to 89 (copy again); DISK is gone; remove the file |
| S.4 | SA-04 | on `silly_server2`: `sudo timedatectl set-ntp false; sudo date -s '+10 min'`, deliver; `stix status` shows `CLOCK  sillyserver2  clock N min ahead of the hub's` with N from 9 to 11; then `sudo timedatectl set-ntp true`, wait until `timedatectl` says synchronized (or `sudo date -s '-10 min'`), deliver; CLOCK resolves |
| S.5 | SA-05 | on the hub: copy `sillyserver2.vitals` to `fake-dup.vitals` with `machine_id=` set to 32 `a`s; `stix status`; again with 32 `b`s; `stix status` (no DUPLICATE); again with 32 `a`s; `stix status` shows `DUPLICATE  fake-dup  two machines report as fake-dup (machine ids aaaaaaaa…, bbbbbbbb…)`; remove the file and run `stix status` once more |
| S.6 | SA-06 | on the hub: `sudo stix hub forget sillyhub` (refused, rc 1) and `sudo stix hub forget ../x` (refused); `sudo stix hub forget sillyserver2`: rc 0, the file is gone, `grep -c node-sillyserver2 /etc/stix/authorized_keys/vitals` is 0; `stix status` no longer lists it; a delivery on `silly_server2` fails with one line containing `Permission denied (publickey)`; then `sudo stix setup node --hub 10.77.0.1 --fingerprint <hub fp> --no-ssh` on `silly_server2` and the printed `add-key` on the hub: its delivery works and `stix status` lists it again |

Write `<YYYY-MM-DD>_small_additions_<commit>/REPORT.md`. List anything left on the machines (no fake files should remain; `silly_server2`'s clock back in sync).

## Release regression and misuse

Run only when asked. Reset all four VMs from the clean backups (`silly-restore`, then put
back claude-vm's key through elever; retry SSH for up to a minute after "started"). Build
the target commit from git with `scripts/install-from-git.sh` on all four.

**Part 1 · Regression.** Run, in order and without the 24-hour soak, the sections above:
Phase 1 (collector), Phase 3 (setup from git), App health, Phase 4, the Security fix
retest Part B, Phase 5 (Dashboard) and Small additions. Steps that were written for a
specific earlier commit use the target commit instead. Report one results table per
section; a section that passes entirely needs only its table and the evidence for any
step whose output differs from its last report.

**Part 2 · Misuse and robustness.** MU-01 to MU-26 in `docs/test-plan.md`. They describe
goals, not commands: choose the commands, and quote every one with its full output and
exit code. Rules for this part:

- Look for crashes everywhere: `echo rc=$?` after every command, and search all output for
  `panicked` and `rc=101`.
- Put every machine right after each test (the documented fix, or a restore) and say how.
- MU-09: check `/tmp/pwned` on the node afterwards; it must not exist.
- MU-12: never copy `/etc/shadow` content into the report; say only whether any of it
  appeared on screen.
- MU-19, MU-20 and MU-24 change the hub's folder and the client's log: put them back
  straight after (rmdir, chmod 640, `mv` back, restore the log from a copy taken first).
- MU-17 and MU-18 change the hub's disk and the client's clock: undo them straight after,
  and check NTP is synchronized again.
- A failure here is a finding, not a reason to stop: record it with its evidence and go on.

Write `<YYYY-MM-DD>_release_regression_<commit>/REPORT.md`: Part 1 tables, then Part 2
with one row per MU test and a findings list ordered by how much each would hurt a real
user.

## Additions after 0.1.4

Run only when asked, on the state phase 3 leaves: `silly_hub` is the hub, `silly_server1` and `silly_server2` are nodes, `silly_client` is a client. Rebuild those four and `silly_2610` from the target commit with `scripts/install-from-git.sh`, and note which version `silly_2610` had. `silly_2610` must be a node of `silly_hub`; after a reset of the hub, join it again as in 3.8.

Use `st` and `plog` from phase 4 on `silly_client`, and on every node and the hub `deliver() { sudo /usr/lib/stix/collect_vitals.sh; echo "rc=$?"; }`. Start with `st` printing `no problems`; note its server count. Cron delivers every 10 minutes too, without the stand-ins below, so run `st` straight after a delivery. If `deliver` ends at once and the file is unchanged, a cron run was busy: run it again.

For the dashboard, use `start`, `k` and `show` from phase 5. The mark in front of a kind says how bad it is, `✖` serious (red) or `!` a warning (yellow), so the screen as text is enough.

#### D.1 · AD-01 · An expected server without a file (`silly_client`)

```bash
cp -p ~/.config/stix/config ~/stix-config.bak-stixtest
printf '# stixtest\nexpect=ghost1\nexpect=sillyserver1\n' >> ~/.config/stix/config
st
```

Pass when the only problem is `MISSING  ghost1  no file on the hub`, `rc=1`, the last line is `1 problem` with the same server count as before, and nothing is said about `sillyserver1`. On the dashboard (`start 150 42`) the line is `! MISSING`, and the count in the title of the Servers pane is the same as before.

After the last server with a file, the Servers pane has a row for `ghost1`: the name and `! no file on the hub`, then `Address      —`, `Up           —         Login  —` and `Upgraded     —`. Select it with `k Tab` and `k Down` until the `▶` stays on it, then try `k Enter`, `k d` and `k p`, with `show` after each: the dashboard stays, nothing opens, no ping starts, and the bottom line says `! ghost1 has no file on the hub`. `k q` before going on.

#### D.2 · AD-02 · MISSING resolves and comes back

On `silly_hub`: `sudo cp -p /var/server-status/files/sillyserver2.vitals /var/server-status/files/ghost1.vitals`. On `silly_client`: `st; grep -c 'resolved.MISSING.ghost1' ~/.local/state/stix/problems.log`. Then on `silly_hub`: `sudo rm /var/server-status/files/ghost1.vitals`, and on `silly_client`: `st`.

Pass when the first `st` has no MISSING line and one server more, and the count is `1`; the second `st` shows MISSING again with `rc=1`.

#### D.3 · AD-03 · `setup client` again (`silly_client`)

Setup must change the values of `hub=` and `user=` where they stand and nothing else. So the config gets lines around them, and two values to correct:

```bash
C=~/.config/stix/config
printf '# stixtest above\n  hub=10.77.0.250\n\nexpect=ghost1\nuser=someone\n# stixtest below\n  expect=sillyserver1\n' > $C
sed -e 's/10\.77\.0\.250/10.77.0.1/' -e 's/someone/vitals/' $C > /tmp/stixtest-want
```

Run the `stix setup client` command of 3.9 again, then:

```bash
diff /tmp/stixtest-want $C && echo same
cat $C; rm /tmp/stixtest-want
```

Pass when `rc=0`, the output has `kept its comments and expect= lines`, and `diff` prints nothing but `same` follows: both values are corrected in their place, and the comments, the blank line, the indents and the `expect=` lines are as they were.

**Put back:** `mv ~/stix-config.bak-stixtest ~/.config/stix/config; st` (`rc=0`).

#### D.4 · AD-04 · A tool that never answers (`silly_server1`)

The VM has no `zpool`; the stand-in is found first in `PATH`, for these runs only.

```bash
T=$(mktemp -d); chmod 755 "$T"
printf '#!/bin/sh\necho x >> %s/calls\nexec sleep 600\n' "$T" > "$T/zpool"; chmod 755 "$T/zpool"
with() { sudo rm -f "$T/calls"; sudo env PATH="$T:$PATH" /usr/lib/stix/collect_vitals.sh; echo "rc=$?"; echo "calls: $(cat "$T/calls" 2>/dev/null | wc -l)"; }
deliver
```

On `silly_hub`, `sudo cat /var/server-status/files/sillyserver1.vitals` (before). On `silly_server1`: `time with`. On `silly_hub`, print the file again and run `sudo bash tests/check_vitals.sh` on it. On `silly_client`: `st`, and the dashboard. Then on `silly_server1`: `deliver`, and on `silly_client`: `st`.

Pass when `with` gives `rc=0`, `calls: 1` and `real` under 60 s; the file has `probes_hung=zpool` and `zfs=unknown`, `OK`, and its other readings are as before (times, load, memory and history move on); `st` shows `CHECK  sillyserver1  zpool did not answer in 20 s`, no ZFS line, `rc=1`, and the dashboard has `! CHECK`. After the plain `deliver`, `zfs=not_present`, no `probes_hung`, and `st` is `rc=0`.

#### D.5 · AD-05 · A tool still stuck from an earlier run (`silly_server1`)

A tool that ran out of time is killed, and the next run asks again. Only one that can't be killed (stuck in the kernel) is noted and left alone. A stand-in can always be killed, so this step writes the note itself, for a harmless process:

```bash
sleep 3600 & P=$!
echo "$(cat /proc/sys/kernel/random/boot_id) $P $(awk '{ print $22 }' /proc/$P/stat) " | sudo tee /var/lib/stix/stuck.zpool
time with            # then look at the file on silly_hub
kill $P; wait $P 2>/dev/null
printf '#!/bin/sh\necho x >> %s/calls\necho "all pools are healthy"\n' "$T" > "$T/zpool"
with                 # then look at the file on silly_hub
sudo ls /var/lib/stix
```

Pass when the first `with` gives `calls: 0` and doesn't take the 20 seconds, with `probes_hung=zpool` and `zfs=unknown` in the file; the second gives `calls: 1`, `zfs=healthy` (the stand-in's answer) and no `probes_hung`; and `stuck.zpool` is gone.

**Put back:** `sudo rm -rf "$T"; sudo rm -f /var/lib/stix/stuck.zpool; deliver`; the file has `zfs=not_present` again.

#### D.6 · AD-06 · Quick tools are never called hung (`silly_server1`)

It has one core. This takes several minutes.

```bash
cd ~/vitalstatistix
bash tests/probe_loop.sh 20000
bash -c 'while :; do :; done' & B=$!
bash tests/probe_loop.sh 20000
kill $B
```

Pass when both last lines start `20000 calls: hung 0, wrong 0`. Record the `slow` and `longest` figures; beside the busy loop a slow call is not a failure.

#### D.7 · AD-07 · A `/home` disk fills up (`silly_server2`)

The disk is a file, mounted over `/home`. Your key is copied first, or no new login would work while it is mounted. Run each block in one session. `/etc/fstab` stays as it is, so a restart undoes the mount.

```bash
cd /; I=/var/tmp/stixtest-home.img; M=$(mktemp -d)
truncate -s 256M $I && mkfs.ext4 -q -m 0 $I
sudo mount -o loop $I "$M" && (cd /home && sudo cp -a --parents ubuntu/.ssh "$M") && sudo umount "$M"; rmdir "$M"
sudo mount -o loop $I /home
deliver; df -P /home
```

On `silly_hub`: `sudo grep '^home_pct=' /var/server-status/files/sillyserver2.vitals`. On `silly_client`: `st`. Then on `silly_server2`: `sudo fallocate -l 210M /home/stixtest-fill; deliver; df -P /home`; the same two checks, and `plog` and the dashboard. Then `sudo rm /home/stixtest-fill; deliver`, and `st; plog`.

Pass when `home_pct` equals the `Use%` of `/home` each time; the first `st` is `rc=0`; the second shows `DISK  sillyserver2  home disk N% full` with that figure (90 or more), `rc=1`, the dashboard has `✖ DISK`, and the log line has `home` between the server and the text; the third is `rc=0` with one `resolved` DISK line.

**Put back:** `cd /; sudo umount /home && rm /var/tmp/stixtest-home.img; ls /home/ubuntu; deliver`. The old contents are there again and the file has no `home_pct` line.

#### D.8 · AD-08 · No `/home` disk (`silly_server1`)

`deliver`, then on `silly_hub`: `sudo grep -c '^home_pct=' /var/server-status/files/sillyserver1.vitals`. On `silly_client`: `st`. Pass when the count is `0` and there is no DISK line.

#### D.9 · AD-09 · Wrong passwords (`silly_hub`, from `silly_client`)

The hub takes no passwords, so allow them for this test. The exemption keeps sshd from shutting `silly_client` out for a while after the failures. On `silly_hub`:

```bash
printf 'PasswordAuthentication yes\nPerSourcePenaltyExemptList 10.77.0.4\n' | sudo tee /etc/ssh/sshd_config.d/00-stixtest.conf
sudo sshd -t && sudo systemctl reload ssh
n() { deliver; sudo grep '^failed_logins=' /var/server-status/files/sillyhub.vitals; }
n
```

On `silly_client`:

```bash
A=$(mktemp); printf '#!/bin/sh\necho not-the-password\n' > "$A"; chmod 700 "$A"
wrong() { SSH_ASKPASS="$A" SSH_ASKPASS_REQUIRE=force ssh -o PubkeyAuthentication=no -o PreferredAuthentications=password -o StrictHostKeyChecking=accept-new -o NumberOfPasswordPrompts="$1" ubuntu@10.77.0.1 true; echo "rc=$?"; }
wrong 3; wrong 1; wrong 1; rm "$A"
```

Then `n` on `silly_hub`, and `st` on `silly_client`.

Pass when every `wrong` is refused (`rc=255`), the second `failed_logins` is 5 more than the first, and `st` shows `LOGINS  sillyhub  N failed SSH logins in the last hour` with that figure. The count covers the last 60 minutes, so do both `n` within a few minutes; if the difference is off, look for other failures in `journalctl -u ssh --since -1h` and report them.

**Put back**, on `silly_hub`, before D.10: `sudo rm /etc/ssh/sshd_config.d/00-stixtest.conf; sudo sshd -t && sudo systemctl reload ssh`.

#### D.10 · AD-10 · Attempts with only a key (`silly_hub`, from `silly_client`)

`n` on `silly_hub`; then on `silly_client`:

```bash
D=$(mktemp -d); ssh-keygen -q -t ed25519 -N '' -f "$D/key"
for i in 1 2 3; do ssh -i "$D/key" -o IdentitiesOnly=yes -o IdentityAgent=none -o BatchMode=yes ubuntu@10.77.0.1 true; echo "rc=$?"; done
rm -r "$D"
```

Then `n` again. Pass when all three are `Permission denied` with `rc=255`, and `failed_logins` is 3 more. If the hub shuts `silly_client` out in between, say so and wait before the next step.

LOGINS stays until the failures are an hour old. That is expected; list it in the report.

#### D.11 · AD-11 · Last login without `last` (`silly_2610`)

Run it in one session: another login as `ubuntu` in between changes the answer. If the account `syncstix` is already there, skip this step and say so.

```bash
command -v last || echo "no last"; id syncstix
deliver
sudo useradd -m -s /bin/sh syncstix
D=$(mktemp -d); ssh-keygen -q -t ed25519 -N '' -f "$D/key"
sudo install -d -o syncstix -g syncstix -m 700 /home/syncstix/.ssh
sudo install -o syncstix -g syncstix -m 600 "$D/key.pub" /home/syncstix/.ssh/authorized_keys
ssh -i "$D/key" -o IdentitiesOnly=yes -o IdentityAgent=none -o BatchMode=yes -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null syncstix@127.0.0.1 id -un
journalctl -r -t systemd-logind -n 20 -o short-iso | grep 'New session'
deliver
```

After each `deliver`, on `silly_hub` through a session of its own: `sudo grep '^last_login=' /var/server-status/files/silly2610.vitals`.

Pass when there is no `last`; the `ssh` prints `syncstix` and the journal shows its session as the newest; and `last_login` is both times `ubuntu` with the time of your own login in UTC.

**Put back:** `sudo loginctl terminate-user syncstix; sudo userdel -r syncstix; rm -r "$D"; deliver`.

#### D.12 · AD-12 · A config line setup doesn't know (`silly_client`)

The config must be the two lines `hub=` and `user=`, as D.3 left it.

```bash
C=~/.config/stix/config
cp -p $C ~/stix-config.bak-stixtest; cat $C
echo 'Expect=web01' >> $C; cp $C /tmp/stixtest-before
stix setup client --hub 10.77.0.1; echo "rc=$?"
cmp /tmp/stixtest-before $C && echo same
st
```

Pass when setup asks nothing and prints only `stix: nothing was changed: /home/ubuntu/.config/stix/config: line 3: unexpected line in config: "Expect=web01"` with `rc=1`, then `same`; and `st` prints `stix: could not check: ` with the same path, line and text, `rc=3`.

**Put back:** `mv ~/stix-config.bak-stixtest ~/.config/stix/config; rm /tmp/stixtest-before; st` (`rc=0`, or `rc=1` with only the LOGINS line of D.9 and D.10).

#### D.13 · AD-13 · The splash (`silly_client`)

The dashboard notes that you have seen the splash in a file that goes when you log out. Removing it stands for a new login. Run each block in one session.

```bash
M=$XDG_RUNTIME_DIR/stix-splash-shown; echo "$M"
rm -f "$M"; start 150 42 1; show; ls -l "$M"
sleep 4; show; k q
start 150 42 1; show; k q
```

Pass when the first `show` has `V I T A L S T A T I S T I X`, `Exception-only server monitor`, a line with `settings`, `saved copies` and `asking the hub`, each with `✓` or `●`, and the version; the second is the dashboard; and the third is the dashboard too, without a splash (`Hub`, `Problems` and `Servers` panes, perhaps still `● checking`).

Then a key that would do something on the dashboard:

```bash
rm -f "$M"; start 150 42 1; k l; show; k l; show; k Escape; k q
```

Pass when the first `show` is the dashboard, not the log: `l` only skipped the splash. The second is the log.

#### D.14 · AD-14 · Ctrl-C (`silly_client`)

Here stix runs under a shell, so that its exit status shows:

```bash
sh_start() { tmux kill-session -t stix 2>/dev/null; tmux new-session -d -s stix -x "$1" -y "$2"; sleep 1; tmux send-keys -t stix 'clear; stix; echo "rc=$?"' Enter; sleep "${3:-5}"; }
bye() { k C-c; tmux send-keys -t stix 'echo shell-works' Enter; sleep 1; show; }
L=~/.local/state/stix/problems.log; md5sum "$L"
sh_start 150 42; bye                                      # dashboard
sh_start 150 42; k Tab; k Enter; show; bye                # a server's page
sh_start 150 42; k l; show; bye                           # the log
sh_start 150 42; k l; k c; show; bye                      # the question
sh_start 150 42; k F1; show; bye                          # help
sh_start 150 42; k F1; k a; show; bye                     # About
sh_start 150 42; k Tab; k p; show; bye                    # ping
rm -f "$XDG_RUNTIME_DIR/stix-splash-shown"; sh_start 150 42 1; show; bye   # the splash
sh_start 119 36; show; bye                                # too small
md5sum "$L"; tmux kill-session -t stix
```

Pass when each `show` before a `bye` has the page named beside it, and each `bye` shows `rc=0`, then the command and `shell-works` on the plain shell screen, with nothing of the dashboard left. Both checksums match, unless a check found or resolved a problem in between; then compare the lines.

#### D.15 · AD-15 · Serious problems first

MISSING comes before DISK by kind, so this shows that ✖ goes before `!`. Both must be new to the same check. On `silly_hub`, after a fresh `deliver` on `silly_server2`:

```bash
D=/var/server-status/files
sudo cp -p $D/sillyserver2.vitals $D/fake-disk.vitals
sudo sed -i 's/^root_pct=.*/root_pct=93/' $D/fake-disk.vitals
sudo touch -r $D/sillyserver2.vitals $D/fake-disk.vitals
```

On `silly_client`:

```bash
cp -p ~/.config/stix/config ~/stix-config.bak-stixtest
echo 'expect=ghost1' >> ~/.config/stix/config
st; tail -n 2 ~/.local/state/stix/problems.log
start 150 42; show; k q
```

Pass when `st` has `DISK  fake-disk  root disk 93% full` above `MISSING  ghost1  no file on the hub`, `rc=1`; the two new log lines are MISSING, then DISK; and the dashboard has `✖ DISK` above `! MISSING`, with `✖ 1 ! 1` after `Servers` in the top line. A LOGINS line left by D.9 and D.10 comes after both and adds one to the `!`. A mail from cron is the output of `stix status`, so it has the same order.

**Put back:** on `silly_hub`, `sudo rm /var/server-status/files/fake-disk.vitals`; on `silly_client`, `mv ~/stix-config.bak-stixtest ~/.config/stix/config; st`: neither problem is left.

#### D.16 · AD-16 · A signal ends the dashboard (`silly_client`)

The hub gets an address that never answers, so that a check is still running, with its `sftp`, when the signal comes. This and the next three steps use the same functions; run them in one session.

```bash
cp -p ~/.config/stix/config ~/stix-config.bak-stixtest
sed -i 's/^hub=.*/hub=192.0.2.1/' ~/.config/stix/config
M=$XDG_RUNTIME_DIR/stix-splash-shown; touch "$M"
shell() { tmux kill-session -t stix 2>/dev/null; tmux new-session -d -s stix -x 150 -y 42; sleep 1; }
type() { tmux send-keys -t stix "$1" Enter; sleep "${2:-1}"; }
copies() { echo "copies: $(pgrep -c -f '^(/usr/bin/)?(sftp|ssh) .*192\.0\.2\.1')"; }
after() { sleep 1; type 'echo "rc=$?"'; show; tmux display -p -t stix 'own screen: #{alternate_on}, cursor: #{cursor_flag}'; copies; }
for s in TERM HUP INT QUIT; do
  echo "== $s"; shell; type 'clear; stix' 3; copies; kill -$s $(pgrep -x stix); after
done
echo "== splash"; rm -f "$M"; shell; type 'clear; stix' 1; show; kill -TERM $(pgrep -x stix); after
```

Pass when `copies` is not 0 before each signal and 0 after it; each `show` after a signal is the plain shell with the typed `echo` and `rc=143`, `129`, `130`, `131` and for the splash `143`; and the last line is `own screen: 0, cursor: 1`. The shell may add a line of its own, such as `Terminated` or `Quit (core dumped)`.

#### D.17 · AD-17 · Two signals close together (`silly_client`)

A closing terminal can send two. Only one that comes more than a second after the first counts as a second.

```bash
shell; type 'clear; stix' 3; P=$(pgrep -x stix)
kill -HUP $P; sleep 0.1; kill -TERM $P; after
```

Pass when it ends as in D.16, with `rc=129`. If the second `kill` says `No such process`, stix had ended already: try once more and say so.

#### D.18 · AD-18 · A stix that is stuck (`silly_client`)

The goal is a stix that can't end by itself because its terminal takes no more output. Here `script` stands between stix and tmux: once it is stopped, and stix has drawn enough for the changing window size, stix waits for it.

```bash
cat > /tmp/stixtest-stuck.sh <<'EOF'
stty -g > /tmp/stixtest-before
stix; echo $? > /tmp/stixtest-code
stty -g > /tmp/stixtest-after
EOF
stuck() {
  rm -f /tmp/stixtest-code /tmp/stixtest-after
  shell; type 'clear; script -qfc "bash /tmp/stixtest-stuck.sh" /dev/null' 3
  P=$(pgrep -x stix); TTY=$(readlink /proc/$P/fd/0); SCRIPT=$(pgrep -x script); kill -STOP $SCRIPT
  python3 - "$TTY" <<'EOF'
import fcntl, os, struct, sys, termios, time
tty = os.open(sys.argv[1], os.O_RDWR | os.O_NOCTTY)
for i in range(200):
    fcntl.ioctl(tty, termios.TIOCSWINSZ, struct.pack('4H', 36 + i % 6, 130 + i % 20, 0, 0))
    time.sleep(0.02)
EOF
}
ended() { while kill -0 $P 2>/dev/null; do sleep 0.05; done; echo "ended after $(( ($(date +%s%N) - T0) / 1000000 )) ms"
  copies; kill -CONT $SCRIPT; sleep 1; cat /tmp/stixtest-code; cmp /tmp/stixtest-before /tmp/stixtest-after && echo same; }
echo "== one"; stuck; T0=$(date +%s%N); kill -TERM $P; ended
echo "== two"; stuck; T0=$(date +%s%N); kill -TERM $P; sleep 1.5; kill -0 $P && echo "still there"; kill -HUP $P; ended
rm /tmp/stixtest-*
```

Pass when both say `copies: 0` and `same`; the first ends after about 5500 ms with `143`; the second is `still there` and ends within a second of the HUP (about 2100 ms in all) with `129`. The window may still show the old picture without a cursor: a known limit, which `reset` puts right. A stix that ends within a second of the first TERM wasn't stuck, and the step says nothing: report it as SKIP.

#### D.19 · AD-19 · An ignored HUP stays ignored (`silly_client`)

`nohup` starts a program with HUP ignored, but it also takes the terminal's input away, and the dashboard then refuses to start. So the shell ignores HUP here instead.

```bash
shell; type "trap '' HUP; clear; stix" 3; P=$(pgrep -x stix)
kill -HUP $P; sleep 7; kill -0 $P && echo "still there"; show
kill -TERM $P; after
```

Pass when stix is `still there` 7 seconds after HUP, with the dashboard on the screen, and TERM ends it as in D.16 with `rc=143`.

**Put back:** `tmux kill-session -t stix; mv ~/stix-config.bak-stixtest ~/.config/stix/config; st`.

#### D.20 · AD-20 · A signal during `stix status` (`silly_client`)

This uses `shell`, `type`, `copies` and `after` from D.16; define them again in a new session. stix runs in tmux here too, because a shell script starts its background jobs with INT and QUIT ignored.

```bash
sums() { md5sum ~/.local/state/stix/problems.log ~/.cache/stix/*.vitals; }
left() { echo "folders: $(ls -A ~/.cache/stix | grep -c '^\.incoming')"; }
cp -p ~/.config/stix/config ~/stix-config.bak-stixtest
st; sums > /tmp/stixtest-sums
sed -i 's/^hub=.*/hub=192.0.2.1/' ~/.config/stix/config
for s in TERM HUP INT QUIT; do
  echo "== $s"; shell; type 'clear; stix status' 2; copies; kill -$s $(pgrep -x stix); after
done
echo "== Ctrl-C"; shell; type 'clear; stix status' 2; copies; tmux send-keys -t stix C-c; after
sums | diff /tmp/stixtest-sums - && echo same; left
mv ~/stix-config.bak-stixtest ~/.config/stix/config
st; left
tmux kill-session -t stix; rm /tmp/stixtest-sums
```

Pass when `copies` is not 0 before each signal and 0 after it; each `show` has no line from stix, only the shell's own (such as `Terminated` or `^C`) and `rc=143`, `129`, `130`, `131` and for Ctrl-C `130`; then `same`; and the last `st` prints what the first did, at once, with the same `rc`, and `folders: 0` after it. An `.incoming` folder may be there before that `st`: the next check removes it.

Write `<YYYY-MM-DD>_additions_after_014_<commit>/REPORT.md`. List anything left on the machines: no file `ghost1.vitals` or `fake-disk.vitals`, no `*stixtest*` file and no `syncstix` account should remain, and `silly_2610` keeps the new build.

## Report

Write one Markdown file per run, `<YYYY-MM-DD>_phase<N>_<commit>/REPORT.md`, with any captures or logs beside it. The folder goes under `Vitalstatistix/` in the `odofad/test-evidence` repo, never into this repo. Use this layout:

```markdown
# Phase 1 test of <commit> on silly_hub + silly_server1 (resolute) — <date>

Tested <start>–<end> SAST (UTC+2). Report only; no code changed.

## Commit
- silly_hub: <hash> "<subject>", <lsb_release -ds>, kernel <uname -r>
- silly_server1: ...
- Clean backups restored and checked: <yes, time>

## Results
| ID | Test | silly_hub | silly_server1 |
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
<users, folders, files, keys, config changes still in place on each VM; the next run restores the clean backups>
```

Mark a test **PASS**, **FAIL**, **SKIP** (with the reason, e.g. "no ZFS on this machine") or **PENDING** (phase 3's soak, until it ends). The phase gate passes only when every test is PASS on both machines; SKIP counts as not passed unless the test plan marks the test optional.
