# Vitalstatistix security & maintenance audit

Independent audit of the `stix` project at commit `6a085d3`
("Phase 4 fixes"). Read-only review by an auditor who did not write the code.

## Response (fixes after this audit)

Fixed in `7378f92`; passed on the testbed (`docs/tests/security-7378f92-20261219.md`).

| Finding | Outcome |
|---|---|
| S1 | Fixed. The key list moved to root-owned `/etc/stix/authorized_keys/vitals` (`AuthorizedKeysFile` in the Match block), and `write_atomic` unlinks its temp name and creates it new, so nothing planted there is written through. Regression test `add_key_never_writes_through_a_planted_temp`. `setup hub` no longer writes anything under `~vitals`. |
| S2 | Fixed by the same change: the account cannot change the file it authenticates with. Checked on a local sshd: an SFTP `put` to the key list fails, and a key only in `~vitals/.ssh` is refused. |
| S3 | Reduced. Not in the audit: the account could also browse the hub's world-readable files. It is now chrooted to `/var/server-status` (root:vitals 750) with the data in `files/` (seen as `/files`); `DisableForwarding yes` added. Reading, overwriting or deleting other nodes' files remains an accepted risk, now stated in `docs/PLAN.md`. |
| M5 | Fixed. `sudo_recent` holds `<user> <UTC time>` records, never the command line. |
| M1, M2 | No change needed (as the audit says). |
| M3, M4 | Kept. On 26.04 `apt-check` is present (so the `apt-get -s` fallback is rarely used) and gave `updates_available=no` as expected. `smartctl` is not installed on the testbed, so `--scan` vs `--scan-open` is still unchecked; revisit with a real disk. |
| L1 | Fixed. Host names are checked label by label, IPv6 must parse, and scp targets put IPv6 hubs in brackets (they would have failed before). |
| L2 | Partly: user names in `sudo_recent` outside `[A-Za-z0-9._-]` become `?`. `last_login` stays display-only. |
| L3 | Fixed. An unreadable counter counts as 1. |
| L4, L6 | No change. |
| L5 | Fixed. The shell `one_line` shows bytes outside printable ASCII as `?`, so the cut cannot split a character. |
| I4 | The S1 regression test is added. |

## Method

- Read every source file (`src/*.rs`, `scripts/*.sh`, `packaging/`, `tests/`, `docs/`).
- Built and tested a copy: `cargo build/test` (53 tests pass),
  `cargo clippy --all-targets` (clean at the project's lint level), `cargo clippy -W clippy::pedantic`
  (6 warnings), `shellcheck` (clean at default level), and the three `tests/*.sh` scripts (all pass).
- Stood up a local OpenSSH `sshd` with the exact `SSHD_CONF_TEXT` from `setup.rs` and real
  `restrict` keys, and exercised the `vitals` account over SFTP to see what a stolen node key can do.
- Ran the real `stix hub add-key` binary as root against an attacker-staged `~vitals/.ssh` to
  verify a TOCTOU/symlink finding, and confirmed the underlying `std::fs::write` symlink-follow with
  a standalone program.
- No network was used beyond the local loopback sshd and the crate registry.

Each finding says how it was verified. Items I could not run on a real hub are marked **unverified**.

## Overall assessment

The code is small, careful and matches its docs unusually well. The earlier `technical-review.md`
findings are genuinely fixed: ZFS compares output text (not exit code), SMART tracks a flag and
reports `unknown` without root, every probe goes through `run()` so one dead tool can't abort the
report, `LC_ALL=C` is exported, `flock`/`timeout`/`ConnectTimeout` are all present, the hub writes its
own file, `last_login`/`last_upgrade`/fail2ban/GPU/`wg*`-first are all corrected, and the vitals
contract is sanitised and versioned. The client parses untrusted files strictly (size/line caps,
control-character stripping, strict key charset, `end=1` + required-key gate), external tools run with
argument lists and no shell, and terminal-escape injection from a hostile file (old D4) is handled by
control-character stripping in both `vitals::clean_value` and `cmd::one_line`. Keys, labels, hosts,
users, fingerprints and server file names are all validated with tight allow-lists. No `unsafe`, no
reachable `unwrap`/`expect` on untrusted input.

The **one serious problem** is on the hub: the `~vitals/.ssh` directory is owned and writable by the
`vitals` account, and `stix hub add-key` writes its temp file there with `std::fs::write`, which
follows symlinks. A holder of **any** node/client key (the documented "compromised node" threat) can
therefore (a) freely rewrite `authorized_keys` to lock every other node out, and (b) plant a symlink
that turns the next `add-key` into a **root-privileged arbitrary-file overwrite** on the hub. That is
an escalation well beyond the "can only move files" risk the design explicitly accepts, and it is the
only finding I'd call a release blocker.

### Counts by severity

| Severity | Count |
| --- | --- |
| Critical | 1 |
| High | 2 |
| Medium | 5 |
| Low | 6 |
| Info | 4 |
| **Total** | **18** |

---

## Critical

### S1 — `hub add-key` temp write follows a vitals-planted symlink → root file overwrite on the hub
- **Severity:** critical · **category:** security
- **Where:** `src/setup.rs:266-270` (`hub_add_key`), root cause shared by `write_atomic` at
  `src/setup.rs:534-540`. Enabled by the directory permissions set at `src/setup.rs:181`.
- **What is wrong:** `setup_hub` creates `~vitals/.ssh` mode `700` **owned by `vitals`**
  (`install -d -o vitals -g vitals -m 700`). The `vitals` account is the same account every node and
  client authenticates as, and it can write anything inside its own `.ssh` over SFTP (verified below in
  S2). `hub_add_key` then does, as root:
  ```
  let tmp = ssh_dir.join(".authorized_keys.stix-tmp");
  fs::write(&tmp, content)...          // std::fs::write follows an existing symlink
  fs::set_permissions(&tmp, 0o600)...
  run_ok("chown", "vitals:vitals", tmp)...
  fs::rename(&tmp, &auth)...
  ```
  `std::fs::write` opens with `O_CREAT|O_WRONLY|O_TRUNC` and **follows a symlink** at that path. If the
  attacker has pre-created `.authorized_keys.stix-tmp` as a symlink to any file root can write, root
  writes the new `authorized_keys` content *through* the symlink into that target, then `chown`s the
  target to `vitals`. The `content` is mostly attacker-controlled, because it is the *existing*
  `authorized_keys` (which `vitals` can overwrite with arbitrary lines) plus one appended `restrict`
  line.
- **Exploit (verified):** holding only `node-a`'s key, over SFTP I replaced `authorized_keys` with
  attacker-chosen text and created `.authorized_keys.stix-tmp -> /tmp/audit-target` (a root-owned
  `0600` file). When root subsequently ran the real `stix hub add-key '<node-c key>' node-c`, it
  returned `Added the key for node-c` (rc 0) while `/tmp/audit-target` was overwritten with the
  attacker's authorized_keys content and chowned `vitals:vitals`; `authorized_keys` was left as a
  symlink to it. I confirmed the symlink-follow of `std::fs::write` independently with a standalone
  program (`target now: CLOBBERED`). The target can be any path root writes: a cron file in
  `/etc/cron.d`, `/etc/stix/...`, a systemd unit, etc. — a root-level clobber of files whose content
  the attacker largely dictates, triggered the next time an admin adds a key.
- **Why it matters:** the design's accepted risk is explicitly "a stolen `vitals` key can overwrite or
  delete node files, **can't get a shell or reach anything outside SFTP**." This breaks that boundary:
  it reaches arbitrary root-owned files on the hub.
- **Fix:**
  1. Do not keep the staging file in a `vitals`-writable directory. Write the temp file in a
     root-only directory (e.g. `/etc/stix/` or a `mkdir`-ed `root:root 700` scratch dir) and
     `rename` it onto `authorized_keys`. The rename crosses into `~vitals/.ssh`, which is fine.
  2. When writing into any attacker-writable directory, open with `O_NOFOLLOW|O_EXCL` (via
     `OpenOptions` + `custom_flags(libc::O_NOFOLLOW)` — but the project bans extra crates, so
     `std::os::unix::fs::OpenOptionsExt::custom_flags` with the raw constant, or just fix (1)).
  3. Better still, make `~vitals/.ssh` and `authorized_keys` **root-owned** (the account does not need
     to read its own `authorized_keys`; sshd reads it as root). That also fixes S2. Set
     `~vitals/.ssh` to `root:root 755` and `authorized_keys` to `root:root 644`, or use
     `AuthorizedKeysFile /etc/stix/hub_authorized_keys` in the Match block and keep the file entirely
     outside the account's home. This is the cleanest fix and closes both S1 and S2.

---

## High

### S2 — the `vitals` account can rewrite its own `authorized_keys`: fleet-wide lockout
- **Severity:** high · **category:** security
- **Where:** `src/setup.rs:178-184` (`.ssh` and `authorized_keys` created `-o vitals -g vitals`).
- **What is wrong:** because `~vitals/.ssh` (`700`) and `authorized_keys` (`600`) are owned by
  `vitals`, any client that authenticates as `vitals` — i.e. every node and every client — can read
  and **overwrite** `authorized_keys` over SFTP. OpenSSH does not require `authorized_keys` to be
  root-owned; owner-writable is accepted.
- **Exploit (verified):** with `node-a`'s key I `put` a new `authorized_keys` that dropped `node-b`
  and added my own key. Afterwards `node-b`'s key was refused (`Connection closed`) and my key was
  accepted. A single compromised node can thus revoke every other node and client at once (a
  fleet-wide denial of monitoring), and can read every other node's `restrict` line and label.
- **Mitigating factor (verified):** the `Match User vitals` block applies `ForceCommand internal-sftp`
  and `PermitTTY no` to **all** keys for the account regardless of `authorized_keys` options, so adding
  a key *without* `restrict` still yields no shell — I confirmed `ssh vitals@hub id` returns "This
  service allows sftp connections only." So this is lockout/disclosure, not direct shell. It is still
  worse than the documented accepted risk (which is about node *files*, not the key list).
- **Fix:** as in S1(3), make `authorized_keys` root-owned and not writable by `vitals`. Then a stolen
  key can touch only the vitals files, exactly as the design claims.

### S3 — the `vitals` account can read and write every other node's files, and can plant symlinks
- **Severity:** high · **category:** security
- **Where:** hub folder design; `src/setup.rs:180` (`/var/server-status` `750`, owned `vitals:vitals`);
  `scripts/collect_vitals.sh:491-501` (hub) and `:474-489` (node delivery).
- **What is wrong:** all nodes share one `vitals` account and one flat folder, so any node key can
  overwrite, delete, read or symlink **any** server's `*.vitals` (verified: I wrote
  `{SERVER2_HOST}.vitals`, read `/etc/passwd` out, and created `evil.vitals -> /etc/passwd`). This is the
  documented, accepted D2/"accepted risks" trade-off — a compromised node can mark a broken host
  healthy or hide a host — so I am not re-raising it as new. Two things, though, are worth flagging as
  consequences the docs understate:
  - A node can read every other node's vitals (hostnames, IPs including WireGuard addresses, last-login
    users, `sudo_recent` command lines — see M5). The accepted-risks table mentions overwrite/delete
    but not **read**.
  - The client's `safe_name` rejects a symlink named `../x.vitals` etc., and `vitals_names` keeps only
    real files (`is_file()`), so a planted `evil.vitals -> /etc/passwd` symlink would be fetched by
    `scp` as the *contents* of `/etc/passwd` on the hub; that then fails `Vitals::parse` and is counted
    bad — no traversal on the client. Good. (Verified by reading `fetch.rs:258-266` and `safe_name`.)
- **Fix:** none required for v1 if the accepted risk stands; if per-node isolation is ever wanted, a
  per-node subdirectory with `internal-sftp -d` chroot, or one account per node, as D2 suggests.
  At minimum, update the "accepted risks" note to say a stolen key can also *read* every node's file
  (so `sudo_recent` content leaks fleet-wide), which ties into M5.

---

## Medium

### M1 — `scp` to the hub (node) and `install`+`mv` are safe, but the node→hub upload is not atomic and the collector trusts `hostname -s` for the remote path
- **Severity:** medium · **category:** security/maintenance
- **Where:** `scripts/collect_vitals.sh:482-485`, `:521-522`.
- **What is wrong:** the node uploads straight to `${HUB_DIR}/${host}.vitals` with no temp-then-rename
  on the hub (only the hub's *own* file is written atomically via `install`+`mv`). This is deliberate
  and handled on the client by the `end=1`/required-key gate plus "keep last good copy" — so a
  half-written upload is rejected, not shown. Verified by reading `fetch.rs`/`vitals.rs`. The `host`
  component is validated (`:522`, charset + not leading `.`), so it cannot escape the folder. I note it
  only because the atomicity relies entirely on the client gate; if any other reader ever consumes the
  folder it must apply the same gate.
- **Fix:** none needed; optionally document that non-atomic upload is intentional and the client is the
  guard.

### M2 — hub's own `install`+`mv` is symlink-safe, but relies on coreutils behaviour
- **Severity:** medium · **category:** security
- **Where:** `scripts/collect_vitals.sh:494-500`.
- **What is wrong / verified:** I pre-created `.{host}.tmp` as a symlink to a root-owned secret and ran
  the collector in hub mode; `install` replaced the symlink with a fresh regular file and the secret
  was untouched (`ROOT TARGET` unchanged, `vm.vitals` written normally). So, unlike the Rust
  `fs::write` in S1, the shell path is **safe** because `install(1)` unlinks/creates the destination
  rather than following it. Good. The residual risk is only that `/var/server-status` is
  `vitals`-writable and the hub collector runs as root; a local `vitals` process (nologin, so only via
  a shell bug elsewhere) could race the `.tmp`→final `mv`. Low likelihood.
- **Fix:** none required. If hardening, write the hub temp under a root-only dir and `mv` across.

### M3 — `apt-check` / `apt-get -s` and `smartctl --scan` parsing are fragile across releases
- **Severity:** medium · **category:** maintenance
- **Where:** `scripts/collect_vitals.sh:219-233` (`probe_updates`), `:266-290` (`probe_smart`).
- **What is wrong:** `probe_updates` depends on `/usr/lib/update-notifier/apt-check` printing
  `upgrades;security` on stderr, falling back to counting `^Inst ` lines from `apt-get -s upgrade`.
  Both are unstable CLIs (the old review's #20). The fallback counts only direct upgrades, not
  dependencies pulled in, and `apt-get` simulation output wording can change. `probe_smart` reads
  `smartctl --scan` and splits on `#` then whitespace — fine for the common `/dev/sda -d scsi # ...`
  form, but USB bridges and some NVMe enclosures print device lines `--scan-open` would handle better.
  These are "report `unknown`/miss a disk", never a crash, which fits the "wrong is worse than missing"
  rule loosely (a missed disk reads as `not_present`, which is arguably wrong-but-quiet).
- **Fix:** acceptable for v1; pin to `apt-check` and treat its absence as `unknown` (already done);
  consider `smartctl --scan-open` and document the single-target assumption. **Unverified** on resolute
  (sandbox is 24.04; see Info I1).

### M4 — `probe_updates` can mislabel: dependency-only upgrades and held packages
- **Severity:** medium · **category:** maintenance
- **Where:** `scripts/collect_vitals.sh:225-227`.
- **What is wrong:** when `apt-check` is absent, `apt-get -s upgrade | grep -c '^Inst '` counts
  simulated installs; with phased updates or held packages this can read `yes` when `apt upgrade`
  would do nothing, or `no` when `apt full-upgrade` is needed. `updates_available` is not a problem
  (it only colours the Servers pane), so impact is cosmetic.
- **Fix:** prefer `apt-check` only, else `unknown`; or document the fallback's roughness.

### M5 — `sudo_recent` ships raw command lines fleet-wide (readable by any vitals key)
- **Severity:** medium · **category:** security
- **Where:** `scripts/collect_vitals.sh:133-135` (`parse_sudo`), `:563`; consumed nowhere in the
  client except the (future) detail view.
- **What is wrong:** `sudo_recent` carries up to five raw `COMMAND=` lines from the sudo journal to the
  hub. Combined with S3 (any node key can read any node's file), a secret passed on a sudo command
  line on one host becomes readable by every node/client key. This is the documented D8/accepted risk,
  so it is not new — but it compounds S3. The value is stripped of `|` and `=` by `kv`, so it is
  display-safe; the concern is disclosure, not injection.
- **Fix:** as the plan's own deferred note says, reduce to user + time + count. Low effort, closes a
  real cross-host leak. At least restate it in "accepted risks" next to the read-access point in S3.

---

## Low

### L1 — `validate_host` accepts `::` / `-` combinations that are not valid addresses
- **Severity:** low · **category:** maintenance · **Where:** `src/setup.rs:126-136`.
- The allow-list (`[A-Za-z0-9.:-]`, not leading `-`, ≤253) is safe against option/shell injection
  (verified by the existing `-oProxyCommand=x` rejection test) but accepts junk like `:::` or
  `a..b`. Harmless — `scp`/`ssh-keyscan` will just fail — but a stricter check would give a clearer
  error. Fix: optional; good enough as a security boundary.

### L2 — `parse_last_login` / `parse_ssh_login` user field is not re-validated before it reaches the file
- **Severity:** low · **category:** security · **Where:** `scripts/collect_vitals.sh:99-115`, `:206`.
- The user name from `last`/journal is passed through `kv` (strips `=`, newlines, control chars) and
  the client re-strips control chars, so terminal injection is covered. A crafted user name could
  still contain spaces and shift the `last_login=user <time>` split, but the client only displays it.
  Fix: none needed; note that `last_login` is display-only.

### L3 — `read_count`/`read_bad` silently reset a corrupt counter to 0
- **Severity:** low · **category:** maintenance · **Where:** `src/fetch.rs:288-297`.
- A `.bad/<name>` counter whose first line isn't a number parses as `0`, so a server stuck with a
  corrupt counter never reaches `UNREADABLE_AFTER`. Only reachable if something outside stix writes the
  cache. Fix: treat unparseable as "at least 1", or ignore — low impact.

### L4 — `civil_from_days` / `utc_iso` hand-rolled calendar has no test past year 9999 or pre-epoch
- **Severity:** low · **category:** maintenance · **Where:** `src/problemlog.rs:194-214`.
- The algorithm is correct and tested on 1970/2000/2026. `SystemTime` before the epoch yields `0`
  (handled). Fine for a log timestamp; noting only that the `{y:04}` format silently widens past 9999.
  Fix: none.

### L5 — collector `one_line` cut at 300 chars can split a multibyte sequence? No — but awk `substr` is byte-based
- **Severity:** low · **category:** maintenance · **Where:** `scripts/collect_vitals.sh:74-77`.
- The shell `one_line` uses awk `substr` on a 300-char tail of ssh error text, which with `LC_ALL=C`
  is byte-based and could cut a UTF-8 sequence mid-character; the result is then only used inside a
  `die` message that cron mails, and the Rust side re-cleans. Cosmetic. Fix: none needed.

### L6 — `install-from-git.sh` builds and installs without verifying the checkout
- **Severity:** low · **category:** security · **Where:** `scripts/install-from-git.sh`.
- The installer runs `cargo build --release --locked` from the checkout and `sudo install`s the
  result; it trusts whatever is in the working tree (expected for a from-source installer). No
  signature/tag check. Acceptable for the documented "until the .deb" use. `--locked` is good
  (uses the committed `Cargo.lock`). Fix: none for now; the .deb (phase 6) is the real distribution
  path.

---

## Info / fine as-is

### I1 — target is resolute (26.04); audit ran on 24.04
- **category:** info. The sandbox is Ubuntu 24.04 with OpenSSH 9.6; the project targets 26.04 with
  OpenSSH ≥9.0 (scp-over-SFTP). The SFTP lock-down, `internal-sftp -u 0027`, and `ForceCommand`
  behaviour I verified on 9.6 all hold on ≥9.0. Items marked **unverified** (M3 apt/smartctl specifics)
  should be re-checked on resolute, but the security-relevant behaviour is version-stable.

### I2 — dependencies: none
- **category:** info. `Cargo.toml` has an empty `[dependencies]`; `Cargo.lock` lists only `stix`
  itself. `cargo audit` is therefore moot — there is no third-party code. No `unsafe` anywhere
  (rulebook §10 honoured). This is a real strength for a root-adjacent tool.

### I3 — clippy pedantic: 6 warnings, all noise
- **category:** info/maintenance. `cargo clippy -W clippy::pedantic` flags: 3×
  `format!`-in-fold (`keyscan_lines` style), 1× `map(...).unwrap_or(...)` on a `Result`
  (`src/problemlog.rs:33` area / `read_bad`), 1× `f64 as u64` truncation/sign in
  `status.rs` (the `nproc as u64` in the CPU detail — values are small and non-negative, so safe),
  1× "binding name too similar". None are bugs. The project's own lint set
  (`too_many_lines`, `unwrap_used`, `fn_params_excessive_bools`) is clean, and `-D warnings` passes.
  Fix: optionally silence the `f64 as u64` with a `#[expect]`+reason per rulebook §1; the rest aren't
  worth the churn.

### I4 — test coverage is strong; two gaps worth a line
- **category:** info/maintenance. 53 Rust unit tests + three shell test scripts, all passing, with
  real captured fixtures and regression tests named after the bugs they catch (e.g. the P4-06
  unreachable-hub log test in `problemlog.rs`). Gaps I noticed:
  - No test exercises `hub_add_key`'s file I/O against a hostile `~vitals/.ssh` (would have caught
    S1). The pure `replace_entry` logic is well tested; the *effectful* path is not.
  - No test for `probe_apps` when `/etc/stix/apps.d` is root-owned but a *registration* is a symlink
    to a non-regular file; `file_facts` uses `stat` without `-L` wait — it does **not** pass `-L`, so
    it stats the link target's type via `%F` on the final component... actually `stat` follows by
    default, so a registration symlink is followed. `trusted()` then checks owner/mode of the target.
    This is fine (a root-owned target is trusted), but the `apps.d` directory being root-owned `755`
    is the real gate and is checked. Behaviour is correct; just untested for the symlink-registration
    case. Fix: add a hostile-`.ssh` test for S1 after fixing it, and a symlink-registration fixture.

---

## What is clearly fine (brief)

- **Collector parsing of `/etc/default/stix`** is read, not sourced (`load_config`, `:460-472`):
  `grep` + `IFS='=' read` + one layer of quote-stripping, values used only after `case`-glob
  validation. No code execution. Good.
- **No shell interpolation** anywhere in Rust: `cmd::capture`/`interactive` use argument vectors,
  `LC_ALL=C`, per-tool timeouts, and kill the whole process group on timeout (verified by the existing
  `capture_times_out_and_kills_the_group` test). `runuser -u nobody -- sh -c "$script" sh "$path"`
  passes the path as `$1` into a single-quoted script, and the path is regex-validated
  (`^/[A-Za-z0-9._/-]+$`, no `..`) — no injection.
- **Untrusted vitals files**: size (`MAX_FILE` 64 KiB) and line (`MAX_LINE` 4 KiB) caps, strict key
  charset, control-character stripping, `end=1` + required-key gate, unknown keys ignored. Terminal
  escapes from a hostile file are stripped (`clean_value`, `one_line`). Parser has no panics on bad
  input (checked every `?`/`ok()` path).
- **known_hosts / StrictHostKeyChecking=yes** on both collector delivery and client fetch, with the
  host key confirmed interactively (or `--fingerprint`) at setup, so a spoofed hub is refused rather
  than trusted on first contact (old D10 fixed).
- **sshd lock-down** verified: `vitals` gets SFTP only, no shell, no TTY, no TCP/Unix-socket forwarding
  (I confirmed `-L` to a Unix socket is denied: "Received request to connect to path ..., but the
  request was denied"), `-u 0027` umask. `install_sshd_conf` validates with `sshd -t` and rolls back
  the previous file on failure (`setup.rs:213-235`) — good.
- **sshkey.rs**: strict ed25519-only parsing with a from-scratch base64 decoder that rejects bad
  padding/length, `restrict`-prefixed entries, label allow-list, replace-by-label-or-key. Well tested.
- **problemlog / fetch** logic (keep-last-good, unreachable-hub shows last-shown and logs only HUB,
  app-order preserved) matches the plan and the phase-4 fixes, with regression tests.

---

## Top recommendations (in order)

1. **Fix S1** — do not stage `add-key`'s temp file in the `vitals`-writable `~vitals/.ssh`; ideally
   make `authorized_keys` root-owned (closes S1 and S2 together), e.g. move it to
   `/etc/stix/hub_authorized_keys` referenced by `AuthorizedKeysFile` in the Match block.
2. **Fix S2** by the same ownership change, so a stolen node key can no longer revoke the fleet.
3. **Reduce `sudo_recent` to user+time+count (M5)** and update the "accepted risks" note to state that
   a stolen `vitals` key can *read* every node's file (S3), not just overwrite it.
4. Add an effectful test for `hub_add_key` against a hostile `~vitals/.ssh` (I4) once S1 is fixed.
5. Leave the clippy-pedantic and apt/smartctl items (I3, M3/M4) for later; re-verify M3/M4 on resolute.
