# Test Bot Instructions

> **⚠ HOLD: the four 26.04 VMs are never restored, and their disks are never filled.**
>
> `{HUB}`, `{SERVER1}`, `{SERVER2}` and `{CLIENT}` hold another project's data. Never restore one of them without the owner's explicit yes for that run: no restore, no snapshot revert, no copying a disk image back and no reinstall. No step fills one of their disks or mounts over `/home`.
>
> **Repairs** go through a restricted route to the VM host, described in the owner's note on the test machine (`~/STIX_TESTBED.md` says where). It lists the testbed VMs, shows their state and the host's log of them, reboots, power-cycles and starts them, and restores the four 26.04 VMs from their clean images. **Always type the full command word before a VM's name:** a bare VM name, or `all`, given as the command restores too. The log (`console`) is not the guest's screen. A reboot or power cycle helps a VM that hangs, not one whose sshd or mount settings are broken: that takes a restore, so the owner's yes. `{INTERIM}` has no clean image: it can be power-cycled, never restored.
>
> **On the four:** upgrade stix in place on the VMs as they are ("Before every run"), run the steps, and put the installed stable version back afterwards ("After every run").
>
> **On `{INTERIM}` only**, which holds none of that data: stix may be removed completely and set up afresh, and the destructive steps may run ("Destructive steps on `{INTERIM}`"). It has no backup.
>
> The first setup of a hub and of a server on a clean 26.04 machine, and phase 2 there, are reported as **not run, accepted by the designer, needs a VM that holds nothing else** (`docs/test-plan.md`, "Named exception").

Step-by-step instructions for the test bot that runs the machine tests in `docs/test-plan.md`. Follow them in order, record exact output, and write one report per run.

## The placeholders

The testbed's VM names, host names, addresses and the build machine's key are not in this repository. `{HUB}`, `{HUB_HOST}`, `{HUB_IP}`, `{HUB_WG}`, `{BUILD_KEY}` and the like stand for them, here and in the other documents. The values are in `~/STIX_TESTBED.md` on the test machine. **Fill them in before you paste any command**, with the script in that note:

```bash
sed -n '/^```sed/,/^```/{//!p}' ~/STIX_TESTBED.md > /tmp/stix_testbed.sed
sed -f /tmp/stix_testbed.sed docs/test-bot.md > ~/test-bot.filled.md
```

Follow the filled copy, and keep it out of the repository. In reports write the placeholders, not the values.

## Rules

1. **Report only.** Do not change code, docs or scripts, and do not commit or push to this repo. If a test fails, record it and carry on; do not fix anything. After the run, each failed step becomes one Forgejo issue labelled `test-failure` (`CONTRIBUTING.md`).
2. **Never retry a failure until it passes.** Run a failed step a second time only to confirm it; report both results.
3. **Exact text.** Quote command output exactly, in code blocks. Shorten only long, repetitive output, and say where.
4. **One phase per run** unless told otherwise. Run only the phase you were asked for.
5. **Leave machines usable.** Back up any file you change (`<file>.bak-stixtest`), restore it in the clean-up step, and list everything you left behind in the report.
6. **apt runs with `NEEDRESTART_MODE=l`** (`sudo NEEDRESTART_MODE=l apt-get ...`), so needrestart only lists services and never restarts them or prompts. Use it for every `apt-get` call, including any not written out here.
7. **No secrets in reports or fixtures.** Never paste private keys, passwords, or full `sudo_recent` values. Redact fixtures as described in step 1.16.
8. **Stop and report** if a step would wipe data, touch a disk, change `sshd` on a machine not named as the hub ("Destructive steps on `{INTERIM}`" says what may be done there), or needs a password you were not given.
9. **Test bots have no shell on the VM host and no screen of a VM;** the repair route (the box at the top) is all they have there. The host is in production: never change its setup. Touch only the testbed's VMs (`~/STIX_TESTBED.md` names them). Power-cycle a VM only when it hangs or won't shut down, and say why in the report.

## Testbed

The tests run on the VM testbed described in `docs/test-plan.md` (Machines). You work from the build machine, which reaches the VMs by their NAT addresses:

```bash
K={BUILD_KEY}
ssh -i $K ubuntu@{HUB_IP}   # {HUB}      (WireGuard {HUB_WG})
ssh -i $K ubuntu@{SERVER1_IP}   # {SERVER1}  ({SERVER1_WG})
ssh -i $K ubuntu@{SERVER2_IP}   # {SERVER2}  ({SERVER2_WG})
ssh -i $K ubuntu@{CLIENT_IP}   # {CLIENT}   ({CLIENT_WG})
```

The `ubuntu` user has passwordless sudo on every VM.

A fifth VM, `{INTERIM}` (Ubuntu 26.10, WireGuard {INTERIM_WG}), is used only by the steps that name it, as a node, a desktop or a client; it is a hub only as the throwaway hub of "Destructive steps on `{INTERIM}`". Reach it with the same key:

```bash
ssh -i {BUILD_KEY} ubuntu@{INTERIM_IP}   # {INTERIM}
```

It doesn't start by itself with its host. It holds none of the other project's data and has no clean backup: put back everything you change on it. It has no graphical login, no real SMART, no GPU and no separate `/home`.

**Packages of stix.** Most phases build stix from git. A test of the package installs it from the experimental component of the owner's archive, added beside the stable one in the VM's package sources. The README says how to add the archive with its key and the stable component; for the experimental one, ask. Take it out again when the round ends ("After every run"). Then:

```bash
sudo NEEDRESTART_MODE=l apt-get update -qq; apt-cache policy stix      # which version, from which component
sudo NEEDRESTART_MODE=l apt-get install -y stix; stix --version
```

Install only `stix` from there, no general upgrade. If `apt-cache policy` doesn't offer the version under test from the experimental component, stop and report.

## Before every run

**1. Do not reset the VMs** (the box at the top). A round upgrades stix in place on the VMs as they are, so an earlier round's settings and history are still there: note anything a result may owe to them.

**2. Note what each VM the run uses has, before changing it (on the VM).**

```bash
dpkg-query -W -f='${db:Status-Abbrev} ${Version}\n' stix; stix --version
sudo NEEDRESTART_MODE=l apt-get update -qq; apt-cache madison stix
[ -f /etc/default/stix ] && sudo cp -an /etc/default/stix ~/stix-default.before-round
[ -f ~/.config/stix/config ] && cp -an ~/.config/stix/config ~/stix-config.before-round
```

Write the version in the report. If the installed package version isn't in the `madison` list, it couldn't be put back: ask the owner before upgrading. If a `before-round` file is there already, an earlier round didn't finish: ask before going on.

Then upgrade in place. A round that tests the package installs it over what is there ("Testbed"). A round that builds from git can't build over the package (`install-from-git.sh` refuses): first `sudo NEEDRESTART_MODE=l apt-get remove -y stix`, which keeps the settings. Never `purge`, never `autoremove`.

**3. Check the network (on the build machine).**

```bash
for i in 10 11 12 13; do ssh -i $K ubuntu@{NAT_NET}.$i hostname -s; done
ssh -i $K ubuntu@{HUB_IP} 'for i in 2 3 4; do ping -c2 -W2 {WG_NET}.$i; done'
```

Every ping must answer. If one does not, run `sudo systemctl restart wg-quick@wg0` on that VM once, then report if it still fails.

**4. Prepare each VM the run uses (on the VM).**

```bash
lsb_release -ds; uname -r; hostname -s; date -Is
sudo NEEDRESTART_MODE=l apt-get update -qq && sudo NEEDRESTART_MODE=l apt-get install -y git shellcheck
[ -d ~/vitalstatistix ] || git clone https://github.com/odofad/Vitalstatistix.git ~/vitalstatistix
cd ~/vitalstatistix && git fetch -q && git checkout -q dev && git pull -q --ff-only
git log -1 --format='%h %s'
```

`{CLIENT}` already has a clone at `/home/ubuntu/Vitalstatistix`; use the fresh `~/vitalstatistix` clone so all VMs match. Record the commit hash; every result in the report refers to it. If the VMs end up on different commits, stop and report.

Then, on each VM, set these for the rest of the run:

```bash
cd ~/vitalstatistix
H=$(hostname -s)
F=/var/server-status/files/$H.vitals
run() { sudo bash scripts/collect_vitals.sh; echo "rc=$?"; }
```

## After every run

Put the installed stable version back on every VM the run used, in this order.

1. Put the client's config back (`cp -a ~/stix-config.before-round ~/.config/stix/config`): 0.1.5 and older don't start with a `desktop_user=` or `expect_desktop=` line. A node that the run made a desktop is made a node again first ("After DK-22"): they don't know that role.
2. Where the VM had the package, with `V` the version noted before the run:

   ```bash
   sudo NEEDRESTART_MODE=l apt-get update -qq
   sudo NEEDRESTART_MODE=l apt-get install -y --allow-downgrades -o Dpkg::Options::=--force-confold stix=V; stix --version
   ```

3. Put back `/etc/default/stix` where the run changed it (`sudo cp -a ~/stix-default.before-round /etc/default/stix`), take out the experimental component that the run added, run the collector once (`sudo /usr/lib/stix/collect_vitals.sh; echo "rc=$?"`, expect only `rc=0`) and `stix status` on the client. Then remove the two `before-round` files.

Where the VM had a git build, build the noted commit again. Where it had no stix at all, leave what the run installed, say so in the report and ask the owner. After P6-01 the release it checked is the installed stable version: leave it.

**What this leaves.** The program, collector and cron line of the old version. It is not a clean machine: a downgrade removes no data, so the settings, keys, `/var/lib/stix`, the problem log and the hub's files stay, and so does what the newer version added, such as the `vitals-desktops` account, its folder and its part of `stix.conf` on the hub. Say so in the report.

## Destructive steps on `{INTERIM}`

The only VM on which these may run. It has no backup, so each step says how to undo it, and nothing here restores, reverts or reinstalls a VM. Run them in this order:

1. **The normal 26.10 steps first:** every step that names `{INTERIM}`, with AD-07 (D.7) after the others.
2. **Then the first-time setups.**
3. **Then a throwaway hub,** and on it, last of all, the full disk.

**No way back but what a step brings.** `{INTERIM}` can't be restored, and a power cycle doesn't mend broken sshd, network or mount settings. So no step there changes sshd, the network or mounts over the system's folders, except the existing ones, each with a timed undo set first: DK-22, AD-07, the full disk, and 3.5 on the throwaway hub. None of them runs unless its timer shows `active`.

**Safety net.** AD-07 and the full disk run on `{INTERIM}` only. Each sets a timer that undoes the risky part by itself ten minutes later, before that part starts, from a root session that stays open. If the timer can't be set, don't run the step: report it as **not run, accepted by the designer, the safety net couldn't be set**.

Check that `hostname -s` says `{INTERIM_HOST}` before you paste anything below. Then save what it has (`V` is the version noted "Before every run"):

```bash
sudo cp -an /etc/stix /root/stix-etc.before-destructive
sudo cp -an /etc/default/stix /root/stix-default.before-destructive
cp -an ~/.config/stix ~/stix-client.before-destructive      # where it is there
```

**Remove stix completely** (`{INTERIM}` only):

```bash
sudo NEEDRESTART_MODE=l apt-get purge -y stix
sudo rm -rf /usr/bin/stix /usr/lib/stix /etc/cron.d/stix /etc/default/stix /var/lib/stix /etc/stix
rm -rf ~/.config/stix ~/.cache/stix ~/.local/state/stix
```

Then on `{HUB}`: `sudo stix hub forget {INTERIM_HOST} --server` (or `--desktop`, whichever it was). Where it has been the throwaway hub, remove that too:

```bash
sudo userdel -r vitals; sudo userdel -r vitals-desktops
sudo rm -f /etc/ssh/sshd_config.d/stix.conf; sudo sshd -t && sudo systemctl reload ssh
sudo rm -rf /var/server-status /var/desktop-status
```

**First-time setups.** Remove stix completely before each, install the version under test ("Testbed"), and report each as run on 26.10:

- Before any setup: with the package, `/etc/default/stix` does not exist (package check 2); with a git build it is 0 bytes (P3-02).
- P3-07 (3.7) and then P3-08 (3.8), on `{INTERIM}` in place of the server named there, `{INTERIM_HOST}` in the names. 3.7 needs `root` there to have a key that the hub's `ubuntu` accepts ("Admin access", phase 3).
- DK-25 (K.23).
- P3-09 (3.9), as `ubuntu`, which needs the same kind of key.

**Throwaway hub.** Remove stix completely, install, then on `{INTERIM}` run 3.3 to 3.6 (P3-03 to P3-06; on 3.5, keep the session open as it says) with `{INTERIM_HOST}` as the hub's name. Watch it from the same VM: `stix setup client --hub OWN --fingerprint <its fp> --no-ssh` (`OWN` is its own testbed address), run the printed `add-key` line there, and run the same `setup client` again. `stix status` lists `{INTERIM_HOST}`. Then run DK-22 (K.20) there too, with `{INTERIM}` in the place of `{HUB}`: its sshd writes the names of its settings in capitals. Report all of it as run on 26.10.

**The full disk (MU-17), last: on `{INTERIM}` only,** on the throwaway hub. Do all of it in one root session (`sudo -i`) and keep it open until the timer is cancelled: a new login may fail while the disk is full. First set the safety net, which removes the fill file ten minutes later, even on a full disk:

```bash
systemd-run --unit=stixtest-unfill --on-active=10min /usr/bin/rm -f /var/tmp/stixtest-fill
systemctl is-active stixtest-unfill.timer      # must say active; if not, don't fill
```

Then leave a little room:

```bash
A=$(df --output=avail -B1 / | tail -n 1); fallocate -l $((A - 300000000)) /var/tmp/stixtest-fill; df -P /
/usr/lib/stix/collect_vitals.sh; echo "rc=$?"; sudo -u ubuntu -H stix status; echo "rc=$?"
```

`df` shows 90 % or more and `stix status` lists `DISK  {INTERIM_HOST}  root disk N% full`. Then fill the rest, into the same file, and run the collector:

```bash
dd if=/dev/zero of=/var/tmp/stixtest-fill bs=1M oflag=append conv=notrunc      # ends "No space left on device"
/usr/lib/stix/collect_vitals.sh; echo "rc=$?"
```

Pass as MU-17 says. **Undo at once, also after a failure:** `rm -f /var/tmp/stixtest-fill; systemctl stop stixtest-unfill.timer; /usr/lib/stix/collect_vitals.sh; echo "rc=$?"; sudo -u ubuntu -H stix status` (`rc=0`, no DISK line). If the timer fired before you had finished, the file is gone: start again from the safety net.

**Put `{INTERIM}` back.** Remove stix completely, the hub part too. Then, where it had the package:

```bash
sudo NEEDRESTART_MODE=l apt-get update -qq && sudo NEEDRESTART_MODE=l apt-get install -y stix=V
sudo rm -rf /etc/stix; sudo cp -a /root/stix-etc.before-destructive /etc/stix
sudo cp -a /root/stix-default.before-destructive /etc/default/stix
[ -d ~/stix-client.before-destructive ] && mkdir -p ~/.config && cp -a ~/stix-client.before-destructive ~/.config/stix
```

On `{HUB}`, `sudo stix hub add-key '<key>' node-{INTERIM_HOST}` (`desktop-{INTERIM_HOST}` if it was a desktop), where `<key>` is what `sudo cut -d' ' -f1,2 /etc/stix/node_key.pub` prints on `{INTERIM}`. Then run the collector there (only `rc=0`), check that `stix status` on `{CLIENT}` lists it, and remove the three saved copies. Where it had a git build, build that commit again; where it had no stix, leave it removed. Either way say in the report what is not as before: packages that came along, and the journal.

## Phase 1 · Collector and file contract

Run every step on `{HUB}` (machine A), then on `{SERVER1}` (machine B). Each VM acts as its own hub in this phase.

**Set up (once per machine):** on a machine that is set up already, cron delivers every 10 minutes between your runs; where one lands in a step, run the step again.

```bash
[ -f /etc/default/stix ] && sudo cp -a /etc/default/stix /etc/default/stix.bak-stixtest
id vitals 2>/dev/null || sudo useradd -r -m -d /var/lib/vitals -s /usr/sbin/nologin vitals
sudo install -d -o root -g vitals -m 750 /var/server-status
sudo install -d -o vitals -g vitals -m 750 /var/server-status/files
printf 'STIX_ROLE=hub\n' | sudo tee /etc/default/stix >/dev/null
sudo rm -f /var/lib/stix/history /var/lib/stix/smart
```

On `{SERVER1}` only, also install the tools that P1-13 needs: `sudo NEEDRESTART_MODE=l apt-get install -y fail2ban smartmontools`.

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
| 1.10 | P1-10 | `sudo truncate -s 0 /etc/default/stix; before=$(sudo md5sum "$F"); run; [ "$before" = "$(sudo md5sum "$F")" ] && echo unchanged` | On a machine without `/etc/stix/node_key`: only `rc=0`, then `unchanged`. With a node key: one line that says `/etc/default/stix names no role`, to put its `STIX_ROLE=` line right or move the file away, and ends `nothing was sent`, `rc=1`, then `unchanged` |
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
| `healthy-resolute.vitals` | a normal `run` on `{HUB}` (note any problems it shows) |
| `healthy-f2b-resolute.vitals` | a normal `run` on `{SERVER1}`, with fail2ban installed |
| `first-run.vitals` | `sudo rm -f /var/lib/stix/history; run`, then copy |
| `failed-unit.vitals` | the file from step 1.14 (copy it before the reset) |
| `unknowns.vitals` | the file from step 1.13 |
| `truncated.vitals` | `/tmp/truncated.vitals` from step 1.15 |
| `zfs-degraded.vitals` | not possible on this testbed; SKIP |

Copy with `sudo cat "$F" > tests/fixtures/<name>.vitals`. The repository is public, so redact each fixture before saving, keeping the format:

- `hostname` → `test-a` ({HUB}) or `test-b` ({SERVER1})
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

> **Historical.** Phase 2 was run by hand at `fb66dd1`, before the security audit moved the key list to `/etc/stix/authorized_keys/vitals` and chrooted the account to `/var/server-status` (data in `files/`, seen as `/files`). Its steps below use the old layout, and the sshd block below is the one of that run. Later runs set the hub up with `sudo stix setup hub` (phase 3), never by hand; it writes two longer blocks, for `vitals` and `vitals-desktops` (`docs/PLAN.md`, Hub).

Run only when asked. `{HUB}` is the hub, `{SERVER1}` the node, `{CLIENT}` the client (as `ubuntu`). Replace `HUB` with `{HUB_WG}`.

This phase needs clean 26.04 machines: its hand-written `stix.conf` and keys would replace those of a set-up hub and node, and no VM may be restored. Report it as **not run, accepted by the designer, needs a VM that holds nothing else**. With such machines: on `{HUB}` run the phase 1 **Set up** block (it creates the `vitals` user and `/var/server-status`).

To copy public keys onto the hub, run these on the build machine once the keys exist (each adds one `restrict` line):

```bash
ssh -i $K ubuntu@{SERVER1_IP} 'sudo cat /etc/stix/node_key.pub' | sed 's/^/restrict /' | ssh -i $K ubuntu@{HUB_IP} 'sudo tee -a /var/lib/vitals/.ssh/authorized_keys >/dev/null'
ssh -i $K ubuntu@{CLIENT_IP} 'cat ~/.config/stix/id_ed25519.pub' | sed 's/^/restrict /' | ssh -i $K ubuntu@{HUB_IP} 'sudo tee -a /var/lib/vitals/.ssh/authorized_keys >/dev/null'
ssh -i $K ubuntu@{HUB_IP} 'sudo cat /var/lib/vitals/.ssh/authorized_keys'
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

For the client, after its first `scp`, compare `ssh-keygen -lF HUB` with the hub fingerprint above. On the hub, append `restrict ` followed by the node's public key line to `/var/lib/vitals/.ssh/authorized_keys`. Do the same for the client key, made on `{CLIENT}` as `ubuntu` with `mkdir -p ~/.config/stix && ssh-keygen -q -t ed25519 -N '' -C "client:$(hostname -s)" -f ~/.config/stix/id_ed25519` (the VM host commands above do both).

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

Run only when asked, with the repo cloned on all four. `{HUB}` is the hub, `{SERVER1}` and `{SERVER2}` are nodes, `{CLIENT}` is the client. Each step says where to run it.

No VM is restored: upgrade in place and, on the four, run 3.1, 3.2, 3.4, 3.5, 3.6, 3.10, 3.11, 3.12, 3.13 and 3.14. The first setups run on `{INTERIM}` ("Destructive steps on `{INTERIM}`"): 3.3 on the throwaway hub, 3.7 to 3.9 there. On a clean 26.04 machine the first setup of a hub (3.3) and of a server (3.7, 3.8), and the "0 bytes" part of 3.2 for them, are **not run, accepted by the designer, needs a VM that holds nothing else**; the run on `{INTERIM}` doesn't replace them, and is reported as run on 26.10. in 3.2 `/etc/default/stix` must then be as it was. `FP` comes from `sudo ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub` on the hub.

**Toolchain (each VM):**

```bash
sudo NEEDRESTART_MODE=l apt-get install -y cargo rustc
```

On `{CLIENT}` also install `rustfmt` and `rust-clippy` (record the exact package names if they differ).

**Admin access for the SSH steps (on the build machine).** `setup node` and `setup client` register their key by logging in to the hub as `ubuntu`. On a real network that is your own admin login; on the testbed, give `root` on `{SERVER1}` and `ubuntu` on `{CLIENT}` a key the hub's `ubuntu` user accepts. This is test scaffolding only; stix never sees these keys. A key that is there already is used, never overwritten. When the round ends, remove only the lines this run added to the hub's `~/.ssh/authorized_keys`, and list the keys that were made in the report.

```bash
K={BUILD_KEY}
ssh -i $K ubuntu@{SERVER1_IP} 'sudo test -f /root/.ssh/id_ed25519 || sudo ssh-keygen -q -t ed25519 -N "" -f /root/.ssh/id_ed25519; sudo cat /root/.ssh/id_ed25519.pub' | ssh -i $K ubuntu@{HUB_IP} 'cat >> ~/.ssh/authorized_keys'
ssh -i $K ubuntu@{CLIENT_IP} 'test -f ~/.ssh/id_ed25519 || ssh-keygen -q -t ed25519 -N "" -f ~/.ssh/id_ed25519; cat ~/.ssh/id_ed25519.pub' | ssh -i $K ubuntu@{HUB_IP} 'cat >> ~/.ssh/authorized_keys'
```

#### 3.1 · P3-01 · Rust checks (`{CLIENT}`)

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

#### 3.3 · P3-03 · `setup hub` (`{HUB}`)

```bash
cd ~/vitalstatistix
sudo stix setup hub; echo "rc=$?"
sudo ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub
sudo cat /etc/ssh/sshd_config.d/stix.conf
sudo sshd -t && echo sshd-ok
sudo bash tests/check_vitals.sh /var/server-status/files/{HUB_HOST}.vitals
```

Pass when `rc=0`, the `Hub ready. Host key fingerprint:` line equals the `ssh-keygen -lf` fingerprint, `stix.conf` has the block in `docs/PLAN.md` (Hub) and after it the same for `vitals-desktops`, with `ChrootDirectory /var/desktop-status`, `sshd-ok`, and `OK`. **Record the fingerprint as `FP`**; later steps use it.

#### 3.4 · P3-04 · `setup hub` again (`{HUB}`)

```bash
sudo md5sum /etc/stix/authorized_keys/vitals
sudo stix setup hub; echo "rc=$?"
sudo md5sum /etc/stix/authorized_keys/vitals
```

Pass when `rc=0`, the output says `stix.conf already in place`, and both checksums match.

#### 3.5 · P3-05 · `sshd -t` failure is rolled back (`{HUB}`)

Run this as **one command in one SSH session**. While the broken file exists (a few seconds), new SSH logins to the hub fail; the existing session is not affected. There is no screen to fall back on: if you lose access anyway, stop and tell the owner. The hub is not restored.

**On the throwaway hub on `{INTERIM}`**, which can't be restored, the guards of DK-22 apply. Do the whole step in **one root session (`sudo -i`) that stays open until the end**. Your own login must not stay shut out: the broken file is there only while the one command runs, and a timer takes it away if the command doesn't. **Nothing is reloaded by hand without `sshd -t` first.** Set the undo before the command below, and don't run the step unless the timer shows `active`:

```bash
systemd-run --unit=stixtest-unbreak --on-active=10min sh -c 'rm -f /etc/ssh/sshd_config.d/zz-stix-broken.conf; sshd -t && systemctl reload ssh'
systemctl is-active stixtest-unbreak.timer
```

Then run the command in that session. Afterwards open a second login as `ubuntu` to prove that you still get in, and only then: `systemctl stop stixtest-unbreak.timer`.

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

#### 3.6 · P3-06 · `hub add-key` refuses bad input (`{HUB}`)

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

#### 3.7 · P3-07 · `setup node` over SSH (`{SERVER1}`)

```bash
FP=<fingerprint from 3.3>
sudo stix setup node --hub {HUB_WG} --admin ubuntu --fingerprint "$FP"; echo "rc=$?"
sudo stat -c '%n %a' /etc/stix/node_key
sudo cat /etc/stix/known_hosts
cat /etc/default/stix
```

Then on `{HUB}`:

```bash
cd ~/vitalstatistix
sudo grep -c ' stix:node-{SERVER1_HOST}$' /etc/stix/authorized_keys/vitals
sudo bash tests/check_vitals.sh /var/server-status/files/{SERVER1_HOST}.vitals
sudo stat -c '%a' /var/server-status/files/{SERVER1_HOST}.vitals
```

Pass when `rc=0` and the output ends with `node-{SERVER1_HOST} joined the hub at {HUB_WG}.`; `node_key` is `600`; `known_hosts` has one `ssh-ed25519` line for `{HUB_WG}`; `/etc/default/stix` is exactly `STIX_ROLE=node` and `STIX_HUB_HOST={HUB_WG}`; on the hub `1`, `OK`, `640`. Run the setup and the checks after it in one script or session: the checks must still run (before the fix in phase 3's first run, `ssh` consumed the rest of the input). No "Pseudo-terminal will not be allocated" warning should appear.

#### 3.8 · P3-08 · `setup node --no-ssh` (`{SERVER2}`)

```bash
FP=<fingerprint from 3.3>
sudo stix setup node --hub {HUB_WG} --fingerprint "$FP" --no-ssh; echo "rc=$?"
```

Copy the printed `sudo stix hub add-key '...' node-{SERVER2_HOST}` line and run it on the hub from the build machine: `ssh -i $K ubuntu@{HUB_IP} "<that line>"`. Then on `{SERVER2}`: `sudo /usr/lib/stix/collect_vitals.sh; echo "rc=$?"`, and on the hub `sudo bash tests/check_vitals.sh /var/server-status/files/{SERVER2_HOST}.vitals`.

Pass when every `rc=0`, the hub prints `Added the key for node-{SERVER2_HOST}`, and `OK`.

#### 3.9 · P3-09 · `setup client` over SSH (`{CLIENT}`, as `ubuntu`)

```bash
FP=<fingerprint from 3.3>
stix setup client --hub {HUB_WG} --admin ubuntu --fingerprint "$FP"; echo "rc=$?"
stat -c '%n %a' ~/.config/stix ~/.config/stix/id_ed25519 ~/.config/stix/config ~/.config/stix/known_hosts
cat ~/.config/stix/config
ls ~/.cache/stix/
```

Pass when `rc=0`, the output says `test fetch worked: 3 server(s) on the hub`, modes `700 600 600 644`, the config is the three lines `hub={HUB_WG}`, `user=vitals` and `desktop_user=vitals-desktops`, and the cache holds `{HUB_HOST}.vitals`, `{SERVER1_HOST}.vitals`, `{SERVER2_HOST}.vitals`.

#### 3.10 · P3-10 · Wrong fingerprint refused (`{SERVER1}`)

```bash
sudo md5sum /etc/stix/known_hosts
sudo stix setup node --hub {HUB_WG} --fingerprint SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA --no-ssh; echo "rc=$?"
sudo md5sum /etc/stix/known_hosts
```

Pass when `rc=1` with `not trusting it`, and both checksums match.

#### 3.11 · P3-11 · `setup node` again (`{SERVER1}`)

```bash
sudo md5sum /etc/stix/node_key.pub
sudo stix setup node --hub {HUB_WG} --admin ubuntu --fingerprint "$FP"; echo "rc=$?"
sudo md5sum /etc/stix/node_key.pub
```

Then on the hub: `sudo grep -c ' stix:node-{SERVER1_HOST}$' /etc/stix/authorized_keys/vitals`. Pass when `rc=0`, the output includes `Replaced the key for node-{SERVER1_HOST}`, both checksums match, and the count is `1`.

#### 3.12 · P3-12 · Privilege checks

On `{SERVER1}`: `stix setup node --hub {HUB_WG}; echo "rc=$?"` (no sudo). On `{CLIENT}`: `sudo stix setup client --hub {HUB_WG}; echo "rc=$?"`. Pass when both are `rc=1`, the first says `needs root; run it with sudo`, the second says `runs as your normal user, not root`.

#### 3.13 · P3-13 · Cron delivers (`{HUB}`)

Wait at least 21 minutes after the last setup step, then:

```bash
sudo sh -c 'now=$(date +%s); for f in /var/server-status/files/*.vitals; do echo "$f age=$(( now - $(stat -c %Y "$f") ))s $(grep ^history_count= "$f")"; done'
```

Pass when `{HUB_HOST}`, `{SERVER1_HOST}` and `{SERVER2_HOST}` each show `age` under `900s` and `history_count` of at least `2`.

#### 3.14 · P3-14 · 24-hour soak (`{HUB}`)

Start a logger (test scaffolding) right after 3.13. Leave the VM host and all four VMs running, and do **not** run "Before every run" when you come back.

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

**Retest after the stdin fix.** The first phase 3 run (`1548461`) passed, but showed that registration over SSH swallowed the rest of a script. After that fix, rerun only 3.1 (Rust checks), 3.2 (reinstall from git on `{SERVER1}` and `{CLIENT}`), 3.7, 3.9 and 3.11, without resetting the VMs or touching the soak, and add the results to a short report `<YYYY-MM-DD>_phase3_retest_<commit>/REPORT.md`.

## App health (between phases 3 and 4)

Run only when asked, and only **after the phase 3 soak has ended**: it reinstalls the collector on `{SERVER1}`. Do not reset the VMs: `{SERVER1}` must still be a node of `{HUB}` from phase 3. Spec: `docs/app-health.md`.

**Set up on `{SERVER1}`:**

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

**On `{HUB}`**, to look at what arrived:

```bash
cd ~/vitalstatistix
keys() { sudo grep -E '^(app_|apps_dir)' /var/server-status/files/{SERVER1_HOST}.vitals; echo "--"; }
chk() { sudo bash tests/check_vitals.sh /var/server-status/files/{SERVER1_HOST}.vitals; }
```

After every `deliver` on `{SERVER1}`, run `keys` (and `chk` where the step says) on `{HUB}`.

| Step | Test ID | Do (on `{SERVER1}` unless stated) | Pass when (`keys` on the hub) |
|---|---|---|---|
| AH.1 | AH-01 | `shellcheck scripts/*.sh tests/*.sh; bash tests/collector_test.sh; sudo bash tests/collector_test.sh; bash tests/check_vitals_test.sh; bash tests/collector_run_test.sh` | no shellcheck output; both collector test runs end `0 failed`; `all fixtures as expected`; `collector_run_test: passed` |
| AH.2 | AH-02 | `put ok; deliver`, then `chk` on the hub | `rc=0`; `app_demo=ok`, `app_demo_problems=none`; `OK` |
| AH.3 | AH-03 | `put problem "serve not accepting commits" "drive EXAMPLE0001 failing"; deliver` | `app_demo=problem`, `app_demo_problems=serve not accepting commits\|drive EXAMPLE0001 failing` |
| AH.4 | AH-04 | `put ok; touch -d '-10 min' /run/stix-demo/health; deliver` | `app_demo=problem`, `app_demo_problems=not updating` |
| AH.5 | AH-05 | `rm /run/stix-demo/health; deliver`; then `sudo mv /etc/stix/apps.d/demo /tmp/demo.reg; deliver`; then `sudo mv /tmp/demo.reg /etc/stix/apps.d/demo` | first `not updating`; then no `app_` lines at all |
| AH.6 | AH-06 | `put ok; chmod 600 /run/stix-demo/health; deliver` | `app_demo=unknown`, `app_demo_problems=health file not readable by others` |
| AH.7 | AH-07 | `rm -f /run/stix-demo/health; ln -s /etc/shadow /run/stix-demo/health; deliver`; on the hub also `sudo grep -c 'root:' /var/server-status/files/{SERVER1_HOST}.vitals`; then `rm /run/stix-demo/health` | `unknown`, `health file not readable by others`; the count is `0` |
| AH.8 | AH-08 | `mkfifo -m 644 /run/stix-demo/health; time deliver; rm /run/stix-demo/health` | `rc=0` with `real` under 20 s; `unknown`, `health file is not a regular file` |
| AH.9 | AH-09 | `put ok; sudo chown ubuntu /etc/stix/apps.d/demo; deliver; sudo chown root /etc/stix/apps.d/demo` | `unknown`, `skipped: registration not owned by root` |
| AH.10 | AH-10 | `sudo chmod 775 /etc/stix/apps.d; deliver; sudo chmod 755 /etc/stix/apps.d` | only `apps_dir=unsafe`, no `app_` lines |

The `\|` in AH.3 is a plain `|` in the file (escaped only for this table).

**Clean up:** `sudo rm -rf /etc/stix/apps.d /run/stix-demo; deliver`. On the hub, `keys` then shows nothing. Write `<YYYY-MM-DD>_app_health_<commit>/REPORT.md` in the report layout below, with one column (`{SERVER1}`).

## Phase 4 · Client core (`stix status`)

Run only when asked, **after the phase 3 soak has ended and after the app health run** (it reuses that set-up for P4-10). Do not reset the VMs: phase 3 left `{HUB}` as the hub, both servers as nodes and `{CLIENT}` set up as a client.

**Set up on `{CLIENT}` (as `ubuntu`):**

```bash
cd ~/vitalstatistix && git pull -q --ff-only && git log -1 --format='%h %s'
bash scripts/install-from-git.sh
rm -rf ~/.cache/stix ~/.local/state/stix      # start with an empty cache and log
st()  { stix status; echo "rc=$?"; }
plog() { cat ~/.local/state/stix/problems.log; }
```

On `{SERVER1}` and `{SERVER2}`: `cd ~/vitalstatistix && git pull -q --ff-only && bash scripts/install-from-git.sh`, and define `deliver() { sudo /usr/lib/stix/collect_vitals.sh; echo "rc=$?"; }`.

`stix status` lines are `LABEL  server  detail` with the columns padded to the widest label and server listed, so when several problems show, the gaps can be wider than two spaces. Compare the words, not the spacing. The serious kinds (HUB, OFFLINE, UNREADABLE, DUPLICATE, ZFS, SMART, DISK) come before all others. After the problems comes one line with the counts, such as `2 problems (3 servers)`; with the hub unreachable there is none.

#### 4.1 · P4-01 · Rust checks (`{CLIENT}`)

```bash
cargo fmt --check; echo "fmt rc=$?"
cargo clippy --all-targets -- -D warnings; echo "clippy rc=$?"
cargo test; echo "test rc=$?"
```

Pass when all three are `rc=0`.

#### 4.2 · P4-02 · All healthy (`{CLIENT}`)

`st; plog`. Pass when it prints `no problems (3 servers)` and `rc=0`, and the log is just `# stix-problems/1`.

#### 4.3 · P4-03 · A failed unit appears and resolves

On `{SERVER1}`: `sudo systemd-run --unit=stix-fail false; sleep 2; deliver`. On `{CLIENT}`: `st; plog`.
Then on `{SERVER1}`: `sudo systemctl reset-failed stix-fail.service; deliver`. On `{CLIENT}`: `st; st; plog`.

Pass when the first `st` shows `UNIT  {SERVER1_HOST}  stix-fail.service failed` with `rc=1` and the log gains one `appeared` line; then both `st` give `rc=0` and the log has exactly one `resolved` line after it, and nothing more.

#### 4.4 · P4-04 · Stale

On `{HUB}`: `sudo touch -d '-20 min' /var/server-status/files/{SERVER2_HOST}.vitals`, then **at once** on `{CLIENT}`: `st`. Then on `{SERVER2}`: `deliver`.

Pass when `st` shows `STALE  {SERVER2_HOST}  no vitals for 20 min` and a `CLOCK  {SERVER2_HOST}` line, `rc=1`. The CLOCK line is there because the file was dated back by hand, so its own timestamp no longer fits.

#### 4.5 · P4-05 · Offline replaces content

Deliver on `{SERVER2}` first, as 4.4 says. On `{SERVER1}`: `sudo systemd-run --unit=stix-fail false; sleep 2; deliver`. On `{HUB}`: `sudo touch -d '-40 min' /var/server-status/files/{SERVER1_HOST}.vitals`, then at once on `{CLIENT}`: `st`. Then on `{SERVER1}`: `sudo systemctl reset-failed stix-fail.service; deliver`.

Pass when `st` shows `OFFLINE  {SERVER1_HOST}  no vitals for 40 min` and **no** `UNIT` line, `rc=1`.

#### 4.6 · P4-06 · Hub unreachable

Shows that an unreachable hub repeats what was shown last time and logs nothing but HUB, even when a problem was fixed on the server in the meantime.

1. On `{SERVER1}`: `sudo systemd-run --unit=stix-fail false; sleep 2; deliver`. On `{CLIENT}`: `st` shows `UNIT  {SERVER1_HOST}  stix-fail.service failed`.
2. On `{SERVER1}`: `sudo systemctl reset-failed stix-fail.service; deliver` (fixed on the server; the client has not looked yet).
3. On `{CLIENT}`:

```bash
L=~/.local/state/stix/problems.log; n=$(wc -l < "$L")
cp ~/.config/stix/config ~/stix-config.bak
sed -i 's/^hub=.*/hub={WG_NET}.250/' ~/.config/stix/config
time st
tail -n +$((n + 1)) "$L"; n=$(wc -l < "$L")
mv ~/stix-config.bak ~/.config/stix/config
st
tail -n +$((n + 1)) "$L"
```

Pass when the first `st` shows `HUB  {WG_NET}.250  unreachable:` followed by ssh's own reason (a `ssh:` text such as `No route to host` or `Connection timed out`, not only `scp: Connection closed`), plus the `UNIT  {SERVER1_HOST}  stix-fail.service failed` line shown in step 1, no `STALE` or `OFFLINE` lines, `rc=1`, `real` under 30 s; the log gains exactly one line, `appeared HUB`. The second `st` is `rc=0`, and the log gains exactly `resolved HUB` and `resolved UNIT … stix-fail.service`.

#### 4.7 · P4-07 · Unreadable needs two bad fetches

On `{HUB}`: `sudo sh -c 'head -n -3 /var/server-status/files/{HUB_HOST}.vitals > /var/server-status/files/fake.vitals; chmod 644 /var/server-status/files/fake.vitals'`. On `{CLIENT}`: `st; st`.

Pass when the first `st` has no `fake` line, and the second shows `UNREADABLE  fake  last line is not end=1 (incomplete upload)`.

#### 4.8 · P4-08 · A server leaving the hub

On `{HUB}`: `sudo rm /var/server-status/files/fake.vitals`. On `{CLIENT}`: `st; grep -c 'resolved.UNREADABLE.fake' ~/.local/state/stix/problems.log`.

Pass when `st` no longer mentions `fake` (`rc=0`) and the count is `1`.

#### 4.9 · P4-09 · Could not check (`{CLIENT}`)

`mv ~/.config/stix/config ~/stix-config.bak; st; mv ~/stix-config.bak ~/.config/stix/config`. Pass when it says `could not check` and `rc=3`.

#### 4.10 · P4-10 · App problems

On `{SERVER1}`, repeat the app health **Set up** block (registration and `put`), then `put problem "serve not accepting commits" "drive EXAMPLE0001 failing"; deliver`. On `{CLIENT}`: `st`. Then on `{SERVER1}`: `sudo rm -rf /etc/stix/apps.d /run/stix-demo; deliver`, and on `{CLIENT}`: `st`.

Pass when the first `st` shows `DEMO  {SERVER1_HOST}  serve not accepting commits` and then `DEMO  {SERVER1_HOST}  drive EXAMPLE0001 failing`, in that order (the app's own order), `rc=1`; the second is `rc=0`.

Write `<YYYY-MM-DD>_phase4_<commit>/REPORT.md` in the report layout below, with one column.

## Phase 4 fix retest

Run only when asked. No reset: start from the state phase 4 left. Rebuild from the target commit with `scripts/install-from-git.sh` on `{SERVER1}`, `{SERVER2}` and `{CLIENT}` (the hub keeps its install).

| Step | Test ID | Goal |
|---|---|---|
| R.1 | P4-01 | Rust checks (fmt, clippy, test) and `tests/collector_test.sh` as `ubuntu` and with `sudo` |
| R.2 | P2-08 | the wrong-hub-key block from phase 2, on `{SERVER1}`: the single error line now contains `Host key verification failed` |
| R.3 | P4-06 | the new 4.6 steps above |
| R.4 | P4-10 | 4.10 as written: the two `DEMO` lines in the app's order |

Write `<YYYY-MM-DD>_phase4_retest_<commit>/REPORT.md`, one column, quoting both new log tails from P4-06 in full.

At `6a085d3` the hub still uses the old layout: vitals files sit directly in `/var/server-status/` (not `files/`). Read any hub path in these steps that way.

## Security fix retest

Run only when asked, after the phase 4 fix retest. It checks the fixes from the security audit (`docs/audits/security-audit-6a085d3.md`). Hub layout now: the `vitals` account is chrooted to `/var/server-status` (root:vitals 750), the files are in `/var/server-status/files` (seen by the account as `/files`), and its key list is root's, in `/etc/stix/authorized_keys/vitals`.

**Part A · Upgrade in place** (no reset; start from the state the phase 4 retest left). Rebuild all four VMs from the target commit, then:

| Step | Test ID | Goal |
|---|---|---|
| A.1 | SEC-01 | `sudo stix setup hub` again on `{HUB}`: exit 0; it prints the note that keys in `/var/lib/vitals/.ssh` are not used; the old `*.vitals` files are gone from `/var/server-status` itself; owners and modes as above; `sudo sshd -T -C user=vitals,host=x,addr={SERVER1_WG}` shows `chrootdirectory /var/server-status` and `authorizedkeysfile /etc/stix/authorized_keys/%u` |
| A.2 | SEC-02 | until machines register again, a node's delivery fails with one error line (`Permission denied (publickey)`) and `stix status` on the client shows `HUB … unreachable:` with ssh's reason |
| A.3 | SEC-03 | `sudo stix setup node --hub {HUB_WG}` on both servers and `stix setup client --hub {HUB_WG}` on `{CLIENT}`, registering each key with `hub add-key` as setup prints it: deliveries land in `/var/server-status/files/`, and `stix status` gives `rc=0` |

**Part B · Confinement** (as Part A left things; on `{SERVER1}`, using the node key with `sftp -b -`):

| Step | Test ID | Goal |
|---|---|---|
| B.1 | SEC-04 | `ls -la /` shows only `files`; `get /etc/passwd` fails; `put` to `/etc/stix/authorized_keys/vitals` fails; `put` to `/x` fails (permission denied); `put` to `/files/sec-test.txt` works (then remove it from the hub) |
| B.2 | SEC-05 | `ssh` as `vitals` gets no shell (`sftp connections only`); `ssh -N -L 2999:127.0.0.1:22` is refused (look for `refused local port forward` in the hub journal or a failed connection on the forwarded port) |
| B.3 | SEC-06 | a key added only to `/var/lib/vitals/.ssh/authorized_keys` on the hub (by hand, as root, for this test; remove it afterwards) is refused |
| B.4 | SEC-07 | S1 regression on the hub: as root, create `/root/sec-target` holding `UNCHANGED` and a symlink `/etc/stix/authorized_keys/.vitals.stix-tmp -> /root/sec-target`, then run any `hub add-key` that setup printed: `/root/sec-target` still reads `UNCHANGED`, the symlink is gone, and the key list is a plain file, root, 644 |
| B.5 | SEC-08 | after a `sudo` command on `{SERVER1}` and a delivery, `sudo_recent` in its hub file holds `<user> <UTC time>` records and no `COMMAND`, no `/usr/bin` path |
| B.6 | SEC-09 | for the record, on `{SERVER1}` (no pass or fail): whether `/usr/lib/update-notifier/apt-check` exists, `updates_available` in the file, and the output of `sudo smartctl --scan` and `sudo smartctl --scan-open` |

**Part C · Fresh setup.** No VM is restored. Upgrade the four in place and run the steps that phase 3 lists for them; run the first setups on `{INTERIM}` as phase 3 says. Skip the 24-hour soak.

Write `<YYYY-MM-DD>_security_<commit>/REPORT.md`, one column per part.

## Phase 5 · Dashboard

Run only when asked. No reset: start from the setup the security retest left (all four VMs at the phase 3 state, cron running). Rebuild `{CLIENT}`, `{SERVER1}` and `{SERVER2}` from the target commit with `scripts/install-from-git.sh` (the build now downloads ratatui's crates, so the VMs need internet); the hub keeps its install. On `{CLIENT}`, `sudo NEEDRESTART_MODE=l apt-get install -y tmux`.

Drive the dashboard in tmux on `{CLIENT}` and read it as text:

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
| 5.1 | P5-01 | on `{CLIENT}`: fmt, clippy, `cargo test` (77 tests or more, `mockups` among them) and `bash tests/third-party.sh` |
| 5.2 | P5-02 | `stix --version` matches `git rev-parse --short HEAD`; `stix about` head and crate count |
| 5.3 | P5-03 | `start 150 42`; `show` |
| 5.4 | P5-04 | `start 120 36`, `show`; `start 119 36`, `show`; `k l`, `show`; `k q`; `tmux has-session -t stix` should fail |
| 5.5 | P5-05 | on `{SERVER1}`: `sudo systemd-run --unit=stix-fail false; sleep 2; sudo /usr/lib/stix/collect_vitals.sh`; then `start 150 42`, `k r`, wait 5 s, `show`; select the UNIT line (`k Down` as needed) and `k Enter`; `show`; `k Escape` |
| 5.6 | P5-06 | `k l`, `show`; `k e`, `show`, `k e`, then `ls ~/stix-log-*.txt` (two files, the second with `-2` if both were in one minute) and `cat` the first; `k c`, `show` (the question), `k n`; `k c`, `k y`, `show`, and `cat ~/.local/state/stix/problems.log`; then on `{SERVER1}` `sudo systemctl reset-failed stix-fail.service` and deliver; `k Escape`, `k r`, wait 5 s, `k L`, `show` |
| 5.7 | P5-07 | `k Escape`; `k Tab`, move to `{SERVER1_HOST}`, `k p`, wait 10 s, `show`; `k x` |
| 5.8 | P5-08 | `k F1`, `show`; `k PageDown`, `show`; `k a`, `show`; `k Escape`, `k Escape`, `show`; `k q`; `tmux has-session -t stix` should fail (the program ended) |
| 5.9 | P5-09 | back up `~/.config/stix/config`, set `hub={WG_NET}.250`; `start 150 42 1`; at once `k x F1` and `show` (help opens; the top line says `● checking` if the check still runs); `k Escape`, wait 15 s, `show`; `k q`; restore the config |
| 5.10 | P5-10 | `start 150 42`; `show` (note the time after `checked` in the top line); wait 11 minutes with no keys; `show`; `k q` |
| 5.11 | P5-11 | after 5.5 (before the reset in 5.6): `stix status` lists the same problems as the Problems pane, in the same order |

Write `<YYYY-MM-DD>_phase5_<commit>/REPORT.md`. Remove `~/stix-log-*.txt` afterwards and list anything else left on the machines.

## Small additions

Run only when asked. No reset. Rebuild **all four** VMs from the target commit with `scripts/install-from-git.sh` (the hub too: its collector now sends `machine_id`), then wait for one cron delivery from every server (or run the collector by hand on each). Use `stix status` on `{CLIENT}` unless a step says otherwise. Fake files on the hub are written as root: `sudo install -o vitals -g vitals -m 640 <src> /var/server-status/files/<name>.vitals`, and removed at the end.

| Step | Test ID | Goal |
|---|---|---|
| S.1 | SA-01 | on `{CLIENT}`: fmt, clippy, `cargo test` (81 tests or more); `bash tests/collector_test.sh` as `ubuntu` and with `sudo`; `bash tests/check_vitals_test.sh` |
| S.2 | SA-02 | on the hub, for each of the three files: `machine_id=` equals `cat /etc/machine-id` on that VM; `sudo bash tests/check_vitals.sh /var/server-status/files/*.vitals` (the glob under `sudo sh -c`) says `OK` for each |
| S.3 | SA-03 | on the hub: copy `{SERVER2_HOST}.vitals` to `fake-disk.vitals` with `root_pct=93`; `stix status` shows `DISK  fake-disk  root disk 93% full`; set it to 89 (copy again); DISK is gone; remove the file |
| S.4 | SA-04 | on `{SERVER2}`: `sudo timedatectl set-ntp false; sudo date -s '+10 min'`, deliver; `stix status` shows `CLOCK  {SERVER2_HOST}  clock N min ahead of the hub's` with N from 9 to 11; then `sudo timedatectl set-ntp true`, wait until `timedatectl` says synchronized (or `sudo date -s '-10 min'`), deliver; CLOCK resolves |
| S.5 | SA-05 | on the hub: copy `{SERVER2_HOST}.vitals` to `fake-dup.vitals` with `machine_id=` set to 32 `a`s; `stix status`; again with 32 `b`s; `stix status` (no DUPLICATE); again with 32 `a`s; `stix status` shows `DUPLICATE  fake-dup  two machines report as fake-dup (machine ids aaaaaaaa…, bbbbbbbb…)`; remove the file and run `stix status` once more |
| S.6 | SA-06 | on the hub: `sudo stix hub forget {HUB_HOST}` (refused, rc 1) and `sudo stix hub forget ../x` (refused); `sudo stix hub forget {SERVER2_HOST}`: rc 0, the file is gone, `grep -c node-{SERVER2_HOST} /etc/stix/authorized_keys/vitals` is 0; `stix status` no longer lists it; a delivery on `{SERVER2}` fails with one line containing `Permission denied (publickey)`; then `sudo stix setup node --hub {HUB_WG} --fingerprint <hub fp> --no-ssh` on `{SERVER2}` and the printed `add-key` on the hub: its delivery works and `stix status` lists it again |

Write `<YYYY-MM-DD>_small_additions_<commit>/REPORT.md`. List anything left on the machines (no fake files should remain; `{SERVER2}`'s clock back in sync).

## Release regression and misuse

Run only when asked. No VM is restored (the box at the top): upgrade in place and build the target
commit from git with `scripts/install-from-git.sh` on all four. What needs a clean machine or a full
disk runs on `{INTERIM}` ("Destructive steps on `{INTERIM}`").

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
- Put every machine right after each test (the documented fix, or the saved file put back) and say how.
- MU-09: check `/tmp/pwned` on the node afterwards; it must not exist. For the unknown role and for
  the directory, judge the message of `setup node` on three points, each on its own: it names the
  file, it says what is wrong, it says what to do next. One that is missing is a FAIL.
- MU-12: never copy `/etc/shadow` content into the report; say only whether any of it
  appeared on screen.
- MU-19, MU-20 and MU-24 change the hub's folder and the client's log: put them back
  straight after (rmdir, chmod 640, `mv` back, restore the log from a copy taken first).
- MU-17 and MU-18 change the hub's disk and the client's clock: undo them straight after,
  and check NTP is synchronized again.
- MU-17: never fill a disk of the four 26.04 VMs. The small file system in "How to run MU-17"
  (`docs/test-plan.md`) is preferred and may run on them; it passes only if it is removed
  afterwards. A really full root disk runs on `{INTERIM}` only, last ("Destructive steps on `{INTERIM}`").
- A failure here is a finding, not a reason to stop: record it with its evidence and go on.

Write `<YYYY-MM-DD>_release_regression_<commit>/REPORT.md`: Part 1 tables, then Part 2
with one row per MU test and a findings list ordered by how much each would hurt a real
user.

## Additions after 0.1.4

Run only when asked, on the state phase 3 leaves: `{HUB}` is the hub, `{SERVER1}` and `{SERVER2}` are nodes, `{CLIENT}` is a client. Rebuild those four and `{INTERIM}` from the target commit with `scripts/install-from-git.sh`, and note which version `{INTERIM}` had. `{INTERIM}` must be a node of `{HUB}`; if it is not a node of the hub, join it as in 3.8.

Use `st` and `plog` from phase 4 on `{CLIENT}`, and on every node and the hub `deliver() { sudo /usr/lib/stix/collect_vitals.sh; echo "rc=$?"; }`. Start with `st` printing `no problems`; note its server count. Cron delivers every 10 minutes too, without the stand-ins below, so run `st` straight after a delivery. If `deliver` ends at once and the file is unchanged, a cron run was busy: run it again.

For the dashboard, use `start`, `k` and `show` from phase 5. The mark in front of a kind says how bad it is, `✖` serious (red) or `!` a warning (yellow), so the screen as text is enough.

#### D.1 · AD-01 · An expected server without a file (`{CLIENT}`)

```bash
cp -p ~/.config/stix/config ~/stix-config.bak-stixtest
printf '# stixtest\nexpect=ghost1\nexpect={SERVER1_HOST}\n' >> ~/.config/stix/config
st
```

Pass when the only problem is `MISSING  ghost1  no file on the hub`, `rc=1`, the last line is `1 problem` with the same server count as before, and nothing is said about `{SERVER1_HOST}`. On the dashboard (`start 150 42`) the line is `! MISSING`, and the count in the title of the Servers pane is the same as before.

After the last server with a file, the Servers pane has a row for `ghost1`: the name and `! no file on the hub`, then `Address      —`, `Up           —         Login  —` and `Upgraded     —`. Select it with `k Tab` and `k Down` until the `▶` stays on it, then try `k Enter`, `k d` and `k p`, with `show` after each: the dashboard stays, nothing opens, no ping starts, and the bottom line says `! ghost1 has no file on the hub`. `k q` before going on.

#### D.2 · AD-02 · MISSING resolves and comes back

On `{HUB}`: `sudo cp -p /var/server-status/files/{SERVER2_HOST}.vitals /var/server-status/files/ghost1.vitals`. On `{CLIENT}`: `st; grep -c 'resolved.MISSING.ghost1' ~/.local/state/stix/problems.log`. Then on `{HUB}`: `sudo rm /var/server-status/files/ghost1.vitals`, and on `{CLIENT}`: `st`.

Pass when the first `st` has no MISSING line and one server more, and the count is `1`; the second `st` shows MISSING again with `rc=1`.

#### D.3 · AD-03 · `setup client` again (`{CLIENT}`)

Setup must change the values of `hub=` and `user=` where they stand, and add `desktop_user=` at the end, where it is missing; nothing else. So the config gets lines around them, and two values to correct:

```bash
C=~/.config/stix/config
printf '# stixtest above\n  hub={WG_NET}.250\n\nexpect=ghost1\nuser=someone\n# stixtest below\n  expect={SERVER1_HOST}\n' > $C
sed -e 's/10\.77\.0\.250/{HUB_WG}/' -e 's/someone/vitals/' $C > /tmp/stixtest-want
echo 'desktop_user=vitals-desktops' >> /tmp/stixtest-want
```

Run the `stix setup client` command of 3.9 again, then:

```bash
diff /tmp/stixtest-want $C && echo same
cat $C; rm /tmp/stixtest-want
```

Pass when `rc=0`, the output has `kept its comments and expect= lines`, and `diff` prints nothing but `same` follows: both values are corrected in their place, the new line is the last one, and the comments, the blank line, the indents and the `expect=` lines are as they were. If only the `desktop_user=` line is missing and setup said `This client sees no desktops on that hub`, the hub was set up by 0.1.5 or older: run `sudo stix setup hub` on it and do this step again.

**Put back:** `mv ~/stix-config.bak-stixtest ~/.config/stix/config; st` (`rc=0`).

#### D.4 · AD-04 · A tool that never answers (`{SERVER1}`)

The VM has no `zpool`; the stand-in is found first in `PATH`, for these runs only.

```bash
T=$(mktemp -d); chmod 755 "$T"
printf '#!/bin/sh\necho x >> %s/calls\nexec sleep 600\n' "$T" > "$T/zpool"; chmod 755 "$T/zpool"
with() { sudo rm -f "$T/calls"; sudo env PATH="$T:$PATH" /usr/lib/stix/collect_vitals.sh; echo "rc=$?"; echo "calls: $(cat "$T/calls" 2>/dev/null | wc -l)"; }
deliver
```

On `{HUB}`, `sudo cat /var/server-status/files/{SERVER1_HOST}.vitals` (before). On `{SERVER1}`: `time with`. On `{HUB}`, print the file again and run `sudo bash tests/check_vitals.sh` on it. On `{CLIENT}`: `st`, and the dashboard. Then on `{SERVER1}`: `deliver`, and on `{CLIENT}`: `st`.

Pass when `with` gives `rc=0`, `calls: 1` and `real` under 60 s; the file has `probes_hung=zpool` and `zfs=unknown`, `OK`, and its other readings are as before (times, load, memory and history move on); `st` shows `CHECK  {SERVER1_HOST}  zpool did not answer in 20 s`, no ZFS line, `rc=1`, and the dashboard has `! CHECK`. After the plain `deliver`, `zfs=not_present`, no `probes_hung`, and `st` is `rc=0`.

#### D.5 · AD-05 · A tool still stuck from an earlier run (`{SERVER1}`)

A tool that ran out of time is killed, and the next run asks again. Only one that can't be killed (stuck in the kernel) is noted and left alone. A stand-in can always be killed, so this step writes the note itself, for a harmless process:

```bash
sleep 3600 & P=$!
echo "$(cat /proc/sys/kernel/random/boot_id) $P $(awk '{ print $22 }' /proc/$P/stat) " | sudo tee /var/lib/stix/stuck.zpool
time with            # then look at the file on {HUB}
kill $P; wait $P 2>/dev/null
printf '#!/bin/sh\necho x >> %s/calls\necho "all pools are healthy"\n' "$T" > "$T/zpool"
with                 # then look at the file on {HUB}
sudo ls /var/lib/stix
```

Pass when the first `with` gives `calls: 0` and doesn't take the 20 seconds, with `probes_hung=zpool` and `zfs=unknown` in the file; the second gives `calls: 1`, `zfs=healthy` (the stand-in's answer) and no `probes_hung`; and `stuck.zpool` is gone.

**Put back:** `sudo rm -rf "$T"; sudo rm -f /var/lib/stix/stuck.zpool; deliver`; the file has `zfs=not_present` again.

#### D.6 · AD-06 · Quick tools are never called hung (`{SERVER1}`)

It has one core. This takes several minutes.

```bash
cd ~/vitalstatistix
bash tests/probe_loop.sh 20000
bash -c 'while :; do :; done' & B=$!
bash tests/probe_loop.sh 20000
kill $B
```

Pass when both last lines start `20000 calls: hung 0, wrong 0`. Record the `slow` and `longest` figures; beside the busy loop a slow call is not a failure.

#### D.7 · AD-07 · A `/home` disk fills up (`{INTERIM}`)

> **On `{INTERIM}` only**, never on the four 26.04 VMs: a disk mounted over `/home` hides every user's home and ssh keys. `{INTERIM}` is a node of `{HUB}` for it.

The disk is a file, mounted over `/home`. Your key is copied first, so that new logins still work while it is mounted. Do all of it on `{INTERIM}` in one root session (`sudo -i`), and keep it open until the timer is cancelled. `/etc/fstab` stays as it is, so a restart undoes the mount too.

```bash
cd /; I=/var/tmp/stixtest-home.img; M=$(mktemp -d)
deliver() { /usr/lib/stix/collect_vitals.sh; echo "rc=$?"; }
truncate -s 256M $I && mkfs.ext4 -q -m 0 $I
mount -o loop $I "$M" && (cd /home && cp -a --parents ubuntu/.ssh "$M") && umount "$M"; rmdir "$M"
```

Set the safety net before mounting: it unmounts `/home` ten minutes later, also while something holds a file there.

```bash
systemd-run --unit=stixtest-umount --on-active=10min /usr/bin/umount -l /home
systemctl is-active stixtest-umount.timer      # must say active; if not, don't mount: rm $I and stop
```

If the timer can't be set, report the step as **not run, accepted by the designer, the safety net couldn't be set**. Else:

```bash
mount -o loop $I /home
deliver; df -P /home
```

On `{HUB}`: `sudo grep '^home_pct=' /var/server-status/files/{INTERIM_HOST}.vitals`. On `{CLIENT}`: `st`. Then on `{INTERIM}`: `mountpoint -q /home && fallocate -l 210M /home/stixtest-fill; deliver; df -P /home`; the same two checks, and `plog` and the dashboard. Then `rm /home/stixtest-fill; deliver`, and `st; plog`.

Pass when `home_pct` equals the `Use%` of `/home` each time; the first `st` is `rc=0`; the second shows `DISK  {INTERIM_HOST}  home disk N% full` with that figure (90 or more), `rc=1`, the dashboard has `✖ DISK`, and the log line has `home` between the server and the text; the third is `rc=0` with one `resolved` DISK line.

**Put back:** `cd /; umount /home; systemctl stop stixtest-umount.timer; rm /var/tmp/stixtest-home.img; ls /home/ubuntu; deliver`. If `umount` says busy, `umount -l /home`. The old contents are there again and the file has no `home_pct` line. If the timer fired before you had finished, `/home` is unmounted already: remove the image and run the step again.

#### D.8 · AD-08 · No `/home` disk (`{SERVER1}`)

`deliver`, then on `{HUB}`: `sudo grep -c '^home_pct=' /var/server-status/files/{SERVER1_HOST}.vitals`. On `{CLIENT}`: `st`. Pass when the count is `0` and there is no DISK line.

#### D.9 · AD-09 · Wrong passwords (`{HUB}`, from `{CLIENT}`)

The hub takes no passwords, so allow them for this test. The exemption keeps sshd from shutting `{CLIENT}` out for a while after the failures. On `{HUB}`:

```bash
printf 'PasswordAuthentication yes\nPerSourcePenaltyExemptList {CLIENT_WG}\n' | sudo tee /etc/ssh/sshd_config.d/00-stixtest.conf
sudo sshd -t && sudo systemctl reload ssh
n() { deliver; sudo grep '^failed_logins=' /var/server-status/files/{HUB_HOST}.vitals; }
n
```

On `{CLIENT}`:

```bash
A=$(mktemp); printf '#!/bin/sh\necho not-the-password\n' > "$A"; chmod 700 "$A"
wrong() { SSH_ASKPASS="$A" SSH_ASKPASS_REQUIRE=force ssh -o PubkeyAuthentication=no -o PreferredAuthentications=password -o StrictHostKeyChecking=accept-new -o NumberOfPasswordPrompts="$1" ubuntu@{HUB_WG} true; echo "rc=$?"; }
wrong 3; wrong 1; wrong 1; rm "$A"
```

Then `n` on `{HUB}`, and `st` on `{CLIENT}`.

Pass when every `wrong` is refused (`rc=255`), the second `failed_logins` is 5 more than the first, and `st` shows `LOGINS  {HUB_HOST}  N failed SSH logins in the last hour` with that figure. The count covers the last 60 minutes, so do both `n` within a few minutes; if the difference is off, look for other failures in `journalctl -u ssh --since -1h` and report them.

**Put back**, on `{HUB}`, before D.10: `sudo rm /etc/ssh/sshd_config.d/00-stixtest.conf; sudo sshd -t && sudo systemctl reload ssh`.

#### D.10 · AD-10 · Attempts with only a key (`{HUB}`, from `{CLIENT}`)

`n` on `{HUB}`; then on `{CLIENT}`:

```bash
D=$(mktemp -d); ssh-keygen -q -t ed25519 -N '' -f "$D/key"
for i in 1 2 3; do ssh -i "$D/key" -o IdentitiesOnly=yes -o IdentityAgent=none -o BatchMode=yes ubuntu@{HUB_WG} true; echo "rc=$?"; done
rm -r "$D"
```

Then `n` again. Pass when all three are `Permission denied` with `rc=255`, and `failed_logins` is 3 more. If the hub shuts `{CLIENT}` out in between, say so and wait before the next step.

LOGINS stays until the failures are an hour old. That is expected; list it in the report.

#### D.11 · AD-11 · Last login without `last` (`{INTERIM}`)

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

After each `deliver`, on `{HUB}` through a session of its own: `sudo grep '^last_login=' /var/server-status/files/{INTERIM_HOST}.vitals`.

Pass when there is no `last`; the `ssh` prints `syncstix` and the journal shows its session as the newest; and `last_login` is both times `ubuntu` with the time of your own login in UTC.

**Put back:** `sudo loginctl terminate-user syncstix; sudo userdel -r syncstix; rm -r "$D"; deliver`.

#### D.12 · AD-12 · A config line setup doesn't know (`{CLIENT}`)

The config must be as setup writes it, as D.3 left it: `hub=`, `user=` and, once the hub takes desktops, `desktop_user=`. The new line is the last one, so its number `N` is 4, or 3 without `desktop_user=`.

```bash
C=~/.config/stix/config
cp -p $C ~/stix-config.bak-stixtest; cat $C
echo 'Expect=web01' >> $C; cp $C /tmp/stixtest-before
stix setup client --hub {HUB_WG}; echo "rc=$?"
cmp /tmp/stixtest-before $C && echo same
st
```

Pass when setup asks nothing and prints only `stix: nothing was changed: /home/ubuntu/.config/stix/config: line N: unexpected line in config: "Expect=web01"` with `rc=1`, then `same`; and `st` prints `stix: could not check: ` with the same path, line and text, `rc=3`.

**Put back:** `mv ~/stix-config.bak-stixtest ~/.config/stix/config; rm /tmp/stixtest-before; st` (`rc=0`, or `rc=1` with only the LOGINS line of D.9 and D.10).

#### D.13 · AD-13 · The splash (`{CLIENT}`)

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

#### D.14 · AD-14 · Ctrl-C (`{CLIENT}`)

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

MISSING comes before DISK by kind, so this shows that ✖ goes before `!`. Both must be new to the same check. On `{HUB}`, after a fresh `deliver` on `{SERVER2}`:

```bash
D=/var/server-status/files
sudo cp -p $D/{SERVER2_HOST}.vitals $D/fake-disk.vitals
sudo sed -i 's/^root_pct=.*/root_pct=93/' $D/fake-disk.vitals
sudo touch -r $D/{SERVER2_HOST}.vitals $D/fake-disk.vitals
```

On `{CLIENT}`:

```bash
cp -p ~/.config/stix/config ~/stix-config.bak-stixtest
echo 'expect=ghost1' >> ~/.config/stix/config
st; tail -n 2 ~/.local/state/stix/problems.log
start 150 42; show; k q
```

Pass when `st` has `DISK  fake-disk  root disk 93% full` above `MISSING  ghost1  no file on the hub`, `rc=1`; the two new log lines are MISSING, then DISK; and the dashboard has `✖ DISK` above `! MISSING`, with `✖ 1 ! 1` after `Servers` in the top line. A LOGINS line left by D.9 and D.10 comes after both and adds one to the `!`. A mail from cron is the output of `stix status`, so it has the same order.

**Put back:** on `{HUB}`, `sudo rm /var/server-status/files/fake-disk.vitals`; on `{CLIENT}`, `mv ~/stix-config.bak-stixtest ~/.config/stix/config; st`: neither problem is left.

#### D.16 · AD-16 · A signal ends the dashboard (`{CLIENT}`)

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

#### D.17 · AD-17 · Two signals close together (`{CLIENT}`)

A closing terminal can send two. Only one that comes more than a second after the first counts as a second.

```bash
shell; type 'clear; stix' 3; P=$(pgrep -x stix)
kill -HUP $P; sleep 0.1; kill -TERM $P; after
```

Pass when it ends as in D.16, with `rc=129`. If the second `kill` says `No such process`, stix had ended already: try once more and say so.

#### D.18 · AD-18 · A stix that is stuck (`{CLIENT}`)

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

#### D.19 · AD-19 · An ignored HUP stays ignored (`{CLIENT}`)

`nohup` starts a program with HUP ignored, but it also takes the terminal's input away, and the dashboard then refuses to start. So the shell ignores HUP here instead.

```bash
shell; type "trap '' HUP; clear; stix" 3; P=$(pgrep -x stix)
kill -HUP $P; sleep 7; kill -0 $P && echo "still there"; show
kill -TERM $P; after
```

Pass when stix is `still there` 7 seconds after HUP, with the dashboard on the screen, and TERM ends it as in D.16 with `rc=143`.

**Put back:** `tmux kill-session -t stix; mv ~/stix-config.bak-stixtest ~/.config/stix/config; st`.

#### D.20 · AD-20 · A signal during `stix status` (`{CLIENT}`)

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

Write `<YYYY-MM-DD>_additions_after_014_<commit>/REPORT.md`. List anything left on the machines: no file `ghost1.vitals` or `fake-disk.vitals`, no `*stixtest*` file and no `syncstix` account should remain, and `{INTERIM}` keeps the new build.

## Web pages

Run only when asked, on the state phase 3 leaves, with all four VMs, and `{INTERIM}` for the steps that name it, built from the target commit with `scripts/install-from-git.sh`.

- **W.1 to W.10** run as root on `{HUB}`, on made-up settings. The installed stix stays as it is: they run a copy of its collector, with every path of its settings, state and report under `/srv/webtest`. They make only accounts and groups whose names start with `webt`, files under `/srv/webtest`, two units named `srv-webtest-…`, one file `/etc/cron.d/webtest`, and for W.9 the package `bindfs`. They read and change no real settings of Syncthing, Forgejo or CUPS: the collector looks for all of them under `/srv/webtest/root`. Do them in **one** root shell (`sudo -i`, then `bash`), in this order, and keep a second root shell open during W.6. Never on a real server.
- **W.11 to W.14** are what an admin sees: a server's own list, `stix web` and the pane.
- **W.15 to W.18** are what no run has covered yet. Mark them so in the report.

#### Set up for W.1 to W.10

`{HUB}` runs them. W.15 and W.16 repeat them on a node; the block sees by itself which of the two it is on.

```bash
T=/srv/webtest
umask 022
ls -d "$T" /etc/cron.d/webtest; getent passwd | grep ^webt; getent group | grep ^webt    # must find nothing; stop if it does
cmp /usr/lib/stix/collect_vitals.sh ~ubuntu/vitalstatistix/scripts/collect_vitals.sh && echo same

install -d -m 755 "$T" "$T/bin" "$T/spy" "$T/root" "$T/root/etc" "$T/root/etc/stix" "$T/root/etc/cups" \
  "$T/root/etc/forgejo" "$T/root/home" "$T/hub" "$T/hub/files" "$T/apps" "$T/net" "$T/off"
install -d -m 1777 "$T/out"
install -m 755 /usr/lib/stix/collect_vitals.sh "$T/collect_vitals.sh"
sha256sum /etc/passwd /etc/group /etc/shadow /etc/gshadow /etc/subuid /etc/subgid > "$T/off/before"
if grep -q '^STIX_ROLE=hub' /etc/default/stix; then echo STIX_ROLE=hub > "$T/stix"
else printf 'STIX_ROLE=node\nSTIX_HUB_HOST={HUB_WG}\n' > "$T/stix"; fi
: > "$T/node_key"
: > "$T/units"
: > "$T/root/etc/passwd"

# Stand-ins: which services there are, that Syncthing is installed (it is never started), an scp
# that keeps a node's report here instead of sending it to the hub, and a dd that writes down what
# the reader may do before it becomes the real one.
printf '%s\n' '#!/bin/bash' \
  'case "$*" in "show -p Id,LoadState,User,Group,ExecStart -- "*) cat /srv/webtest/units ;; *) exec /usr/bin/systemctl "$@" ;; esac' > "$T/bin/systemctl"
printf '%s\n' '#!/bin/bash' 'exit 1' > "$T/bin/syncthing"
printf '%s\n' '#!/bin/bash' 'cp -- "${@: -2:1}" /srv/webtest/hub/files/webtest.vitals' > "$T/bin/scp"
printf '%s\n' '#!/bin/bash' \
  '{ echo "$PWD $*"; id; grep -E "^(Uid|Gid|Groups|CapPrm|CapEff|NoNewPrivs):" "/proc/$$/status"; } > "/srv/webtest/out/$(id -un).$$"' \
  'if [ -e /srv/webtest/stop ] && [ "$(id -un)" = webt02 ]; then kill -STOP $$; fi' \
  'exec /usr/bin/dd "$@"' > "$T/spy/dd"
chmod 755 "$T"/bin/* "$T"/spy/*

CLEAN=$T/bin:/usr/sbin:/usr/bin:/sbin:/bin
SETTINGS=(STIX_CONFIG=$T/stix STIX_STATE_DIR=$T/state STIX_HUB_DIR=$T/hub/files STIX_LOCK=$T/lock STIX_APPS_DIR=$T/apps
  STIX_NODE_KEY=$T/node_key
  STIX_WEB_ROOT=$T/root STIX_WEB_LIST=$T/root/etc/stix/web_addresses STIX_HOSTNAME=webtest)
run() { env -i PATH="$CLEAN" "${SETTINGS[@]}" bash "$T/collect_vitals.sh"; echo "exit $?"; }
spy() { mkdir -p "$T/off/out"; mv "$T"/out/* "$T/off/out/" 2>/dev/null; env -i PATH="$T/spy:$CLEAN" "${SETTINGS[@]}" bash "$T/collect_vitals.sh"; echo "exit $?"; }
# The web pages in the report, one a line: name | address | note
show() { awk -F= 'function out() { if (n != "") print n " | " a " | " t } /^web_[0-9]+_name=/ { out(); n = $2; a = t = "" }
  /^web_[0-9]+_addr=/ { a = $2 } /^web_[0-9]+_note=/ { t = $2 } END { out() }' "$T/hub/files/webtest.vitals"; }
# account NAME: a real account without a login, and its made-up home
account() {
  useradd -U -M -d /nonexistent -s /usr/sbin/nologin "$1"
  install -d -o "$1" -g "$1" -m 700 "$T/root/home/$1"
  getent passwd "$1" | awk -F: -v OFS=: '{ $6 = "/home/" $1; print }' >> "$T/root/etc/passwd"
}
# settings NAME PORT: made-up settings of Syncthing in that home, which only that account can read
settings() {
  local d="$T/root/home/$1/.config"
  install -d -o "$1" -g "$(id -g "$1")" -m 700 "$d" "$d/syncthing"
  printf '<configuration><gui enabled="true" tls="false">\n<address>0.0.0.0:%s</address></gui></configuration>\n' "$2" > "$d/syncthing/config.xml"
  chown "$1:$(id -g "$1")" "$d/syncthing/config.xml"; chmod 600 "$d/syncthing/config.xml"
}
# unit NAME ACCOUNT ARGUMENTS
unit() { printf 'Id=%s\nLoadState=loaded\nUser=%s\nGroup=\nExecStart={ path=/usr/bin/x ; argv[]=/usr/bin/x %s ; }\n\n' "$1" "$2" "$3" >> "$T/units"; }
for n in 01 02 03; do account "webt$n"; settings "webt$n" "84$n"; done
run
if grep -q hub "$T/stix"; then OWN=$(awk -F'[= ]' '/^ips=/ { print $2 }' "$T/hub/files/webtest.vitals")
else OWN=$(ip -o route get {HUB_WG} | grep -o 'src [^ ]*' | cut -d' ' -f2); fi
echo "this machine: $OWN"; show
```

Go on when it says `same`, then `exit 0` and nothing else from the run, then `Syncthing (webt01) | http://OWN:8401 | ` and the same for 02 and 03. OWN is the address after `this machine:`: on the hub the first one of the report's `ips=` line, on a node the one with which it reaches the hub. In every step up to W.10, a run that prints anything but `exit 0` fails.

#### W.1 · WP-01 · What the reader may do

```bash
groupadd webt_extra; usermod -aG webt_extra webt01
id webt01
spy; tail -n +1 "$T"/out/webt*
```

Pass when: three files. Each has the `uid` and `gid` of its own account, and after `groups=` only its own group: not `webt_extra`, which `id webt01` does show. `Uid` and `Gid` have that number four times, `Groups` is empty, `CapPrm` and `CapEff` are only zeros, `NoNewPrivs` is 1.

**Put back:** `gpasswd -d webt01 webt_extra` (the group stays for W.3).

#### W.2 · WP-02 · Settings that belong to somebody else

```bash
C=$T/root/home/webt01/.config/syncthing/config.xml; O=$T/root/home/webt02/.config/syncthing/config.xml
mv "$C" "$T/off/config01"
ln "$O" "$C";          ls -l "$C"; run; show; mv "$C" "$T/off/hard"
ln -s "$O" "$C";       ls -l "$C"; run; show; mv "$C" "$T/off/soft"
ln -s /etc/shadow "$C"; ls -l "$C"; run; show; mv "$C" "$T/off/shadow"
```

Pass when, all three times: `Syncthing (webt01) |  | unknown`, never port 8402; webt02 and webt03 as before.

**Put back:** `mv "$T/off/config01" "$C"; run; show` gives port 8401 again.

#### W.3 · WP-03 · Only the main group of a service's account

```bash
useradd -r -U -M -d /nonexistent -s /usr/sbin/nologin webt_git
printf '[server]\nHTTP_PORT = 3999\n' > "$T/root/etc/forgejo/app.ini"
unit forgejo.service webt_git "web --config /etc/forgejo/app.ini"
group() { chgrp "$1" "$T/root/etc/forgejo" "$T/root/etc/forgejo/app.ini"; chmod 750 "$T/root/etc/forgejo"; chmod 640 "$T/root/etc/forgejo/app.ini"; ls -ld "$T/root/etc/forgejo" "$T/root/etc/forgejo/app.ini"; }
group webt_git; spy; show | grep Forgejo; grep -l app.ini "$T"/out/*
usermod -aG webt_extra webt_git
group webt_extra; run; show | grep Forgejo
group root; run; show | grep Forgejo
```

Pass when: first `Forgejo | http://OWN:3999 | `, and the only file with `app.ini` in it is that of `webt_git`. Then twice `Forgejo |  | unknown`: another group of the account doesn't count, and root doesn't read it in its place.

**Put back:** `group webt_git; gpasswd -d webt_git webt_extra; groupdel webt_extra`. The account stays for W.6.

#### W.4 · WP-04 · A service that runs as root, with a loose folder

```bash
echo 'Listen localhost:631' > "$T/root/etc/cups/cupsd.conf"
unit cups.service "" -l
run; show | grep CUPS
chmod g+w "$T/root/etc/cups"; run; show | grep CUPS; chmod g-w "$T/root/etc/cups"
chmod o+w "$T/root/etc"; run; show | grep CUPS; chmod o-w "$T/root/etc"
run; show | grep CUPS
```

Pass when: `CUPS | http://localhost:631 | local`, twice `CUPS |  | unknown`, then the first again.

**Put back:** nothing; the steps undo it themselves.

#### W.5 · WP-05 · The list by hand, and the journal

```bash
L=$T/root/etc/stix/web_addresses; sleep 1; FROM=$(date '+%F %T')
told() { journalctl --sync; journalctl -q -t stix --since "$FROM" -o cat | grep -F "$L"; }
twice() { run; run; show | grep 'Webt page'; echo "in the journal: $(told | wc -l)"; }
echo 'Webt page = http://10.0.0.7' > "$L"; cp "$L" "$T/off/good"; twice
echo 'Webt bad = http://ann:webtpass@10.0.0.7' >> "$L"; twice
chmod g+w "$L"; twice
mv "$L" "$T/off/list"; chmod g-w "$T/off/list"; ln -s "$T/off/list" "$L"; twice
mv "$L" "$T/off/link"; cp "$T/off/good" "$L"; chmod g+w "$T/root/etc/stix"; twice
chmod g-w "$T/root/etc/stix"; twice
told; told | grep -c webtpass
```

Pass when, for the six in turn:

| List | `Webt page \| http://10.0.0.7 \| hand` | In the journal |
| --- | --- | --- |
| good | shown | 0 |
| with a bad second line | shown | 1 |
| writable by the group | not shown | 2 |
| a link | not shown | 3 |
| in a loose folder | not shown | 4 |
| folder put right | shown | 4 |

The first line in the journal ends in `line 2: address with a user name or password`, the other three have `ignored:` and a reason. The last command prints 0: the text of a line is never told.

Then `hide`, and an entry that takes the place of one that stix found:

```bash
printf 'cups = hide\nSyncthing (webt01) = http://10.0.0.7/sync\n' > "$L"; run; show; told | wc -l
```

Pass when: no line for CUPS, `Syncthing (webt01) | http://10.0.0.7/sync | hand`, everything else as before, and still 4 lines in the journal.

**Put back:** `mv "$L" "$T/off/list_last"`. The four journal lines stay.

#### W.6 · WP-06 · A second name for a number

Two accounts with `useradd -o`; the second one has root's number for as long as this step takes. Neither has a password or a login. `-l` keeps root's last login as it is. Have the second root shell open.

```bash
useradd -o -l -u "$(id -u webt01)" -g "$(id -g webt01)" -M -d /nonexistent -s /usr/sbin/nologin webt_twin
install -d -o webt01 -g webt01 -m 700 "$T/root/home/webt_twin"
cp "$T/root/etc/passwd" "$T/off/passwd6"
echo "webt_twin:x:$(id -u webt01):$(id -g webt01)::/home/webt_twin:/usr/sbin/nologin" >> "$T/root/etc/passwd"
settings webt_twin 8499
run; show | grep -E 'webt01|twin'

cp "$T/units" "$T/off/units6"
useradd -o -l -u 0 -g "$(id -g webt01)" -M -d /nonexistent -s /usr/sbin/nologin webt_zero
sed -i 's/^User=webt_git/User=webt_zero/' "$T/units"
chown root:root "$T/root/etc/forgejo/app.ini"; chmod 600 "$T/root/etc/forgejo/app.ini"
echo 'webt_zero:x:0:0::/home/webt01:/usr/sbin/nologin' >> "$T/root/etc/passwd"
spy; show | grep -E 'Forgejo|zero'; grep -l app.ini "$T"/out/*
userdel -f webt_zero
```

Pass when: `Syncthing (webt01)` with port 8401 and `Syncthing (webt_twin)` with 8499. Then `Forgejo |  | unknown`, no line with `zero`, and no file with `app.ini` in it: root could have read it, and nobody did.

**Put back, at once:**

```bash
userdel webt_twin
awk -F: '$3 == 0' /etc/passwd; getent passwd webt_zero webt_twin     # only root's line
cp "$T/off/passwd6" "$T/root/etc/passwd"; cp "$T/off/units6" "$T/units"
chown root:webt_git "$T/root/etc/forgejo/app.ini"; chmod 640 "$T/root/etc/forgejo/app.ini"
```

If `webt_zero` is still there, `userdel -f webt_zero` again (never with `-r`), and `vipw` as the last way.

#### W.7 · WP-07 · A reader that is stopped from its own account

```bash
time spy
touch "$T/stop"; time spy; show; pgrep -a -u webt02; mv "$T/stop" "$T/off/stop"
```

Pass when: `Syncthing (webt02) |  | unknown`; webt01 and webt03 with their ports, Forgejo and CUPS as before; the second run takes at most 3 seconds more than the first; `pgrep` finds nothing.

**Put back:** nothing; the last command does it. If `pgrep` did find something: `pkill -KILL -u webt02`.

#### W.8 · WP-08 · More than 20 accounts, and the time

```bash
cp "$T/root/etc/passwd" "$T/off/passwd8"; mv "$T/units" "$T/off/units8"; : > "$T/units"
for n in $(seq -w 04 25); do account "webt$n"; settings "webt$n" "84$n"; done
wc -l < "$T/root/etc/passwd"
time run; show; show | wc -l
cp "$T/root/etc/passwd" "$T/off/passwd25"; : > "$T/root/etc/passwd"; time run; show | wc -l
```

Pass when: 25 accounts, 20 lines, `webt01` to `webt20`, all with their ports; without accounts 0 lines. The first run takes at most 3 seconds more than the second. Please report both times.

**Put back:**

```bash
for n in $(seq -w 04 25); do userdel "webt$n"; mv "$T/root/home/webt$n" "$T/off/"; done
cp "$T/off/passwd8" "$T/root/etc/passwd"; cp "$T/off/units8" "$T/units"
```

#### W.9 · WP-09 · A dead network home, and an automount

A FUSE file system whose program is stopped stands in for a dead server: everything that touches it hangs. The homes of webt02 and webt03 become links to such places.

```bash
mkdir "$T/net/auto" "$T/net/dead" "$T/net/src"
mv "$T/root/home/webt02" "$T/off/home02"; ln -s "$T/net/auto" "$T/root/home/webt02"
mv "$T/root/home/webt03" "$T/off/home03"; ln -s "$T/net/dead" "$T/root/home/webt03"
cp -a "$T/off/home03/.config" "$T/net/src/"; chown webt03:webt03 "$T/net/src"

U=/run/systemd/system/srv-webtest-net-auto
printf '[Mount]\nWhat=tmpfs\nWhere=%s\nType=tmpfs\n' "$T/net/auto" > "$U.mount"
printf '[Automount]\nWhere=%s\n' "$T/net/auto" > "$U.automount"
systemctl daemon-reload; systemctl start srv-webtest-net-auto.automount

dpkg-query -W -f='${binary:Package}\n' | sort > "$T/off/packages"
type bindfs || NEEDRESTART_MODE=l apt-get install -y --no-install-recommends bindfs
bindfs -f "$T/net/src" "$T/net/dead" & FUSE=$!
sleep 2; ls -A "$T/net/dead"; kill -STOP "$FUSE"
grep " $T/net/" /proc/self/mounts

time run; show
grep " $T/net/" /proc/self/mounts; systemctl is-active srv-webtest-net-auto.mount
grep probes_hung "$T/hub/files/webtest.vitals"

timeout -s KILL 3 ls "$T/net/dead"; echo "the dead one: $?"
ls "$T/net/auto"; systemctl is-active srv-webtest-net-auto.mount
```

Pass when: the same two lines of mounts before and after the run, one `autofs` and one whose type starts with `fuse`, and `inactive`: the run mounted nothing. `show` has webt01, Forgejo and CUPS, and no webt02 or webt03. The run takes no longer than the first one in W.7, give or take 1 second. The last two lines show that the traps were real: `124` for the dead one (Ubuntu 26.04's `timeout` gives that after a KILL too; another one gives 137), and `active` once `ls` has touched the automount. If there is a `probes_hung` line, it comes from another part of the collector: a finding of its own, please report it.

**Put back:**

```bash
kill -CONT "$FUSE"; umount "$T/net/dead"; wait "$FUSE"
systemctl stop srv-webtest-net-auto.automount srv-webtest-net-auto.mount
mv "$U.mount" "$U.automount" "$T/off/"; systemctl daemon-reload
grep " $T/" /proc/self/mounts       # nothing
dpkg-query -W -f='${binary:Package}\n' | sort | comm -13 "$T/off/packages" - > "$T/off/added"; cat "$T/off/added"
[ ! -s "$T/off/added" ] || xargs apt-get purge -y < "$T/off/added"
mv "$T/root/home/webt02" "$T/off/link02"; mv "$T/off/home02" "$T/root/home/webt02"
mv "$T/root/home/webt03" "$T/off/link03"; mv "$T/off/home03" "$T/root/home/webt03"
```

`added` must have only `bindfs` and libraries that it brought; check that before the purge.

#### W.10 · WP-10 · From cron

```bash
run; show > "$T/off/by_hand"; mv "$T/hub/files/webtest.vitals" "$T/off/report"
ls -l /var/mail/webt01; sleep 1; FROM=$(date '+%F %T')
{ echo MAILTO=webt01; echo "PATH=$CLEAN"; printf '%s\n' "${SETTINGS[@]}"; echo "* * * * * root bash $T/collect_vitals.sh"; } > "$T/off/cron"
install -m 644 "$T/off/cron" /etc/cron.d/webtest
sleep 150; mv /etc/cron.d/webtest "$T/off/cron_used"
show | diff - "$T/off/by_hand" && echo same
ls -l /var/mail/webt01
journalctl --sync; journalctl -q --since "$FROM" | grep -c 'CMD (bash /srv/webtest/collect_vitals.sh)'
journalctl -q --since "$FROM" -t setpriv -t runuser; journalctl -q --since "$FROM" _COMM=setpriv
journalctl -q --since "$FROM" | grep -E 'No MTA|srv/webtest' | grep -v 'CMD (bash'
```

Pass when: `same`; 2 or 3 runs; no file `/var/mail/webt01` before or after; the last two lines of commands print nothing.

**Put back:** `ls /etc/cron.d/webtest` finds nothing, the fifth line moved it away.

#### After W.10

```bash
pgrep -a -f /srv/webtest; grep ' /srv/webtest' /proc/self/mounts     # nothing
for u in webt01 webt02 webt03 webt_git; do userdel "$u"; done
getent passwd | grep ^webt; getent group | grep ^webt                # nothing
sha256sum -c "$T/off/before"
```

Pass when: six times `OK`: the lists of accounts and groups are as they were. If one isn't, look at the difference before going on. Then, and only when the second command found no mounts: `rm -r --one-file-system /srv/webtest`.

#### W.11 · WP-11 · A server's own list (`{SERVER1}`, `{CLIENT}`)

`deliver` is the one from "Additions after 0.1.4", `FP` the hub's fingerprint from 3.3.

```bash
L=/etc/stix/web_addresses; ls -l "$L"      # must not be there; stop if it is
FROM=$(date '+%F %T')
told() { sudo journalctl --sync; sudo journalctl -q -t stix --since "$FROM" -o cat | grep -F "$L"; }
printf '%s\n' '# stixtest' 'Router = http://10.0.0.1/login' 'Wrong = http://ann:webtpass@10.0.0.1' | sudo tee "$L" > /dev/null
sudo chmod 644 "$L"; deliver; deliver; told
sudo stix setup node --hub {HUB_WG} --admin ubuntu --fingerprint "$FP" > /tmp/stixtest-setup 2>&1; echo "rc=$?"
grep -F "$L" /tmp/stixtest-setup; told | wc -l; { told; cat /tmp/stixtest-setup; } | grep -c webtpass
```

On `{CLIENT}`: `stix web {SERVER1_HOST}; echo "rc=$?"`.

Pass when:

- each `deliver` prints only `rc=0`: nothing that cron would mail;
- `told` is one line, ending in `/etc/stix/web_addresses: line 3: address with a user name or password`, and there is still only one after both deliveries and the setup;
- the setup ends with `rc=0` and has the line `/etc/stix/web_addresses: line 3: address with a user name or password (line skipped)`;
- the last count is 0: the text of the line is never told;
- on the client one line, `rc=0`: `{SERVER1_HOST}  Router  http://10.0.0.1/login  reported DATE TIME  added by hand`.

**Put back:** `sudo rm /etc/stix/web_addresses /tmp/stixtest-setup; deliver`; on the client `stix web {SERVER1_HOST}` says `no web pages reported by {SERVER1_HOST}`. The journal line stays.

#### W.12 · WP-12 · What `stix web` prints (`{HUB}`, `{CLIENT}`)

A report with every kind of entry. On `{HUB}`, after a fresh `deliver` on `{SERVER2}`:

```bash
D=/var/server-status/files
long=https://photos.example.org/$(printf 'albums/%.0s' $(seq 20))
{ sudo sed '/^end=1$/d; /^web_/d' $D/{SERVER2_HOST}.vitals
  printf '%s\n' web_1_name=Forgejo web_1_addr=http://{SERVER2_WG}:3000 \
    web_2_name=CUPS web_2_addr=http://localhost:631 web_2_note=local \
    'web_3_name=Syncthing (ann)' web_3_addr=http://{SERVER2_WG}:8384 \
    'web_4_name=Open WebUI' web_4_addr= web_4_note=unknown \
    web_5_name=Photos "web_5_addr=$long" web_5_note=hand
  for n in $(seq 6 21); do printf '%s\n' "web_${n}_name=Page $n" "web_${n}_addr=http://{SERVER2_WG}:$((9000 + n))"; done
  echo end=1
} > /tmp/stixtest-web.vitals
sudo install -o vitals -g vitals -m 640 /tmp/stixtest-web.vitals $D/fake-web.vitals; rm /tmp/stixtest-web.vitals
```

On `{CLIENT}`:

```bash
w() { stix web "$@"; echo "rc=$?"; }
w; w fake-web; w {SERVER2_HOST}
```

Pass when `w fake-web` prints 20 lines and `rc=0`: first these five, each with the date and time of the copy in place of DATE TIME, and the columns aligned (compare the words, not the spacing):

```
fake-web  Forgejo  http://{SERVER2_WG}:3000  reported DATE TIME
fake-web  CUPS  http://localhost:631  reported DATE TIME  this machine only
fake-web  Syncthing (ann)  http://{SERVER2_WG}:8384  reported DATE TIME
fake-web  Open WebUI  port unknown  reported DATE TIME
fake-web  Photos  https://photos.example.org/albums/…  reported DATE TIME  added by hand
```

Then `Page 6` to `Page 20`, with ports 9006 to 9020. There is no `Page 21`: 20 is the most. The address of `Photos` is there whole, all 20 times `albums/`. `w` alone has the same lines, and those of any other server that reports pages. `w {SERVER2_HOST}` says `no web pages reported by {SERVER2_HOST}`, `rc=0`.

#### W.13 · WP-13 · Its exit codes, and that it leaves no trace (`{CLIENT}`)

`fake-web` from W.12 is still there. On `{HUB}`, a problem that no check has seen yet:

```bash
sudo sed 's/^root_pct=.*/root_pct=93/' $D/fake-web.vitals > /tmp/stixtest-web.vitals
sudo install -o vitals -g vitals -m 640 /tmp/stixtest-web.vitals $D/fake-web.vitals; rm /tmp/stixtest-web.vitals
```

On `{CLIENT}`, in one session:

```bash
C=~/.config/stix/config; cp -p "$C" ~/stix-config.bak-stixtest
sums() { (cd ~; find .cache/stix .local/state/stix -type f ! -name .lock -exec md5sum {} + | sort -k 2); }
sums > /tmp/stixtest-sums
echo "== a problem"; w fake-web
echo "== no such server"; w nosuch
echo "== wrong use"; w one two 2>&1 | sed -n '1p;$p'; w -x 2>&1 | sed -n '1p;$p'
sums | diff /tmp/stixtest-sums - && echo same
st > /dev/null; sums > /tmp/stixtest-sums         # now a check has it in the cache
sed -i 's/^hub=.*/hub={WG_NET}.250/' "$C"; echo "== hub away"; w fake-web
mv "$C" ~/stix-config.away; echo "== not set up"; w
mv ~/stix-config.bak-stixtest "$C"; rm ~/stix-config.away
sums | diff /tmp/stixtest-sums - && echo same
st; rm /tmp/stixtest-sums
```

Pass when:

- a problem: the list, `rc=0`, and nothing about the disk;
- no such server: `stix: no readable report from a server named nosuch`, `rc=1`;
- wrong use, both times: `stix: web takes the name of one server, or nothing`, `rc=2`;
- hub away: a line that starts with `stix: hub unreachable:` and ends in `; the web pages are those of the last reports`, then the list, `rc=1`;
- not set up: `could not check`, `rc=3`;
- `same` both times: no line in the problem log, and nothing in the cache changed;
- the last `st` has `DISK  fake-web  root disk 93% full`, `rc=1`: only a check says so.

#### W.14 · WP-14 · The pane "Web pages" (`{CLIENT}`)

`fake-web` is still there. `start`, `k` and `show` are from phase 5. Select it in the Servers pane with `k Down` until the `▶` stands on it.

```bash
start 120 60; k Tab; k Down; show        # more Down as needed
k Enter; show
start 120 36; k Tab; k Down; k Enter; show; k PageDown; show
```

Then `k Escape`, select `{SERVER2_HOST}`, `k Enter`, `show`, `k q`.

Pass when, on the page of `fake-web`, below all the readings and as wide as the screen, there is a pane `Web pages` with `reported DATE TIME` at the right end of its title's line, the same time as `Last report`, and in it:

- `Forgejo` with its address and nothing after it, and `Syncthing (ann)` the same;
- `CUPS`, `http://localhost:631`, `this machine only`;
- `Open WebUI`, `— port unknown`;
- `Photos` on one line: `https://photos.example.org/albums/…` cut at the end with a `…`, and no note, because there is no room for it;
- `Page 6` to `Page 20`.

At 120x36 the page is higher than the screen: the last row counts the lines that don't show, and `PageDown` brings the end of the pane. The page of `{SERVER2_HOST}`, which reports no web pages, has no such pane.

Then the same page of a server that is offline. On `{HUB}`: `sudo touch -d '-40 min' $D/fake-web.vitals`; at once on `{CLIENT}`, where it now stands after the servers that are fresh:

```bash
start 120 60; k Tab; k Down; k Enter; show; tmux capture-pane -e -p -t stix; k q     # more Down as needed
```

Pass when the pane is still there with the older time, and its text has the same grey as the readings above it.

**Put back:** on `{HUB}`, `sudo rm /var/server-status/files/fake-web.vitals`; on `{CLIENT}`, `st`: nothing about `fake-web`.

### Still to be tested

The run as root on the test hub (W.1 to W.10) did not cover these. Nor has anybody run W.11 to W.14 on the testbed yet.

| What | Step |
|---|---|
| A server that isn't the hub | W.15 |
| Ubuntu 26.10 | W.16 |
| Real settings of CUPS | W.17 |
| Real settings of Syncthing 1.x, from Ubuntu's own package | W.17a |
| Real settings of Syncthing 2.x, from Syncthing's own package source | W.17b |
| Real settings of Forgejo, Jellyfin and Open WebUI | none yet, see below |
| A real network file system (NFS) | W.18 |

**Forgejo, Jellyfin and Open WebUI:** stix looks for the services `forgejo.service` and `jellyfin.service` and for the snap `open-webui`. Ubuntu's apt has none of the three, and the snap is too much for these small VMs. Don't install them from elsewhere. Report the three as SKIP. They were checked once by hand on real installs on 27 December 2026, read-only: see `Vitalstatistix/2026-12-27_web_pages_real_installs/REPORT.md` in the `odofad/test-evidence` repo.

**Other install forms:** stix recognises Forgejo, Jellyfin, Syncthing and CUPS as Ubuntu (`.deb`) packages, and Open WebUI as a snap. Any other form (a Forgejo snap, a container, a manual install) that is not listed, or shows `port unknown`, is not a failure: the admin adds it to the server's own list, as in W.11.

#### W.15 · WP-15 · As root on a server that isn't the hub (`{SERVER1}`)

The set-up block and W.1 to W.10 again. A stand-in for `scp` keeps the report on the machine, so nothing reaches the hub. Pass as there; OWN is `{SERVER1_WG}`. Then "After W.10".

#### W.16 · WP-16 · As root on Ubuntu 26.10 (`{INTERIM}`)

As W.15; OWN is `{INTERIM_WG}`. This VM has no clean backup, so do each "Put back" straight after its step, and don't leave before "After W.10" has six times `OK`. In W.9, `124` or `137` are both right; report which.

#### W.17 · WP-17 · Real settings of CUPS (`{SERVER1}`, then `{INTERIM}`)

With Ubuntu's own package.

```bash
ls -l /etc/stix/web_addresses; dpkg -s cups-daemon | grep Status           # must find neither; stop if one is there
dpkg-query -W -f='${binary:Package}\n' | sort > ~/stixtest-packages
sudo NEEDRESTART_MODE=l apt-get install -y --no-install-recommends cups; ss -Hltn 'sport = :631'
deliver                                                                   # 1: as installed
echo 'CUPS = hide' | sudo tee /etc/stix/web_addresses; sudo chmod 644 /etc/stix/web_addresses; deliver   # 2: hidden
sudo mv /etc/stix/web_addresses ~/stixtest-list; deliver                  # 3: and shown again
```

After each `deliver`, on `{CLIENT}`: `stix web {SERVER1_HOST}` (or `{INTERIM_HOST}`). Pass when each `deliver` prints only `rc=0`, and the client shows `CUPS  http://localhost:631` with `this machine only`; then no CUPS; then the first again.

**Put back:** `dpkg-query -W -f='${binary:Package}\n' | sort | comm -13 ~/stixtest-packages - > ~/stixtest-added; cat ~/stixtest-added`. When the list has only `cups` and what it brought: `xargs -r sudo NEEDRESTART_MODE=l apt-get purge -y < ~/stixtest-added; rm ~/stixtest-*; deliver`. List any account or folder that the package left.

#### Which Syncthing is there (before W.17a and W.17b)

On `{SERVER1}` and `{INTERIM}`, before anything is installed; quote it in the report:

```bash
command -v syncthing && syncthing --version; apt-cache policy syncthing
```

- **1.x from Ubuntu's archive:** use it as it is for W.17a.
- **2.x:** use it as it is for W.17b, and report where it is from.
- **None:** install Ubuntu's own with `sudo NEEDRESTART_MODE=l apt-get install -y --no-install-recommends syncthing`, after `dpkg-query -W -f='${binary:Package}\n' | sort > ~/stixtest-packages`. It is for W.17a, or for W.17b if it is a 2.x.
- The other version comes from another package source, or takes the place of the one that is there. Add it only where the owner's rules for that VM allow it, and never on your own judgement. Otherwise that case is **not run**, not failed: say so, with the reason.

Never start or stop a Syncthing, and leave the settings of other accounts alone. The steps use an account of their own, `stixsync`. Syncthing only makes its settings there.

#### W.17a · WP-17a · Syncthing 1.x from Ubuntu's own package (`{SERVER1}`)

Ubuntu 26.04 has 1.29. The collector knows two places for the settings and takes the first that has them: `~/.config/syncthing/config.xml`, then `~/.local/state/syncthing/config.xml`. The steps use the place that this version takes itself, then the other one, then both. Do it in one session.

```bash
syncthing --version
getent passwd stixsync; ls -d /home/stixsync                              # must find neither; stop if one is there
sudo useradd -U -m -s /usr/sbin/nologin stixsync; SH=/home/stixsync
as() { sudo -u stixsync env HOME=$SH "$@"; }
address() { as sed -i -E "s#<address>[0-9.]+:[0-9]+</address>#<address>$2</address>#" "$SH/$1/syncthing/config.xml"; }
as syncthing generate > /dev/null 2>&1; echo "rc=$?"; as find $SH -name config.xml
if as test -e $SH/.config/syncthing/config.xml; then OWN=.config OTHER=.local/state; else OWN=.local/state OTHER=.config; fi; echo "its own place: $OWN"
address $OWN 127.0.0.1:8391; deliver                                      # 1: only this machine
address $OWN 0.0.0.0:8391; deliver                                        # 2: all addresses
as mkdir -p $SH/$OTHER; as mv $SH/$OWN/syncthing $SH/$OTHER/; deliver     # 3: in the other place
as cp -a $SH/$OTHER/syncthing $SH/$OWN/
address .config 0.0.0.0:8392; address .local/state 0.0.0.0:8393; deliver  # 4: in both
```

After each `deliver`, on `{CLIENT}`: `stix web {SERVER1_HOST}` (or `{INTERIM_HOST}`).

Pass when `rc=0` and one `config.xml` after `generate`, each `deliver` prints only `rc=0`, and the client shows one line for `Syncthing (stixsync)`:

1. `http://127.0.0.1:8391`, `this machine only`;
2. `http://{SERVER1_WG}:8391` without a note (`{INTERIM_WG}` on `{INTERIM}`);
3. the same as 2;
4. port 8392, the one in `.config`; never 8393.

A Syncthing of another account on that VM may be listed too. Report the version and its own place.

**Put back**, on `{SERVER1}` only after W.17b and W.18, which use this account: `sudo userdel -r stixsync; deliver`. If the steps installed Syncthing: `dpkg-query -W -f='${binary:Package}\n' | sort | comm -13 ~/stixtest-packages - > ~/stixtest-added; cat ~/stixtest-added`, and when the list has only `syncthing` and what it brought, `xargs -r sudo NEEDRESTART_MODE=l apt-get purge -y < ~/stixtest-added; rm ~/stixtest-*`.

#### W.17b · WP-17b · Syncthing 2.x from Syncthing's own package source (`{SERVER1}`, `{INTERIM}`)

As on the real installs that were checked by hand. Only with a 2.x that is there already, or where the owner's rules for that VM allow this package source; otherwise report it as **not run**. If `{INTERIM}` has a 2.x from Ubuntu's archive, run it with that one and say so: the version is covered then, the package source isn't.

If the account `stixsync` is left from W.17a, `sudo userdel -r stixsync` first, so that this version makes its own settings. Then the block of W.17a. Pass as there, and `syncthing --version` says `v2.`

**Put back:** as in W.17a. If you added the package source, remove it and its key too, run `sudo apt-get update`, and put back the Syncthing that was there before, in its version.

#### W.18 · WP-18 · A home on real NFS (`{SERVER2}` serves, `{SERVER1}` mounts)

After W.17a or W.17b on `{SERVER1}`, with that Syncthing and the account `stixsync` still there. On `{SERVER2}`:

```bash
dpkg-query -W -f='${binary:Package}\n' | sort > ~/stixtest-packages
sudo NEEDRESTART_MODE=l apt-get install -y --no-install-recommends nfs-kernel-server
sudo install -d /srv/stixtest-nfs; sudo mkdir -p /etc/exports.d
echo '/srv/stixtest-nfs {SERVER1_WG}(rw,no_subtree_check,no_root_squash)' | sudo tee /etc/exports.d/stixtest.exports
sudo exportfs -ra; sudo exportfs -v
```

On `{SERVER1}`:

```bash
dpkg-query -W -f='${binary:Package}\n' | sort > ~/stixtest-packages18
sudo NEEDRESTART_MODE=l apt-get install -y --no-install-recommends nfs-common
sudo mkdir /mnt/stixtest; sudo mount -t nfs {SERVER2_WG}:/srv/stixtest-nfs /mnt/stixtest; findmnt /mnt/stixtest
sudo useradd -U -M -d /mnt/stixtest/home -s /usr/sbin/nologin stixtest
sudo install -d -o stixtest -g stixtest -m 700 /mnt/stixtest/home
sudo -u stixtest env HOME=/mnt/stixtest/home syncthing generate > /dev/null 2>&1; echo "rc=$?"
sudo find /mnt/stixtest/home -name config.xml
time deliver
```

On `{CLIENT}`, `stix web {SERVER1_HOST}`. Then on `{SERVER2}`: `sudo systemctl stop nfs-server`. On `{SERVER1}`:

```bash
sudo timeout -s KILL 5 ls /mnt/stixtest/home; echo "the dead one: $?"
time deliver
```

On `{CLIENT}`: `stix web {SERVER1_HOST}; st`.

Pass when, both times, `deliver` prints only `rc=0`, and the client lists `Syncthing (stixsync)` and never `Syncthing (stixtest)`; the second `deliver` takes no longer than the first, give or take 1 second; and `st` has no CHECK line. The dead one must be `124` or `137`; if it lists the folder instead, wait a minute and do that block again. A CHECK line would come from another part of the collector: a finding of its own, please report it.

An account whose home is there is added by hand, so also, still with the dead server: `echo 'Syncthing (stixtest) = http://{SERVER1_WG}:8385' | sudo tee /etc/stix/web_addresses; sudo chmod 644 /etc/stix/web_addresses; deliver`, and the client lists it as `added by hand`.

**Put back:** on `{SERVER2}`, `sudo systemctl start nfs-server`. On `{SERVER1}`:

```bash
sudo rm /etc/stix/web_addresses; sudo umount /mnt/stixtest && sudo rmdir /mnt/stixtest; sudo userdel stixtest
dpkg-query -W -f='${binary:Package}\n' | sort | comm -13 ~/stixtest-packages18 - > ~/stixtest-added; cat ~/stixtest-added
```

When the list has only `nfs-common` and what it brought: `xargs -r sudo NEEDRESTART_MODE=l apt-get purge -y < ~/stixtest-added`. Then "Put back" of W.17a there. On `{SERVER2}`, once the other side has unmounted it:

```bash
sudo rm /etc/exports.d/stixtest.exports; sudo exportfs -ra; sudo rm -r /srv/stixtest-nfs
dpkg-query -W -f='${binary:Package}\n' | sort | comm -13 ~/stixtest-packages - > ~/stixtest-added; cat ~/stixtest-added
```

When the list has only `nfs-kernel-server` and what it brought: `xargs -r sudo NEEDRESTART_MODE=l apt-get purge -y < ~/stixtest-added; rm ~/stixtest-*`.

Write `<YYYY-MM-DD>_web_pages_<commit>/REPORT.md`. List anything left on the machines: no `fake-web.vitals`, no `/etc/stix/web_addresses`, no `*stixtest*` file, no account or group `webt*`, `stixsync` or `stixtest`, and nothing under `/srv/webtest` should remain.

## Desktops and unknown readings

Run only when asked, on the state phase 3 leaves. Build all five VMs from the target commit with `scripts/install-from-git.sh`, the hub first. `{INTERIM}` must be a node of `{HUB}` (join it as in 3.8 if it isn't); DK-02 makes it the desktop, and "After DK-22" makes it a node again. Start with every server delivering and `stix status` on `{CLIENT}` saying `no problems`; note the server count.

A file is *reporting* while it is under 15 minutes old on the hub, so several steps wait. `k`, `show` and `start` are those of phase 5.

```bash
# {CLIENT}, as ubuntu
st()   { stix status; echo "rc=$?"; }
std()  { stix status --desktops; echo "rc=$?"; }
plog() { cat ~/.local/state/stix/problems.log; }
# {SERVER1} and {INTERIM}
deliver() { sudo /usr/lib/stix/collect_vitals.sh; echo "rc=$?"; }
# {HUB}
D=/var/desktop-status/files
```

#### K.1 · DK-01 · The desktops' side of the hub (`{HUB}`)

```bash
sudo sha256sum /etc/stix/authorized_keys/vitals
sudo stix setup hub; echo "rc=$?"; sudo stix setup hub; echo "rc=$?"
sudo stat -c '%n %U:%G %a' /var/desktop-status $D /etc/stix/authorized_keys/vitals-desktops
sudo sha256sum /etc/stix/authorized_keys/vitals
```

Pass when both runs give `rc=0`; the three lines are `root:vitals-desktops 750`, `vitals-desktops:vitals-desktops 750` and `root:root 644`; the two sums are alike.

#### K.2 · DK-02 · A server becomes a desktop (`{INTERIM}`, `{HUB}`)

On `{INTERIM}`: `sha256sum /etc/default/stix; sudo stix setup desktop --hub {HUB_WG}; echo "rc=$?"; sha256sum /etc/default/stix`.

Pass when it prints `This machine reports to {HUB_WG} as a server. To make it a desktop instead:`, the three commands (`sudo rm /etc/default/stix` here, `sudo stix hub forget {INTERIM_HOST} --server` on the hub, `sudo stix setup desktop --hub {HUB_WG}` here), then `stix: this machine is set up as a server, not a desktop; nothing was changed`, `rc=1`, and the two sums are alike.

Then do the three steps, the last as `sudo stix setup desktop --hub {HUB_WG} --fingerprint <hub fp> --no-ssh`, run the `add-key` line that it prints on `{HUB}`, and `deliver` on `{INTERIM}`. Check:

```bash
# {HUB}
sudo ls /var/server-status/files $D
sudo grep -c 'desktop-{INTERIM_HOST}' /etc/stix/authorized_keys/vitals-desktops /etc/stix/authorized_keys/vitals
# {INTERIM}
echo 'ls /files' | sudo sftp -b - -i /etc/stix/node_key -o IdentitiesOnly=yes -o StrictHostKeyChecking=yes \
  -o UserKnownHostsFile=/etc/stix/known_hosts vitals@{HUB_WG}; echo "rc=$?"
```

Pass when `deliver` gives `rc=0`; `{INTERIM_HOST}.vitals` is in the desktops' folder only; the counts are 1 and 0; and `vitals` answers `Permission denied (publickey)`, `rc=255`.

#### K.3 · DK-03 · The client reads the desktops (`{CLIENT}`)

```bash
cp -p ~/.config/stix/config ~/stix-config.bak-stixtest
sed -i '/^desktop_user=/d' ~/.config/stix/config
std
stix setup client --hub {HUB_WG} --fingerprint <hub fp>; echo "rc=$?"
grep '^desktop_user=' ~/.config/stix/config; std; st
```

Pass when the first `std` prints `stix: could not check: /home/ubuntu/.config/stix/config has no desktop_user= line, so this client reads no desktops; ` followed by `` `stix setup client` adds it once the hub has desktops `` and `rc=3`; after setup the line is `desktop_user=vitals-desktops`; `std` prints `no problems (1 desktop, 1 reporting)`, `rc=0`; and `st` has the server count noted at the start.

#### K.4 · DK-04 · A desktop's problem (`{INTERIM}`, `{CLIENT}`)

Keep a healthy copy for later first, on `{HUB}`: `sudo cp $D/{INTERIM_HOST}.vitals /var/tmp/stixtest-desk.vitals`.

On `{INTERIM}`: `sudo systemd-run --unit=stix-fail false; sleep 2; deliver`. Make five wrong-password logins to `{INTERIM}` from `{CLIENT}` as in D.9, then `deliver` again. Then:

```bash
echo 'Test page = http://{INTERIM_WG}:8080' | sudo tee /etc/stix/web_addresses; sudo chmod 644 /etc/stix/web_addresses; deliver
```

On `{CLIENT}`: `std; st; stix web {INTERIM_HOST}`.

Pass when `std` shows only `UNIT  {INTERIM_HOST}  stix-fail.service failed`, then `1 problem (1 desktop, 1 reporting)`, `rc=1`, with no LOGINS line although the file's `failed_logins` is 5 or more; `st` is `rc=0` with no line about `{INTERIM_HOST}`; and `stix web` lists `{INTERIM_HOST} (desktop)`, `Test page`, the address and `added by hand`. **Put back:** `sudo rm /etc/stix/web_addresses` on `{INTERIM}`.

#### K.5 · DK-05 · Ignored units (`{INTERIM}`)

```bash
printf 'stix-fail\n' | sudo tee /etc/stix/ignored_units; deliver
```

On `{HUB}`: `sudo grep -E '^failed_units(_ignored)?=' $D/{INTERIM_HOST}.vitals`. On `{CLIENT}`: `std`. Then on `{INTERIM}`: `sudo rm /etc/stix/ignored_units; deliver`, and `std` again.

Pass when the file has `failed_units_ignored=stix-fail.service` and `failed_units` does not name it, and `std` is `no problems (1 desktop, 1 reporting)`, `rc=0`; after the list is gone the UNIT line is back.

#### K.6 · DK-06 · Switched off with a problem (`{INTERIM}`, `{CLIENT}`)

The unit of DK-04 is still failed and listed. A second desktop keeps one reporting, so that the header can be seen: on `{HUB}`,

```bash
desk2() { sudo sed "s/^timestamp=.*/timestamp=$(date -u +%Y-%m-%dT%H:%M:%SZ)/" /var/tmp/stixtest-desk.vitals \
  | sudo install -o vitals-desktops -g vitals-desktops -m 640 /dev/stdin $D/desk2.vitals; }
desk2
```

On `{INTERIM}`: `sudo systemctl stop cron`. On `{CLIENT}`: `std` (both report). Wait 16 minutes, run `desk2` on the hub again, then on `{CLIENT}`: `std; grep -c 'resolved.UNIT.{INTERIM_HOST}' ~/.local/state/stix/problems.log; start 150 42; k 2; show`.

Pass when the second `std` is `no problems on reporting desktops; 1 silent with an open problem: {INTERIM_HOST} (2 desktops, 1 reporting)`, `rc=0`; the count is `0`; the top line has `Desktops ○ 1 silent with a problem` and no `✓`; the Problems pane says `No problems on desktops that are reporting.` and, at the bottom, `Only desktops that are reporting are listed here.` and `1 other had a problem when last seen: {INTERIM_HOST}`; the row of `{INTERIM_HOST}` says `○ last seen` with its time and `! 1 problem`. Select it (`k Tab`, `k Down`), `k Enter`, `show`: the page has `Problems when last seen` with the UNIT line. `k Escape`, `k q`.

Then on `{HUB}`: `sudo rm $D/desk2.vitals`, and on `{CLIENT}`: `std`. Pass when it says `No desktop is reporting now; 1 silent with an open problem: {INTERIM_HOST} (1 desktop, 0 reporting)`, `rc=0`.

#### K.7 · DK-07 · A new client, and the desktop back

On `{CLIENT}`: `mv ~/.local/state/stix/problems.log ~/stix-log.bak-stixtest; std; grep -c 'appeared.UNIT.{INTERIM_HOST}' ~/.local/state/stix/problems.log`, then `std` and the count again. Then on `{INTERIM}`: `sudo systemctl start cron; deliver`, on `{CLIENT}`: `std`; on `{INTERIM}`: `sudo systemctl reset-failed stix-fail.service; deliver`, on `{CLIENT}`: `std; grep -c 'resolved.UNIT.{INTERIM_HOST}' ~/.local/state/stix/problems.log`.

Pass when both first `std` name `{INTERIM_HOST}` as silent with a problem and both counts are `1`; with the desktop back the UNIT line is listed, `rc=1`, and the log has no second `appeared`; after the reset `std` is `rc=0` and the last count is `1`. **Put back:** `mv ~/stix-log.bak-stixtest ~/.local/state/stix/problems.log`.

#### K.8 · DK-08 · One name on both sides (`{HUB}`, `{CLIENT}`)

On `{HUB}`: `sudo install -o vitals-desktops -g vitals-desktops -m 640 /var/server-status/files/{SERVER2_HOST}.vitals $D/{SERVER2_HOST}.vitals`. On `{CLIENT}`: `st; std`. On `{HUB}`:

```bash
sudo stix hub forget {SERVER2_HOST}; echo "rc=$?"
sudo stix hub forget {SERVER2_HOST} --desktop; echo "rc=$?"
sudo ls /var/server-status/files $D
```

Pass when `st` has the server count unchanged and `std` counts 2 desktops, with no DUPLICATE on either side; the first `forget` prints `stix: a server and a desktop are called {SERVER2_HOST}; nothing was changed. Say which: ` followed by `` `sudo stix hub forget {SERVER2_HOST} --server` or `--desktop` `` and `rc=1`; the second prints `removed /var/desktop-status/files/{SERVER2_HOST}.vitals` and a line that no key `desktop-{SERVER2_HOST}` is left, `rc=0`; the server's file is still there.

#### K.9 · DK-09 · Expected, never reported (`{CLIENT}`)

`echo 'expect_desktop=ghostpc' >> ~/.config/stix/config; std; start 150 42; k 2; show`. Select `ghostpc` and `k Enter`; `show`; `k 1`; `show`; `k q`. Then `sed -i '/^expect_desktop=/d;/^desktop_user=/d' ~/.config/stix/config; start 150 42; k 2; show; k q`, and put the two lines back with `stix setup client` as in DK-03.

Pass when `std` is as without the line (`rc=0`, no problem); the desktops page has a row `ghostpc` with `never reported`; Enter opens nothing and the bottom line says `○ ghostpc never reported`; `1` shows the servers again; and without `desktop_user=` the key `2` does nothing, and there is no `Desktops` in the top line.

#### K.10 · DK-10 · Gone for 30 days (`{HUB}`, `{CLIENT}`)

On `{HUB}`, a file that is 31 days old, inside and out:

```bash
old=$(date -u -d '-31 days' +%Y-%m-%dT%H:%M:%SZ)
sudo sed "s/^timestamp=.*/timestamp=$old/" /var/tmp/stixtest-desk.vitals \
  | sudo install -o vitals-desktops -g vitals-desktops -m 640 /dev/stdin $D/desk3.vitals
sudo touch -d "$old" $D/desk3.vitals
```

On `{CLIENT}`: `std; start 150 42; k 2; show; k q`. Then `sudo rm $D/desk3.vitals` on the hub.

Pass when the row of `desk3` says `○ last seen` with a date and `! 31 days` (or 30), and `std` has no line about it.

#### K.11 · DK-11 · A hub that hangs on the desktops (`{CLIENT}`)

A stand-in for `sftp` that hangs for the desktops only:

```bash
T=$(mktemp -d)
printf '#!/bin/sh\ncase "$*" in *vitals-desktops@*) exec sleep 600 ;; esac\nexec /usr/bin/sftp "$@"\n' > "$T/sftp"; chmod 755 "$T/sftp"
(PATH="$T:$PATH"; time stix status; echo "rc=$?") > ~/stixtest-first 2>&1 &
sleep 2; (PATH="$T:$PATH"; time stix status; echo "rc=$?"); wait; cat ~/stixtest-first
time (PATH="$T:$PATH" stix status --desktops; echo "rc=$?")
```

Pass when both `stix status` show the servers' answer, `rc` as without the stand-in; the first ends within about 20 s; the second prints its answer within a few seconds, without waiting for the first, and ends within about 35 s (its own desktops' part comes after the first's); `--desktops` ends within about 20 s with a `HUB` line `desktops could not be read: sftp did not finish within 15 s`, `rc=1`. **Put back:** `rm -r "$T" ~/stixtest-first; std` (`rc=0`).

#### K.12 · DK-12 · A desktop away from its hub (`{INTERIM}`)

```bash
sudo cp -a /etc/default/stix ~/stix.bak-stixtest
sudo systemctl stop cron
sudo sed -i 's/^STIX_HUB_HOST=.*/STIX_HUB_HOST=no-such-name.invalid/' /etc/default/stix
deliver
sudo sh -c 'read -r s f b u < /var/lib/stix/delivered; echo $((s - 172800)) $((f - 172800)) 0 $u > /var/lib/stix/delivered'
for i in 1 2 3; do deliver; sudo journalctl -t stix --since -2min --no-pager | grep -c 'no report delivered'; done
sudo cp -a ~/stix.bak-stixtest /etc/default/stix; rm ~/stix.bak-stixtest; deliver; sudo systemctl start cron
```

Pass when every run with the name that doesn't resolve gives `rc=75` and prints nothing (run these over `ssh` without `-t`: at a terminal one line `collect_vitals: the hub can't be reached: …` is right); the three counts are `0`, `1`, `1` and the journal line reads `no report delivered to the hub since YYYY-MM-DD HH:MM`, two days back; and the last run gives `rc=0`.

#### K.13 · DK-13 · A login over SSH (`{INTERIM}`, `{CLIENT}`)

Log in to `{INTERIM}` over SSH, `deliver`, and on `{HUB}`: `sudo grep '^last_login' $D/{INTERIM_HOST}.vitals`. On `{CLIENT}`: `start 150 42; k 2`, open `{INTERIM_HOST}`, `show`, `k q`.

Pass when the file has `last_login_via=ssh` and the Logins pane says `over ssh`.

#### K.14 · DK-14 · A reading that can't be taken (`{SERVER1}`, `{CLIENT}`)

Three runs 10 minutes apart count as three reports, so cron is stopped. The stand-in for `systemctl` fails only for the list of failed units.

```bash
# {SERVER1}
sudo systemd-run --unit=stix-fail false; sleep 2; deliver
sudo systemctl stop cron
T=$(mktemp -d); chmod 755 "$T"
printf '#!/bin/sh\ncase "$1" in --failed) exit 1 ;; esac\nexec /usr/bin/systemctl "$@"\n' > "$T/systemctl"; chmod 755 "$T/systemctl"
bad() { sudo env PATH="$T:$PATH" /usr/lib/stix/collect_vitals.sh; echo "rc=$?"; }
```

On `{CLIENT}`: `st`. Then `bad`, `st`; wait 10 minutes, `bad`, `st`; wait 10 minutes, `bad`, `st`, and on the hub `sudo grep -E '^(failed_units|probes_failed)=' /var/server-status/files/{SERVER1_HOST}.vitals`. Then on `{SERVER1}`: `deliver` (without the stand-in), `st`; `sudo systemctl reset-failed stix-fail.service; deliver`, `st`; `sudo rm -r "$T"; sudo systemctl start cron`.

Pass when the file has `failed_units=unknown` and `probes_failed=failed_units:systemctl`; after each `bad` the line `UNIT  {SERVER1_HOST}  stix-fail.service failed; reading unknown since HH:MM` (the time of the first `bad` report) is listed, `rc=1`; `CHECK  {SERVER1_HOST}  systemctl gave no answer` appears at the third and not before; the plain `deliver` ends the CHECK and the "reading unknown", with the UNIT line still there; and the last `st` is `rc=0`. Over the whole step the log gains one `appeared` and one `resolved` UNIT line.

#### K.15 · DK-15 · fail2ban stopped, and switched off (`{SERVER1}`)

Needs `fail2ban`; if it isn't installed, `sudo NEEDRESTART_MODE=l apt-get install -y fail2ban` and purge it after the step. Note with `systemctl is-enabled fail2ban; systemctl is-active fail2ban` how it was.

`sudo systemctl enable --now fail2ban; deliver`; then `sudo systemctl stop cron fail2ban; deliver`, twice more 10 minutes apart, with `st` on `{CLIENT}` after each. Then `sudo systemctl disable fail2ban; deliver`; `st`.

Pass when the file has `fail2ban=unknown` and `probes_failed=fail2ban:fail2ban-client:stopped`; `CHECK  {SERVER1_HOST}  fail2ban-client gave no answer (fail2ban is not running)` appears at the third report only; once disabled, the file still says `unknown`, `probes_failed` doesn't name it, and the CHECK is resolved. **Put back:** fail2ban as noted, `sudo systemctl start cron`.

#### K.16 · DK-16 · Offline with a problem (`{SERVER1}`, `{HUB}`, `{CLIENT}`)

On `{SERVER1}`: `sudo systemd-run --unit=stix-fail false; sleep 2; deliver; sudo systemctl stop cron`. On `{CLIENT}`: `st; L=~/.local/state/stix/problems.log; grep -c 'UNIT.{SERVER1_HOST}' $L`. On `{HUB}`: `sudo touch -d '-40 min' /var/server-status/files/{SERVER1_HOST}.vitals`; on `{CLIENT}` at once: `st; grep -c 'UNIT.{SERVER1_HOST}' $L`. Then on `{SERVER1}`: `deliver; sudo systemctl start cron`, and on `{CLIENT}`: `st; grep -c 'UNIT.{SERVER1_HOST}' $L`.

Pass when the middle `st` shows `OFFLINE  {SERVER1_HOST}  no vitals for 40 min` and no UNIT line, the last shows the UNIT line again, and all three counts are the same (nothing resolved, nothing appeared twice). **Put back:** `sudo systemctl reset-failed stix-fail.service; deliver`.

#### K.17 · DK-17 to DK-19 · The drives (`{SERVER1}`, `{CLIENT}`)

No VM has a drive with SMART, so a stand-in for `smartctl` answers, as two drives whose answers are files. Cron is stopped, or it would run without the stand-in. The kept result is a day old when it says `old`.

```bash
sudo systemctl stop cron
sudo sh -c 'mkdir -p /var/tmp/stixtest-smart && cp -a /var/lib/stix/smart /var/lib/stix/answered.smart /var/tmp/stixtest-smart/ 2>/dev/null'
sudo rm -f /var/lib/stix/smart /var/lib/stix/answered.smart
T=$(mktemp -d); chmod 755 "$T"
cat > "$T/smartctl" <<EOF
#!/bin/sh
case "\$1" in
  --scan) cat $T/scan ;;
  -H) cat "$T/\${2##*/}" ;;
esac
EOF
chmod 755 "$T/smartctl"
two()  { printf '/dev/stixa -d scsi # a\n/dev/stixb -d scsi # b\n' > "$T/scan"; }
one()  { printf '/dev/stixa -d scsi # a\n' > "$T/scan"; }
ok()   { echo 'SMART overall-health self-assessment test result: PASSED' > "$T/$1"; }
old()  { sudo touch -d '-2 days' /var/lib/stix/smart; }
run()  { sudo env PATH="$T:$PATH" /usr/lib/stix/collect_vitals.sh; echo "rc=$?"; sudo grep -E '^history_1_(smart|smart_warning|smart_last_seen|smart_unsure|probes_failed)=' /var/lib/stix/history; }
```

`run` shows the values of its own report, from the newest sample on the server (`history_1_…`).

**DK-17, a drive that warns.** `two; ok stixa; echo 'SMART Health Status: Warning - specified temperature exceeded [asc=b, ascq=1]' > "$T/stixb"; run`, then `st` and the server's page on `{CLIENT}`. Pass when `smart=warning`, `smart_warning=specified temperature exceeded`; `st` shows `SMART  {SERVER1_HOST}  a drive reports a warning: specified temperature exceeded`; on the dashboard it is `! SMART`, not `✖`.

**DK-18, a failing drive.** `echo 'SMART overall-health self-assessment test result: FAILED!' > "$T/stixb"; old; run; st`. Then `: > "$T/stixb"; old; run; st`. Then `one; old; run; st`. Then `two; ok stixb; run; st`. Pass when, in turn: `✖ SMART … a drive reports a SMART failure`; the same while `stixb` gives no answer; then `! SMART … a drive that was failing is gone`, with `smart_last_seen=` today's date (UTC) and `last seen D Mon YYYY` on the server's page; then `smart=healthy` and no SMART line. The log gets a new `appeared` line each time the level changes, and one `resolved` line at the end.

**DK-19, a drive that answered stops answering.** `: > "$T/stixb"; old; run; st`, and again after 10 and after 20 minutes. Pass when `smart=unknown` and `probes_failed=smart:smartctl` each time, the server's page says SMART `unknown`, and `CHECK  {SERVER1_HOST}  smartctl gave no answer` appears at the third report only.

**Put back:**

```bash
sudo rm -rf "$T"; sudo rm -f /var/lib/stix/smart /var/lib/stix/answered.smart
sudo sh -c 'cp -a /var/tmp/stixtest-smart/* /var/lib/stix/ 2>/dev/null'; sudo rm -rf /var/tmp/stixtest-smart
sudo systemctl start cron; deliver
```

The next report must have no `smart` warning and `st` no SMART or CHECK line.

#### K.18 · DK-20 · A problem log that can't be read (`{CLIENT}`)

```bash
mv ~/.local/state/stix/problems.log ~/stix-log.bak-stixtest; mkdir ~/.local/state/stix/problems.log
st; start 150 42; show; k q
rmdir ~/.local/state/stix/problems.log; mv ~/stix-log.bak-stixtest ~/.local/state/stix/problems.log
```

Pass when `stix status` prints its list or `no problems (…)`, then `stix: could not read the problem log: …`, `rc=3`; the dashboard shows the servers, with the reason.

#### K.19 · DK-21 · The lock-down from outside (`{SERVER1}`, `{INTERIM}`, `{HUB}`)

On `{SERVER1}` set `A=vitals B=vitals-desktops other=desktop-status`, on `{INTERIM}` `A=vitals-desktops B=vitals other=server-status`. Then on each, with its own key:

```bash
o="-i /etc/stix/node_key -o IdentitiesOnly=yes -o BatchMode=yes -o StrictHostKeyChecking=yes -o UserKnownHostsFile=/etc/stix/known_hosts"
sudo ssh $o $A@{HUB_WG} id </dev/null; echo "rc=$?"
sudo ssh $o -W localhost:22 $A@{HUB_WG} </dev/null; echo "rc=$?"
sudo timeout 10 ssh $o -N -o ExitOnForwardFailure=yes -R 0:localhost:22 $A@{HUB_WG}; echo "rc=$?"
sudo timeout 10 ssh $o -N -o ExitOnForwardFailure=yes -w any:any $A@{HUB_WG}; echo "rc=$?"
echo 'ls /files' | sudo sftp -b - $o $B@{HUB_WG}; echo "rc=$?"
echo "put /etc/hostname /../$other/files/t21.vitals" | sudo sftp -b - $o $A@{HUB_WG}; echo "rc=$?"
```

On `{HUB}`, before and after: `ip -o link show type tun`; after: `sudo find /var/server-status /var/desktop-status -name 't21*'`.

Pass when, with both keys: `id` prints `This service allows sftp connections only.`, `rc=1`; `-W` says `stdio forwarding failed`, `rc=255`; `-R` says `remote port forwarding failed`, `rc=255`; `-w` reports that the open failed and the hub has no new `tun` device (quote what it says; `timeout` may end it); the other account answers `Permission denied (publickey)`, `rc=255`; the `put` fails, `rc=1`; and `find` shows nothing.

#### K.20 · DK-22 · An ssh setting that keeps an account out (`{HUB}`; also the throwaway hub on `{INTERIM}`)

This can lock you out. Do all of it in **one root session (`sudo -i`) that stays open until the end**. The test line must never leave out the account you log in with (`ubuntu`), and nothing is reloaded before `sshd -t` takes it; `allow`, below, sees to both. If other accounts log in to this hub, such as another project's, name them in both `allow` lines. A timer takes the file away and reloads ssh after 10 minutes, whatever happens:

```bash
F=/etc/ssh/sshd_config.d/00-stixtest.conf
ls $F                                        # must not be there; if it is, stop and ask
systemd-run --unit=stixtest-undo --on-active=10min sh -c "rm -f $F; sshd -t && systemctl reload ssh"
systemctl is-active stixtest-undo.timer      # must say active; if not, don't go on
allow() { echo "AllowUsers ubuntu $*" > $F; if sshd -t; then systemctl reload ssh; else rm -f $F; echo 'not reloaded'; fi; }
allow vitals
```

Open a second login as `ubuntu` to prove that you still get in; if you don't, `rm $F; sshd -t && systemctl reload ssh` in the root session. Then `stix setup hub; echo "rc=$?"`, then

```bash
allow vitals vitals-desktops
stix setup hub; echo "rc=$?"
rm -f $F; sshd -t && systemctl reload ssh; systemctl stop stixtest-undo.timer
```

If the timer fired before you had finished, the file is gone: start again.

Pass when the first setup ends `stix: the hub's ssh settings do not let vitals-desktops log in (AllowUsers or a similar line); add the account there, reload ssh, and run setup again`, `rc=1`, and its fingerprint line starts `Host key fingerprint:`, without `Hub ready.`; the second prints `Hub ready. Host key fingerprint: …`, `rc=0`, with no `Warning:` about an account; and after the file is gone a new login works.

#### After DK-22

On `{INTERIM}`: `sudo rm /etc/default/stix`; on `{HUB}`: `sudo stix hub forget {INTERIM_HOST} --desktop; sudo rm /var/tmp/stixtest-desk.vitals`; on `{INTERIM}`: `sudo stix setup node --hub {HUB_WG} --fingerprint <hub fp> --no-ssh`, the printed `add-key` on the hub, and `deliver`. On `{CLIENT}`: `mv ~/stix-config.bak-stixtest ~/.config/stix/config; st` (`rc=0`, the server count of the start plus `{INTERIM_HOST}`, if it wasn't counted then).

#### K.21 · DK-23 · Upgrade from 0.1.5 (`{SERVER1}`, `{CLIENT}`)

Uses the packages ("Testbed"): `OLD` is 0.1.5 from the stable component, `NEW` the version under test from the experimental one, both as `apt-cache madison stix` lists them. If `NEW` isn't offered, report the step as not run. 0.1.5 refuses a `desktop_user=` line, so the client starts without it and with an empty log.

```bash
# {CLIENT}
cp -p ~/.config/stix/config ~/stix-config.bak-stixtest; sed -i '/^desktop_user=\|^expect_desktop=/d' ~/.config/stix/config
rm -rf ~/.cache/stix ~/.local/state/stix
# {SERVER1} and {CLIENT}
sudo NEEDRESTART_MODE=l apt-get install -y --allow-downgrades -o Dpkg::Options::=--force-confold stix="$OLD"; stix --version
```

On `{SERVER1}`: `sudo systemd-run --unit=stix-fail false; sleep 2; deliver`. On `{CLIENT}`: `st; grep 'UNIT.{SERVER1_HOST}' ~/.local/state/stix/problems.log > ~/stixtest-before; cat ~/stixtest-before`. Wait 11 minutes. Then on both: `sudo NEEDRESTART_MODE=l apt-get install -y -o Dpkg::Options::=--force-confold stix="$NEW"; stix --version`. On `{SERVER1}`: `deliver`. On `{CLIENT}`: `st; grep 'UNIT.{SERVER1_HOST}' ~/.local/state/stix/problems.log | diff ~/stixtest-before - && echo same`.

Pass when `deliver` gives `rc=0` and nothing else, with a new file on the hub; both `st` list `UNIT  {SERVER1_HOST}  stix-fail.service failed`, `rc=1`; `diff` prints only `same`, so there is the one `appeared` line with its first time and no `resolved`; and the dashboard's SINCE says that time. **Put back:** `sudo systemctl reset-failed stix-fail.service; deliver`; on `{CLIENT}` `mv ~/stix-config.bak-stixtest ~/.config/stix/config; rm ~/stixtest-before`. Both VMs keep the package until "After every run".

#### K.22 · DK-24 · A settings file with more lines in it (`{SERVER1}`)

```bash
sudo cp -a /etc/default/stix ~/stix.bak-stixtest
printf 'STIX_ROLE=hub\nSTIX_ROLE=node\nSTIX_HUB_HOST={HUB_WG}\nexport STIX_ROLE STIX_HUB_HOST\n' | sudo tee /etc/default/stix >/dev/null
deliver
sudo stix setup node --hub {HUB_WG} --no-ssh; echo "rc=$?"
sudo cp -a ~/stix.bak-stixtest /etc/default/stix; rm ~/stix.bak-stixtest; deliver
```

Pass when the first `deliver` prints only `rc=0` and the hub's file is new; setup prints `Warning: two STIX_ROLE lines in /etc/default/stix; the last is used`, `rc=0` (setup writes the file anew, which is why it is put back); and the last `deliver` gives `rc=0`.

#### K.23 · DK-25 · A first desktop on a clean machine (`{INTERIM}`, `{HUB}`, `{CLIENT}`)

One of the first-time setups of "Destructive steps on `{INTERIM}`": never on the four 26.04 VMs. The new VM below is `{INTERIM}` with stix removed completely and forgotten on the hub, and `H` is `{INTERIM_HOST}`. The hub is `{HUB}`, set up. Note the desktop count of `std` on `{CLIENT}` first. Install the version under test ("Testbed"), then on `{INTERIM}`:

```bash
ls /etc/default/stix /etc/stix
sudo stix setup desktop --hub {HUB_WG} --fingerprint <hub fp> --no-ssh; echo "rc=$?"
cat /etc/default/stix; sudo stat -c '%n %a' /etc/stix/node_key /etc/stix/known_hosts
```

Run the printed `sudo stix hub add-key '...' desktop-H` line on `{HUB}`, then on the new VM `sudo /usr/lib/stix/collect_vitals.sh; echo "rc=$?"`, on `{HUB}` `sudo ls /var/server-status/files /var/desktop-status/files`, and on `{CLIENT}` `std; st`.

Pass when, before setup, `ls` finds no `/etc/default/stix` and no key; setup asks nothing and prints `created key /etc/stix/node_key`, `hub host key <hub fp> matches --fingerprint`, `saved the hub's host key to /etc/stix/known_hosts`, `/etc/default/stix: STIX_ROLE=desktop, STIX_HUB_HOST={HUB_WG}`, `Skipping registration (--no-ssh). To finish, run this one line on the hub:`, the `add-key` line and `Then check delivery here with: sudo /usr/lib/stix/collect_vitals.sh`, `rc=0` (a hint about `smartd` may come before "Skipping"); the file holds those two settings, the key is `600` and `known_hosts` `644`; the hub prints `Added the key for desktop-H`; the collector gives only `rc=0`; `H.vitals` is in the desktops' folder only; `std` counts one desktop more and `st` lists no new server. **Put back:** on `{HUB}` `sudo stix hub forget H --desktop`; `{INTERIM}` itself is put back at the end of "Destructive steps on `{INTERIM}`".

#### K.24 · DK-26 to DK-28 · A failing drive that is gone, and the command (`{SERVER1}`, `{CLIENT}`)

Set up as in K.17 (cron stopped, the stand-in and its functions), without its drive steps, and put back as there. Also:

```bash
bad()    { echo 'SMART overall-health self-assessment test result: FAILED!' > "$T/$1"; }
reset()  { sudo rm -f /var/lib/stix/smart /var/lib/stix/answered.smart; }
forget() { sudo env PATH="$T:$PATH" /usr/lib/stix/collect_vitals.sh --forget-drives; echo "rc=$?"; }
failing() { reset; two; ok stixa; bad stixb; run; }
```

The stand-in's drives have no name in `/dev/disk/by-id`, so the command names them by the arguments of `smartctl`. Run by root, `--forget-drives` prints `Asking the drives. That can take a minute or more.` first; every expected output below comes after that line.

**DK-26, gone, then forgotten.** `failing; one; old; run; st`, and the server's page on `{CLIENT}`. Then `forget; run; st; old; run`. Pass when: `smart=warning` with `smart_last_seen=` today (UTC); `! SMART … a drive that was failing is gone`, and the page shows `if the drive was replaced or removed on purpose:` and `sudo /usr/lib/stix/collect_vitals.sh --forget-drives`; `forget` prints `Asking the drives. That can take a minute or more.`, `Forgot 1 failing drive that this machine doesn't see any more.`, `The next report says so.`, `rc=0`; then `smart=healthy`, also after `old`, and no SMART line.

**DK-27, the command at once.** `failing; one; forget; run; st`, with no run between taking the drive out and the command. Pass when `forget` prints the same lines as in DK-26, then `smart=healthy` and no SMART line.

**DK-28, a failing drive that is still there.** `failing; forget; : > "$T/stixb"; forget; run; st`. Then as your own user: `env PATH="$T:$PATH" /usr/lib/stix/collect_vitals.sh --forget-drives; echo "rc=$?"`. Pass when both `forget` print `Asking the drives. That can take a minute or more.`, `Nothing to forget: no failing drive is gone.` and `A drive that is here is failing. That stays a problem.`, `rc=0`, and the report still has `smart=warning` without `smart_last_seen`; as your own user it prints only `collect_vitals: run it as root: sudo /usr/lib/stix/collect_vitals.sh --forget-drives`, `rc=1`.

#### K.25 · DK-29, DK-30 · After 0.1.5 had seen a failing drive (`{SERVER1}`, `{CLIENT}`)

Set up and put back as in K.24. 0.1.5 left one word, `warning`, and no notes on the drives; write that in place of a real update.

**DK-29, all drives well.** `reset; two; ok stixa; ok stixb; echo warning | sudo tee /var/lib/stix/smart >/dev/null; run; st; forget; run; st`. Pass when: `smart=warning` with `smart_last_seen`, and `! SMART … a drive that was failing is gone`; `forget` prints `Forgot that a drive was failing of which no name was noted.`, `The next report says so.`, `rc=0`; then `smart=healthy` and no SMART line.

**DK-30, a stick is listed.** `reset; two; ok stixa; : > "$T/stixb"; echo warning | sudo tee /var/lib/stix/smart >/dev/null; run; st`, and the server's page. Then let the 30 days pass, by the notes, and run again:

```bash
sudo sed -i -E 's/^(round\t[0-9]+\t).*/\12000-01-01/; s/^[0-9]+(\t.*\t\?)$/30\1/' /var/lib/stix/answered.smart
run; st
```

Then the server's page, `forget; run; st`. Pass when, in turn: `smart=warning`, `smart_unsure=failing`, `✖ SMART … a drive reports a SMART failure`, and the page shows `if no listed drive is failing:` and the command; `smart_unsure=maybe`, `! SMART … a listed drive may be failing`, the page with the same two lines; `forget` prints `Forgot that a drive was failing of which no name was noted.`, `The next report says so.` and `/dev/stixb -d scsi gives no verdict. If it was the failing one, look at it: sudo smartctl -H /dev/stixb -d scsi`, `rc=0`; then `smart=healthy` and no SMART line.

#### K.26 · DK-31 · A full state folder, with a tool that gives no answer (`{SERVER1}`)

Set up and put back as in K.24. The disk of the VM isn't filled: a small file system is mounted over `/var/lib/stix`. The drives answer first, so that there is a kept result to compare; only then does `stixb` stop answering, so that one tool gives no answer in the run on the full folder. No run comes between, and cron is stopped.

```bash
failing; sudo cat /var/lib/stix/smart      # warning: the drives have answered; go on only then
: > "$T/stixb"; old
sudo truncate -s 20M /root/dk31.img && sudo mkfs.ext4 -q -F -m 0 /root/dk31.img
sudo mkdir /mnt/dk31 && sudo mount -o loop /root/dk31.img /mnt/dk31
sudo cp -a /var/lib/stix /mnt/dk31/copy && sudo mount --bind /mnt/dk31/copy /var/lib/stix
notes() { sudo head -v -n 100 /var/lib/stix/answered.smart /var/lib/stix/smart; }
notes; sudo dd if=/dev/zero of=/mnt/dk31/fill bs=4k; run; notes
```

Then `sudo rm /mnt/dk31/fill; bad stixb; old; run; one; sudo dd if=/dev/zero of=/mnt/dk31/fill bs=4k; forget; notes`, and `sudo rm /mnt/dk31/fill; forget`. **Remove it, also when a step failed:** `sudo umount /var/lib/stix; sudo umount /mnt/dk31 && sudo rmdir /mnt/dk31 && sudo rm /root/dk31.img`.

Pass when the run on the full folder prints exactly one line, `collect_vitals: can't write /var/lib/stix/…: disk full` (the file it names can differ), and `rc=1`, and the second `notes` shows both files whole (the lines of values that `run` then shows are the old ones). Small files may still fit, so the number in the `round` line of `answered.smart` may be higher and `smart` may have an `ask` line; nothing else differs, and no line is missing or cut.

`forget` on the full folder prints `Asking the drives. That can take a minute or more.` first, and then either is right, as long as it is true:

| the first `forget` | the second `forget`, with room |
| --- | --- |
| `collect_vitals: can't write /var/lib/stix/answered.smart: disk full; nothing was forgotten`, `rc=1`; `notes` still has the line of `/dev/stixb` with `failed` | `Forgot 1 failing drive that this machine doesn't see any more.`, `rc=0` |
| `Forgot 1 failing drive that this machine doesn't see any more.`, `The next report says so.`, `rc=0` (there was just enough room); `notes` has no line of `/dev/stixb`, and says that `smart` isn't there | `Nothing to forget: no failing drive is gone.`, `rc=0` |

With a message the other way round in the second column, the first one wasn't true: fail. Afterwards `findmnt /var/lib/stix` and `findmnt /mnt/dk31` print nothing and `/root/dk31.img` is gone.

#### K.27 · DK-32 · A state folder that can't be written to (`{SERVER1}`)

An empty read-only `tmpfs` is mounted over `/var/lib/stix`, so what the folder holds isn't touched and no disk is changed.

```bash
sudo systemctl stop cron
sudo sh -c 'ls -lA /var/lib/stix | sha256sum'
sudo mount -t tmpfs -o ro,size=1m tmpfs /var/lib/stix
sudo /usr/lib/stix/collect_vitals.sh; echo "rc=$?"
```

**Undo, also when the step failed:**

```bash
sudo umount /var/lib/stix
sudo sh -c 'ls -lA /var/lib/stix | sha256sum'; sudo systemctl start cron; deliver
```

Pass when the run on the read-only folder prints exactly one line, `collect_vitals: can't write in /var/lib/stix: Read-only file system`, and `rc=1`; afterwards the two sums are alike, `findmnt /var/lib/stix` prints nothing and `deliver` gives only `rc=0`. A restart undoes the mount too.

Write `<YYYY-MM-DD>_desktops_<commit>/REPORT.md` in the report layout below. List anything left on the machines: no `desk2`, `desk3` or second `{SERVER2_HOST}` file, no `stixtest` file, no `ignored_units` or `web_addresses`, cron running on every VM.

## Phase 6 · Release

The checks before the stable build are those of `docs/packaging.md`, with the package from the experimental component. After it there is one short step.

#### 6.1 · P6-01 · The stable package itself (`{SERVER1}`, then `{INTERIM}`)

Run it as soon as the stable build has published, before any real machine upgrades. It takes about ten minutes. Both VMs are nodes and clients of `{HUB}`; if `{SERVER1}` isn't a client yet, set it up as in 3.9, and say so in the report.

**If anything here fails, stop and tell the owner at once,** before you write the report: real machines can already see the package.

`NEW` is the package version of the release for this Ubuntu, `OLD` the previous stable one, both as `apt-cache madison stix` lists them.

```bash
sudo NEEDRESTART_MODE=l apt-get update -qq; apt-cache madison stix; apt-cache policy stix
NEW=<version> OLD=<version>
sums() { sudo sh -c 'find /etc/default/stix /etc/stix -type f -exec md5sum {} + | sort -k 2'; md5sum ~/.config/stix/*; }
sudo NEEDRESTART_MODE=l apt-get install -y --allow-downgrades stix="$OLD"; stix --version
sums > /tmp/stixtest-sums
sudo NEEDRESTART_MODE=l apt-get install -y stix="$NEW"; echo "rc=$?"
sums | diff /tmp/stixtest-sums - && echo same; rm /tmp/stixtest-sums
dpkg-query -W -f='${Version}\n' stix; stix about | grep -i version; stix --version
sudo /usr/lib/stix/collect_vitals.sh; echo "rc=$?"
stix status; echo "rc=$?"
```

Pass when `apt-cache policy` offers `NEW` from the stable component; the upgrade ends with `rc=0`, without a question, and says `same`; the version is that of the release in all three places, with a commit and not `unknown`; the collector prints only `rc=0`; and `stix status` ends with its count of servers, `rc=0`, or `rc=1` with problems that were there before.

From 0.1.5 on, both Ubuntu releases have a stable version in the archive, so `OLD` comes from there. Where the archive doesn't list the previous one, get it from Launchpad: add the PPA as the README says, and remove it again after the step. For 0.1.5 that was 0.1.4 on both: the package built for 26.04, `0.1.4-1~resolute1`, which Launchpad offers for 26.10 too.

Both VMs keep the new package. Put the result in `<YYYY-MM-DD>_stable_<version>/REPORT.md`; one table is enough.

## Report

Write one Markdown file per run, `<YYYY-MM-DD>_phase<N>_<commit>/REPORT.md`, with any captures or logs beside it. The folder goes under `Vitalstatistix/` in the `odofad/test-evidence` repo, never into this repo. Use this layout:

```markdown
# Phase 1 test of <commit> on {HUB} + {SERVER1} (resolute) — <date>

Tested <start>–<end> SAST (UTC+2). Report only; no code changed.

## Commit
- {HUB}: <hash> "<subject>", <lsb_release -ds>, kernel <uname -r>
- {SERVER1}: ...
- Restore: none; stix upgraded in place
- Destructive steps on {INTERIM}: <which ran, and what is not as before>
- stix before the run, and put back: <version per VM>

## Results
| ID | Test | {HUB} | {SERVER1} |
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
<users, folders, files, keys, config changes still in place on each VM; the next run finds them there>
```

Mark a test **PASS**, **FAIL**, **SKIP** (with the reason, e.g. "no ZFS on this machine") or **PENDING** (phase 3's soak, until it ends). The phase gate passes only when every test is PASS on both machines; SKIP counts as not passed unless the test plan marks the test optional. What is **not run** under the named exception (`docs/test-plan.md`) is written with exactly those words and does not hold the gate, and so is AD-07 or the full disk where the safety net couldn't be set.
