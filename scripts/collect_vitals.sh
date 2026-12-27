#!/usr/bin/env bash
# collect_vitals.sh — gather this machine's vitals, write {hostname}.vitals and
# deliver it to the hub. Runs as root from /etc/cron.d/stix every 10 minutes.
# Quiet on success; one line on stderr on failure (cron mails it).
#
# Format contract: docs/PLAN.md, "Vitals file contract". In short:
#   one key=value per line, split on the first "="; no blank lines;
#   first line schema=1, then current keys, then the history block, last line end=1.
#   Current keys: schema, hostname, timestamp, load, nproc, load_pct, mem_used_pct,
#     root_pct, uptime, ips, zfs, failed_units, last_login, failed_logins,
#     sudo_recent, last_upgrade, updates_available, gpu_util, fail2ban, smart
#   Optional: machine_id (/etc/machine-id, to tell two machines with one hostname apart);
#   home_pct (only when /home is a local file system of its own);
#   probes_hung (the tools that didn't answer in time, only when there are any);
#   one pair per app registered in /etc/stix/apps.d (docs/app-health.md):
#     app_<name>, app_<name>_problems; and apps_dir=unsafe when that folder is unsafe.
#   History: history_count, then history_N_<key> for N = 1 (newest) .. 12, keys:
#     timestamp load load_pct mem_used_pct root_pct zfs failed_units
#     failed_logins gpu_util smart, and home_pct when there was one
#
# Config: /etc/default/stix (STIX_ROLE=hub|node, STIX_HUB_HOST, STIX_HUB_USER).
# No role set means a client-only machine: exit quietly.
#
# The history keys are exactly the keys built into "current" in main.
#
# The functions below take tool output on stdin so tests/collector_test.sh can
# feed them sample text; main only runs when the script is executed.

set -euo pipefail
export LC_ALL=C

readonly SCHEMA=1
readonly HISTORY_MAX=12

CONFIG_FILE="${STIX_CONFIG:-/etc/default/stix}"
STATE_DIR="${STIX_STATE_DIR:-/var/lib/stix}"
# The hub's own disk path, and the same folder as the chrooted vitals account sees it.
HUB_DIR="${STIX_HUB_DIR:-/var/server-status/files}"
REMOTE_DIR="/files"
NODE_KEY="${STIX_NODE_KEY:-/etc/stix/node_key}"
KNOWN_HOSTS="${STIX_KNOWN_HOSTS:-/etc/stix/known_hosts}"
LOCK_FILE="${STIX_LOCK:-/run/stix.lock}"
APPS_DIR="${STIX_APPS_DIR:-/etc/stix/apps.d}"
APPS_MAX=16
APP_READ_SECONDS=5
SMART_MAX_AGE_MIN=1440
# Every probe's tool is stopped after this many seconds, and killed PROBE_GRACE seconds later
# if it ignores that. The client's text names the seconds: PROBE_SECONDS in src/status.rs, to
# be changed together. A tool that hangs would otherwise hold up this run and every later one.
PROBE_SECONDS=20
PROBE_GRACE=2
# The most a tool may write, in bytes. Far more than any of them has to say.
OUTPUT_MAX=1000000
# Every tool the probes run, by the name probes_hung uses for it.
readonly PROBE_TOOLS="df ip zpool systemctl journalctl nvidia-smi rocm-smi smartctl last zcat apt-check apt-get fail2ban-client"
# The tools that ran out of time in this run, one name per line. A file, because the probes
# run in subshells.
HUNG_FILE=""
APT_CHECK=/usr/lib/update-notifier/apt-check
APT_HISTORY=/var/log/apt/history.log
MOUNTINFO=/proc/self/mountinfo
FSTAB=/etc/fstab
# The accounts stix and syncstix log in with, every few minutes or less: not people.
SERVICE_ACCOUNTS="vitals stix syncstix"
# Global, not local to main: the EXIT trap runs after main returns.
OUT_FILE=""

# --- helpers -----------------------------------------------------------------

die() { echo "collect_vitals: $*" >&2; exit 1; }

# `df --output=avail,itotal,iavail` on stdin -> why a write there failed: "disk full" with
# under 64 KB left (a vitals file may not fit), or no inodes left on a filesystem that
# counts them; else "write error".
disk_reason() {
  awk 'NR == 2 { full = ($1 < 64 || ($2 > 0 && $3 == 0)) }
       END { print (full ? "disk full" : "write error") }'
}

# The same for a folder, asking df. With its time limit: a df that hangs must not hold the run
# and the lock, and then the reason is "write error".
write_reason() { TOOL_SUBJECT="$1" run df --output=avail,itotal,iavail "$1" | disk_reason || true; }

# The file being written, for on_exit: a write that fails under `set -e` ends the script
# there, and on_exit turns that into the single error line (testbed MU-17).
WRITING=""
on_exit() {
  local rc=$?
  rm -f "${OUT_FILE:-}" "$STATE_DIR/history.tmp" "$HUNG_FILE"
  if [ "$rc" -ne 0 ] && [ -n "$WRITING" ]; then
    # fd 3 is the real stderr: the exit can come from inside a block whose own stderr
    # is /dev/null.
    echo "collect_vitals: can't write $WRITING: $(write_reason "${WRITING%/*}")" >&3
  fi
}

# Sets PROC_GROUP and PROC_START, the process group and the start time in ticks since boot, for
# process $1: fields 5 and 22 of its stat file. Both are empty when it is gone, a zombie
# included. The command's name, in brackets before them, can hold anything, so they are
# counted from its last bracket. No subshell: survivor reads every process.
read_process() {
  local stat="" f
  PROC_GROUP="" PROC_START=""
  { IFS= read -r -d '' stat < "/proc/$1/stat" || true; } 2>/dev/null
  read -ra f <<<"${stat##*) }"
  case "${f[0]:-Z}" in Z|X) return 0 ;; esac
  PROC_GROUP="${f[2]:-}" PROC_START="${f[19]:-}"
}

# "PID START" of a process that is left in process group $1, or nothing.
survivor() {
  local dir
  for dir in /proc/[0-9]*; do
    read_process "${dir#/proc/}"
    if [ "$PROC_GROUP" = "$1" ]; then echo "${dir#/proc/} $PROC_START"; return; fi
  done
}

# Tools that survived being killed, so that none is started again while its old process is
# there: they would pile up, one per run. One file per tool, `stuck.NAME` in STATE_DIR, a line
# "BOOT PID START SUBJECT" per process. The start time tells a process from a later one with
# the same id, the boot id one from before a reboot.

# is_stuck NAME SUBJECT: whether that tool is still there from an earlier run. Lines of
# processes that are gone, or that make no sense, are dropped; STUCK gets the others.
STUCK=""
is_stuck() {
  local file="$STATE_DIR/stuck.$1" text="" now boot pid start subject rc=1
  STUCK=""
  if [ -L "$file" ] || [ ! -f "$file" ]; then
    # No plain file is not ours, and reading it could hang. A folder stays, and is no record.
    if [ -L "$file" ] || [ -e "$file" ]; then rm -f "$file" 2>/dev/null || true; fi
    return 1
  fi
  # Room for dozens of lines. One cut off at the end is dropped: its subject isn't whole.
  { IFS= read -r -N 4096 text < "$file" || true; } 2>/dev/null
  [ "${#text}" -lt 4096 ] || text="${text%$'\n'*}"
  now=$(boot_id)
  while read -r boot pid start subject; do
    case "$pid" in ''|*[!0-9]*) continue ;; esac
    [ "$boot" = "$now" ] || continue
    read_process "$pid"
    if [ -z "$start" ] || [ "$PROC_START" != "$start" ]; then continue; fi
    STUCK+="$boot $pid $start $subject"$'\n'
    [ "$subject" != "$2" ] || rc=0
  done <<<"$text"
  if [ -z "$STUCK" ]; then rm -f "$file" 2>/dev/null || true
  elif [ "$STUCK" != "$text" ]; then write_stuck "$1"
  fi
  return "$rc"
}

# Writes STUCK as the record of tool $1, through a new file and a rename: never through a link.
# That it can't be written is no reason to stop.
write_stuck() {
  local tmp
  tmp=$(mktemp "$STATE_DIR/out.XXXXXX" 2>/dev/null) || return 0
  { printf '%s' "$STUCK" > "$tmp" && mv -fT "$tmp" "$STATE_DIR/stuck.$1"; } 2>/dev/null || rm -f "$tmp"
}

boot_id() { cat /proc/sys/kernel/random/boot_id 2>/dev/null || true; }

# What the last `limited` found: OUTCOME is empty when the tool ended, else `hung` or `cut`
# (it wrote more than OUTPUT_MAX, or `relay` was killed; 141 is a reader that had enough). Not the
# exit status: smartctl's can be any number, 124 included. SURVIVOR is "PID START" of what could
# not be killed.
OUTCOME=""
SURVIVOR=""

# guarded NAME SUBJECT SECONDS TOOL...: `limited`, but hung at once when is_stuck. NAME is
# ours, never a tool's output: it becomes a file name.
guarded() {
  local name="$1" subject="$2" rc=0
  shift 2
  if is_stuck "$name" "$subject"; then OUTCOME="hung"; return 124; fi
  limited "$@" || rc=$?
  if [ -n "$SURVIVOR" ]; then STUCK+="$(boot_id) $SURVIVOR $subject"$'\n'; write_stuck "$name"; fi
  return "$rc"
}

# Copies stdin to stdout. More than OUTPUT_MAX bytes make it fail, but not with ENDLESS_OK.
# One process, whichever way: a child of it would outlive its kill and hold the caller's pipe.
relay() {
  local part="" size=0
  [ -z "${ENDLESS_OK:-}" ] || exec cat
  while IFS= read -r -N 65536 part || [ -n "$part" ]; do
    size=$((size + ${#part}))
    [ "$size" -le "$OUTPUT_MAX" ] || exit 1
    printf '%s' "$part"
  done
}

# supervise FD TOOL...: runs the tool, its output through `relay` to FD, and writes what
# happens to stdout, a line each: "COPIER PID" (relay's process and the tool's), the tool's
# exit status, relay's. It has no time limit of its own: `limited` watches the clock.
# Each `wait` is for one process, by its id. Don't use `wait -n` for "this one or a timer":
# bash (seen in 5.3) doesn't notice a child that ends just before it goes to sleep, and sleeps
# on till the timer ends. That took 20 seconds, or called a quick tool hung.
supervise() {
  local to="$1" out copier pid rc=0 fd
  shift
  # A HUP or TERM can reach this process too. INT can't: bash ignores it in the background.
  # shellcheck disable=SC2064  # $! as it is then
  trap 'kill -KILL -- "-$!" "$!"; exit' HUP TERM
  exec 3>&- 9>&-
  # Inside a `{ ...; } 2>file` bash keeps the outer file open under a number from 10 up, cron's
  # pipe for one. This process can outlive the run, so it lets go of them. 255 is the script.
  for fd in "/proc/$BASHPID/fd"/[0-9][0-9]*; do
    fd="${fd##*/}"
    if [ "$fd" != "$to" ] && [ "$fd" != 255 ]; then exec {fd}>&-; fi
  done
  exec {out}> >(exec >&"$to" {to}>&-; relay); copier=$!
  setsid "$@" >&"$out" {out}>&- {to}>&- & pid=$!
  exec {out}>&- {to}>&-
  echo "$copier $pid"
  wait "$pid" || rc=$?
  # Its children go with it: they would hold its output.
  kill -KILL -- "-$pid" || true
  echo "$rc"
  rc=0; wait "$copier" || rc=$?
  echo "$rc"
}

# still_runs PID START: whether that very process is there, and not as a zombie.
still_runs() { read_process "$1"; [ -n "$PROC_START" ] && [ "$PROC_START" = "$2" ]; }

# told SECONDS PID START: waits for the supervisor's next line, about process PID, and puts it
# in TOLD. Fails only when the time is up and that process is seen to be running. One that
# can't be found has ended, whatever became of the line: then TOLD is 137, as if killed.
TOLD=""
told() {
  local rc=0 rest=""
  TOLD=""
  IFS= read -r -t "$1" -u "$note" TOLD || rc=$?
  [ "$rc" -ne 0 ] || return 0
  if [ "$rc" -gt 128 ]; then
    if still_runs "$2" "$3"; then return 1; fi
    # It ended as the time ran out, and the line, or the rest of it, is on its way.
    IFS= read -r -t "$PROBE_GRACE" -u "$note" rest || true
    TOLD+="$rest"
  fi
  TOLD="${TOLD:-137}"
}

# limited SECONDS TOOL...: run a tool (never a shell function) for at most that long, stdout
# only. Gives its exit status, or 124 when it hung or was cut: see OUTCOME.
# `timeout` is not enough: Ubuntu's kills only the tool, whose children go on holding its
# output, and it waits for ever for a tool that is stuck in the kernel (a dead disk or pool).
# So the tool gets a session, and with it a process group, of its own, and the group is
# killed when the tool ends or its time is up. If even that doesn't end it, it is left behind.
# It then holds neither the lock (9), nor cron's mail (3), nor the caller's pipe: only `relay`
# writes to that, and it can be stopped. Being on its own, the tool doesn't see Ctrl-C, so the
# traps pass it on. (Under `set -m` setsid would fork, and none of this would work.)
limited() {
  local limit="$1" rc=0 to note="" supervisor="" copier="" pid="" copier_start start sig
  shift
  OUTCOME="" SURVIVOR=""
  {
    # shellcheck disable=SC2064  # this signal, now
    for sig in INT TERM HUP; do trap "interrupted $sig" "$sig"; done
    exec {to}>&1
    exec {note}< <(supervise "$to" "$@"); supervisor=$!
    exec {to}>&-
    # No time limit: only bash itself has a hand in this line.
    read -r -u "$note" copier pid || true
    # Nothing when it has ended already.
    read_process "${copier:-0}"; copier_start="$PROC_START"
    read_process "${pid:-0}"; start="$PROC_START"
    if told "$limit" "$pid" "$start"; then
      rc="$TOLD"
      # What the tool wrote is still on its way; if that doesn't end, the answer isn't whole.
      if ! told "$PROBE_GRACE" "$copier" "$copier_start"; then OUTCOME="hung"
      elif [ "$TOLD" -ne 0 ] && [ "$TOLD" -ne 141 ]; then OUTCOME="cut"
      fi
    else
      OUTCOME=hung
      kill -TERM -- "-$pid" || true
      told "$PROBE_GRACE" "$pid" "$start" || true
      kill -KILL -- "-$pid" || true
      # The supervisor ends when the tool and its output have.
      while read -r -t 1 -u "$note" TOLD; do :; done
      SURVIVOR=$(survivor "$pid")
      # It may only be on its way out: look again before calling it stuck.
      [ -z "$SURVIVOR" ] || { sleep 1; SURVIVOR=$(survivor "$pid"); }
    fi
    # Whoever is left: nobody, when all went well.
    if still_runs "${copier:-0}" "$copier_start"; then kill -KILL "$copier" || true; fi
    if [ "$OUTCOME" = hung ] || [ "$rc" -eq 137 ]; then
      kill -KILL "$supervisor" || true
      [ -z "$pid" ] || kill -KILL -- "-$pid" || true
    fi
    exec {note}<&-
    trap - INT TERM HUP
  } 2>/dev/null
  [ -z "$OUTCOME" ] || rc=124
  return "$rc"
}

# A signal while a tool runs: stop the tool too, then go the way the signal wants. The names
# are `limited`'s own.
interrupted() {
  # So early that the ids aren't known yet.
  if [ -z "$pid" ] && [ -n "$note" ]; then read -r -t 2 -u "$note" copier pid || true; fi
  # The tool itself too, in case it has no group yet.
  if [ -n "$pid" ]; then kill -KILL -- "-$pid" || true; kill -KILL "$pid" "$copier" || true; fi
  [ -z "$supervisor" ] || kill -KILL "$supervisor" || true
  trap - "$1"
  kill -s "$1" "$BASHPID"
}

# A probe's tool under PROBE_SECONDS. Fails only when there is no whole answer: it ran out of
# time, wrote too much or was killed (137). So `out=$(run tool | parser) || out=unknown` never
# takes half an answer for a whole one; that needs pipefail, and a parser that doesn't fail
# itself. TOOL_NAME: its name when that isn't the first word. TOOL_SUBJECT: what it is asked
# about, when it can hang for one and not another. ENDLESS_OK: any amount of output is fine,
# because the parser keeps only a line or a number of it. MUST_SUCCEED: an exit status other
# than 0 is no answer either, for a tool whose silence means something. One that ran out of
# time, or is still stuck from an earlier run, is noted in HUNG_FILE.
run() {
  local rc=0 name="${TOOL_NAME:-${1##*/}}"
  guarded "$name" "${TOOL_SUBJECT:-}" "$PROBE_SECONDS" "$@" || rc=$?
  # Not when the file is gone: this can be a tool that nobody waited for, after the run.
  [ "$OUTCOME" != hung ] || [ ! -e "$HUNG_FILE" ] || printf '%s\n' "$name" >> "$HUNG_FILE" || true
  [ -z "$OUTCOME" ] && [ "$rc" -ne 137 ] && { [ -z "${MUST_SUCCEED:-}" ] || [ "$rc" -eq 0 ]; }
}

# Print key=value with the value made safe for the format.
kv() {
  local key="$1" val="$2"
  val="${val//$'\n'/ }"
  val="${val//=/ }"
  val=$(printf '%s' "$val" | tr -d '[:cntrl:]')
  printf '%s=%s\n' "$key" "$val"
}

# Any date string `date -d` understands, read as local time unless it carries
# an offset, printed as UTC ISO. Empty or unparsable input prints nothing.
utc_iso() {
  local epoch
  [ -n "${1:-}" ] || return 0
  epoch=$(date -d "$1" +%s 2>/dev/null) || return 0
  date -u -d "@$epoch" +%Y-%m-%dT%H:%M:%SZ
}

is_root() { [ "$(id -u)" -eq 0 ]; }

# Join text into one line: newlines become "; ", control characters and
# blank lines dropped, bytes outside printable ASCII shown as "?" (so the cut
# cannot split a character), cut to its last 300 characters (ssh puts its verdict last).
one_line() {
  printf '%s\n' "$1" | LC_ALL=C awk '{ gsub(/[[:cntrl:]]/, ""); gsub(/[^ -~]/, "?") } NF { out = out (out == "" ? "" : "; ") $0 }
                             END { n = length(out); print (n <= 300 ? out : "..." substr(out, n - 296)) }'
}

# --- parsers (stdin -> stdout) ------------------------------------------------

# `ip -4 -o addr show`: addresses, wg* first, skipping loopback and bridges.
parse_ips() {
  awk '$2 == "lo" || $2 ~ /^(docker|br-|veth|virbr|lxdbr)/ { next }
       { split($4, a, "/"); if ($2 ~ /^wg/) wg = wg " " a[1]; else other = other " " a[1] }
       END { s = wg other; sub(/^ /, "", s); print s }'
}

# `zpool status -x`: healthy, not_healthy, not_present or unknown.
parse_zfs() {
  local out
  out=$(cat)
  if [ -z "$out" ]; then echo unknown
  elif grep -q 'all pools are healthy' <<<"$out"; then echo healthy
  elif grep -q 'no pools available' <<<"$out"; then echo not_present
  else echo not_healthy
  fi
}

# `last -w --time-format iso`: "user <time as printed>" for the newest real
# login, or nothing. The time is the first ISO field, wherever host sits.
parse_last_login() {
  awk -v service=" $SERVICE_ACCOUNTS " 'NF == 0 { next }
       index(service, " " $1 " ") || $1 == "reboot" || $1 == "shutdown" { next }
       $1 == "wtmp" || $1 == "btmp" || $1 == "wtmpdb" { next }
       { for (i = 2; i <= NF; i++) if ($i ~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T/) { print $1, $i; exit } }'
}

# What says that someone logged in, for journalctl: logind's record of a new session, whatever
# way it was opened (console, desktop, SSH), and the SSH server's lines, for a system whose
# logins get no session (no libpam-systemd). Any user can log under any SYSLOG_IDENTIFIER, so
# sshd's lines must come from a process of root's too: the fields that start with _ are
# journald's own.
LOGIN_RECORDS=(_SYSTEMD_UNIT=systemd-logind.service MESSAGE_ID=8d45620c1a4348dbb17410da57c60c66
  + SYSLOG_IDENTIFIER=sshd SYSLOG_IDENTIFIER=sshd-session _UID=0)

# Those records, newest first (`journalctl -r -o json`, one object per line): "user @EPOCH" for
# the newest login of a person, or nothing. Of the sessions only class `user` (`user-early` for
# root): not a display manager's `greeter`, nor what a login starts for itself (`manager`).
# A quote inside a text is written \", so a text can't look like a field: "NAME":" is one. Of
# the escapes only \\ is read (DOM\user from winbind); a value with another one is no name.
# TYPE is `tty` over SSH as well as on the console, and the seat isn't recorded. LEADER is the
# process that logged the user in; over SSH, sshd's "Accepted" line has that number as its _PID.
parse_session_login() {
  awk -v service=" $SERVICE_ACCOUNTS " '
       function field(name) {
         if (!match($0, "\"" name "\" ?: ?\"([^\"\\\\]|\\\\\\\\)*\"")) return ""
         name = substr($0, RSTART, RLENGTH - 1); sub(/^"[^"]*" ?: ?"/, "", name)
         gsub(/\\\\/, "\\", name); return name
       }
       { user = field("USER_ID"); class = field("CLASS"); at = substr(field("__REALTIME_TIMESTAMP"), 1, 10)
         if (user == "" && split(field("MESSAGE"), word, " ") > 4 && word[1] == "Accepted" && word[3] == "for" &&
             word[2] ~ /^(publickey|password|keyboard-interactive.*)$/) { user = word[4]; class = "user" }
         if (user != "" && at != "" && class ~ /^user(-|$)/ && !index(service, " " user " ")) { print user, "@" at; exit }
       }'
}

# apt history log(s), oldest first: local "YYYY-MM-DD HH:MM:SS" of the newest
# run that upgraded something, or nothing.
parse_last_upgrade() {
  awk '/^Start-Date:/ { start = $2 " " $3 }
       /^Upgrade:/ { last = start }
       END { if (last != "") print last }'
}

# sshd journal lines (`-o short-iso`, oldest first): how many logins failed. Every wrong
# password counts, also when the right one follows. A user who doesn't exist counts once, or as
# often as a password was tried. sshd writes no line for a refused key (only at LogLevel VERBOSE,
# where each counts unless the login succeeds) or an unanswered password prompt, only how the
# connection ended: one that named a user, didn't get in and has nothing else counted adds 1.
# One that never named a user (a port scan, a check whether sshd is there) doesn't count.
# All lines of a connection carry one process id. It is forgotten at the line that ends it: the
# id comes round again, and in an attack there are hundreds of thousands. Those that never get
# such a line are dropped KEEP at a time, which at worst counts an open one once more.
parse_failed_logins() {
  awk 'function forget() { if (id in counted) kept--; delete counted[id]; delete no_user[id]; delete keys[id] }
       function count() { n++; if (!(id in counted)) { counted[id]; if (++kept > KEEP) drop() } }
       function drop() { split("", counted); split("", no_user); split("", keys); kept = 0 }
       BEGIN { KEEP = 1000 }
       $3 !~ /^sshd/ { next }
       { id = $3; what = $4 }
       # "message repeated N times: [ ... ]", as some log services fold repeats. It counts once.
       what == "message" { what = $9 }
       what == "Accepted" { n -= keys[id]; forget(); next }
       what == "Invalid" { count(); no_user[id]++; next }
       what == "Failed" && / Failed (password|publickey|keyboard-interactive[^ ]*) for / {
         # The line that said there is no such user has counted the first try.
         if (/ for invalid user / && no_user[id] > 0) { no_user[id]--; next }
         count(); if ($5 == "publickey") keys[id]++
         next }
       what ~ /^(Connection|Disconnected|Disconnecting)$/ && / (closed by|reset by|from|Disconnecting) (authenticating|invalid) user / {
         if (!(id in counted)) n++
         forget(); next }
       what == "error:" && / maximum authentication attempts exceeded for / { if (!(id in counted)) count() }
       END { print n + 0 }'
}

# sudo journal lines (short-iso): who used sudo and when, for the last 5 uses,
# "user UTC-time" records "|"-separated, or nothing. Command lines are left out:
# any vitals key can read every file on the hub (audit M5).
parse_sudo() {
  local t user out=""
  while read -r t _ _ user _; do
    case "$user" in ''|*[!A-Za-z0-9._-]*) user="?" ;; esac
    out="${out:+$out|}$user $(utc_iso "$t")"
  done < <(grep 'COMMAND=' | tail -n 5)
  printf '%s\n' "$out"
}

# `nvidia-smi --query-gpu=utilization.gpu --format=csv,noheader,nounits` or
# `rocm-smi --showuse`: the highest GPU use in %, or nothing.
parse_gpu() {
  awk '{ v = $NF; gsub(/[^0-9]/, "", v); if (v != "" && (best == "" || v + 0 > best + 0)) best = v }
       END { if (best != "") print best }'
}

# `fail2ban-client status`: jail names, one per line.
parse_jail_list() {
  awk -F':' '/Jail list/ { gsub(/[ \t]/, "", $2); n = split($2, j, ","); for (i = 1; i <= n; i++) if (j[i] != "") print j[i] }'
}

# `fail2ban-client status <jail>`: currently banned count.
parse_banned() {
  awk -F':' '/Currently banned/ { gsub(/[ \t]/, "", $2); print $2 + 0; exit }'
}

# `smartctl -H`: ok, failed, or nothing when no verdict was printed.
parse_smart_health() {
  awk '/FAILED/ { v = "failed"; exit }
       /PASSED|SMART Health Status: OK/ { v = "ok" }
       END { if (v != "") print v }'
}

# Old history block on stdin -> the same samples one step older, at most
# HISTORY_MAX - 1 of them, so the current sample can become history_1.
shift_history() {
  awk -v max="$HISTORY_MAX" 'match($0, /^history_[0-9]+_/) {
       n = substr($0, 9, RLENGTH - 9) + 1
       if (n <= max) print "history_" n "_" substr($0, RLENGTH + 1) }'
}

# Number of distinct samples in a history block on stdin.
count_history() {
  awk 'match($0, /^history_[0-9]+_/) { seen[substr($0, 9, RLENGTH - 9)] = 1 }
       END { n = 0; for (k in seen) n++; print n }'
}

# --- probes -------------------------------------------------------------------

probe_failed_units() {
  local out
  out=$(run systemctl --failed --no-legend --plain | awk '{ print $1 }' | paste -sd ' ' -) || out=unknown
  echo "${out:-none}"
}

# _UID=0: any user can log as "sshd", but sshd writes these lines from a process of root's.
probe_failed_logins() {
  local n
  command -v journalctl >/dev/null 2>&1 || { echo unknown; return; }
  n=$(ENDLESS_OK=1 run journalctl -S -60min --no-pager -o short-iso -t sshd -t sshd-session _UID=0 | parse_failed_logins) || n=unknown
  echo "$n"
}

# /etc/machine-id: 32 lowercase hex digits, or unknown.
parse_machine_id() {
  local id
  IFS= read -r id || true
  case "$id" in
    *[!0-9a-f]*|'') echo unknown ;;
    *) [ "${#id}" -eq 32 ] && echo "$id" || echo unknown ;;
  esac
}

probe_machine_id() {
  parse_machine_id < /etc/machine-id 2>/dev/null || echo unknown
}

probe_sudo() {
  local out
  command -v journalctl >/dev/null 2>&1 || { echo unknown; return; }
  out=$(ENDLESS_OK=1 run journalctl -t sudo -n 200 --no-pager -o short-iso | parse_sudo) || out=unknown
  echo "${out:-none}"
}

# `last` first (wtmp); where it is not installed, as on stock 26.04 and 26.10, the journal.
# Both list the newest first and hold every kind of login, so one found before the time ran
# out stands; none found is then `unknown`, not `none`, and the journal can't settle it for
# `last`. journalctl also ends well when there is no journal, so an empty answer counts only
# when it has anything at all to show.
probe_last_login() {
  local line="" user when
  if command -v last >/dev/null 2>&1; then
    # No row limit: syncstix alone can fill any number. The parser stops at the first person.
    # `read` returns as soon as there is a line; the rest ends by itself, without the lock.
    IFS= read -r line < <(exec 3>&- 9>&-; ENDLESS_OK=1 run last -w --time-format iso | parse_last_login) \
      || wait "$!" || { echo unknown; return; }
  fi
  if [ -z "$line" ] && command -v journalctl >/dev/null 2>&1; then
    IFS= read -r line < <(exec 3>&- 9>&-; ENDLESS_OK=1 MUST_SUCCEED=1 run journalctl -q -r --no-pager -o json \
      --output-fields=MESSAGE,USER_ID,CLASS "${LOGIN_RECORDS[@]}" | parse_session_login) || wait "$!" || { echo unknown; return; }
    [ -n "$line" ] || [ -n "$(run journalctl -q -n 1 --no-pager -o cat)" ] || { echo unknown; return; }
  elif [ -z "$line" ] && ! command -v last >/dev/null 2>&1; then
    echo unknown; return
  fi
  [ -n "$line" ] || { echo none; return; }
  user="${line%% *}"
  when=$(utc_iso "${line#* }")
  echo "$user ${when:-unknown}"
}

# The older log only when the newer one has no upgrade.
probe_last_upgrade() {
  local raw="" when
  [ -f "$APT_HISTORY" ] && raw=$(parse_last_upgrade 2>/dev/null < "$APT_HISTORY")
  if [ -z "$raw" ] && [ -f "$APT_HISTORY.1.gz" ]; then
    raw=$(ENDLESS_OK=1 run zcat "$APT_HISTORY.1.gz" | parse_last_upgrade) || raw=""
  fi
  when=$(utc_iso "$raw")
  echo "${when:-unknown}"
}

probe_updates() {
  local counts n
  if [ -x "$APT_CHECK" ]; then
    # apt-check prints "upgrades;security" on stderr.
    # shellcheck disable=SC2016  # "$1" is for the inner sh
    counts=$(TOOL_NAME=apt-check run sh -c 'exec "$1" 2>&1 >/dev/null' sh "$APT_CHECK") || counts=""
    n="${counts%%;*}"
  elif command -v apt-get >/dev/null 2>&1; then
    n=$(run apt-get -s -o Debug::NoLocking=1 upgrade | { grep -c '^Inst ' || true; }) || n=""
  fi
  case "${n:-}" in
    ''|*[!0-9]*) echo unknown ;;
    0) echo no ;;
    *) echo yes ;;
  esac
}

probe_gpu() {
  local out=""
  if command -v nvidia-smi >/dev/null 2>&1; then
    out=$(run nvidia-smi --query-gpu=utilization.gpu --format=csv,noheader,nounits | parse_gpu) || out=""
  elif command -v rocm-smi >/dev/null 2>&1; then
    out=$(run rocm-smi --showuse | grep 'GPU use' | parse_gpu) || out=""
  else
    echo not_present; return
  fi
  echo "${out:-unknown}"
}

probe_fail2ban() {
  local status jail n banned=0
  command -v fail2ban-client >/dev/null 2>&1 || { echo not_present; return; }
  is_root || { echo unknown; return; }
  status=$(run fail2ban-client status) || status=""
  [ -n "$status" ] || { echo unknown; return; }
  while read -r jail; do
    n=$(run fail2ban-client status "$jail" | parse_banned) || { echo unknown; return; }
    banned=$((banned + ${n:-0}))
  done < <(printf '%s\n' "$status" | parse_jail_list)
  echo "banned $banned"
}

probe_zfs() {
  local out
  command -v zpool >/dev/null 2>&1 || { echo not_present; return; }
  out=$(run zpool status -x | parse_zfs) || out=unknown
  echo "$out"
}

# How full the file system of a folder is, in percent. TOOL_SUBJECT, so that a df that is stuck
# on /home doesn't keep the root from being asked.
used_pct() {
  local pct
  pct=$(TOOL_SUBJECT="${1#/}" run df -P "$1" | awk 'NR == 2 { gsub(/%/, "", $5); print $5 }') || pct=unknown
  [[ "$pct" =~ ^[0-9]+$ ]] || pct=unknown
  echo "$pct"
}

probe_root_pct() { used_pct /; }

# /proc/self/mountinfo on stdin -> what is mounted on /home: `own`, a local file system that
# isn't the root's; `other`, something to leave alone; or `nothing`. Read from the kernel's
# list, because asking a dead network folder could hang, and asking an automounted one mounts
# it. The last line for a place is the one on top. Same device as the root: a bind mount or a
# btrfs subvolume, which fills up with it. Local is what sits on a block device, or ZFS.
home_mount() {
  awk '$5 == "/" { root = $3 }
       $5 == "/home" {
         dev = $3
         for (i = 7; i < NF && $i != "-"; i++);
         type = $(i + 1); source = $(i + 2)
       }
       END {
         if (dev == "") print "nothing"
         else if (dev != root && (type == "zfs" || (source ~ /^\/dev\// && type !~ /^fuse\./))) print "own"
         else print "other"
       }'
}

# /etc/fstab on stdin -> whether a local file system for /home should be mounted from boot.
home_expected() {
  awk '$1 !~ /^#/ && $2 ~ /^\/home\/?$/ && $4 !~ /(^|,)(noauto|bind|rbind|x-systemd\.automount)(,|$)/ {
         if ($3 == "zfs" || $1 ~ /^(\/dev\/|(UUID|LABEL|PARTUUID|PARTLABEL|ID)=)/) found = 1
       }
       END { exit !found }'
}

# Nothing when /home has no local file system of its own; `unknown` when it should have a
# value: df gave none, or it is in fstab and not mounted.
probe_home_pct() {
  case "$(home_mount 2>/dev/null < "$MOUNTINFO" || true)" in
    own) used_pct /home ;;
    nothing) if home_expected 2>/dev/null < "$FSTAB"; then echo unknown; fi ;;
  esac
}

probe_ips() {
  local ips
  ips=$(run ip -4 -o addr show | parse_ips) || ips=unknown
  echo "$ips"
}

# The tools noted in HUNG_FILE, each once, in the order of PROBE_TOOLS.
probes_hung() {
  local tool out=""
  for tool in $PROBE_TOOLS; do
    if grep -qxF -e "$tool" "$HUNG_FILE" 2>/dev/null; then out="${out:+$out }$tool"; fi
  done
  echo "$out"
}

# SMART once a day; the result is kept in STATE_DIR between runs. A drive that
# hangs is passed over, but the second one ends the round, so a hung controller costs two
# limits and not one per drive. A drive whose smartctl is stuck counts as hung. A hang means
# `unknown`, unless a drive that answered has failed, and that result is not kept: the next
# run asks again.
probe_smart() {
  local result="$STATE_DIR/smart" line drives verdict checked=0 failed=0 hung=0
  local -a args
  command -v smartctl >/dev/null 2>&1 || { echo not_present; return; }
  is_root || { echo unknown; return; }
  if [ -f "$result" ] && [ -z "$(find "$result" -mmin +"$SMART_MAX_AGE_MIN" 2>/dev/null)" ]; then
    cat "$result"; return
  fi
  drives=$(run smartctl --scan) || { echo unknown; return; }
  while read -r line; do
    line="${line%%#*}"
    read -ra args <<<"$line"
    [ "${#args[@]}" -gt 0 ] || continue
    verdict=$(TOOL_SUBJECT="${args[*]}" run smartctl -H "${args[@]}" | parse_smart_health) || {
      hung=$((hung + 1))
      [ "$hung" -lt 2 ] || break
      continue
    }
    case "$verdict" in
      ok) checked=$((checked + 1)) ;;
      failed) checked=$((checked + 1)); failed=1 ;;
    esac
  done <<<"$drives"
  if [ "$failed" -eq 1 ]; then verdict=warning
  elif [ "$hung" -gt 0 ]; then verdict=unknown
  elif [ "$checked" -gt 0 ]; then verdict=healthy
  else verdict=not_present
  fi
  [ "$hung" -gt 0 ] || { printf '%s\n' "$verdict" > "$result.tmp" && mv -f "$result.tmp" "$result"; }
  echo "$verdict"
}

# --- app health (docs/app-health.md) ------------------------------------------

# App names: 1-32 of [a-z0-9-], starting with a letter or digit.
valid_app_name() {
  # Not ending in -problems: app_<name>_problems is the problems key of app <name>, so
  # such an app would hide itself or clash with another (audit A-M6).
  [[ "$1" =~ ^[a-z0-9][a-z0-9-]{0,31}$ ]] && [[ "$1" != *-problems ]]
}

# app name -> vitals key: resolve-sync -> app_resolve_sync
app_key() {
  printf 'app_%s' "${1//-/_}"
}

# Problem lines on stdin -> at most 5 cleaned records joined with "|":
# control characters removed, other non-ASCII bytes become "?", "|" and "="
# removed, trimmed, blank lines dropped, each cut to 120 characters.
clean_records() {
  tr -d '\000-\011\013-\037\177' | tr -c '\n\040-\176' '?' \
    | awk '{ gsub(/[|=]/, ""); sub(/^ +/, ""); sub(/ +$/, "")
             if ($0 == "") next
             out = out (n++ ? "|" : "") substr($0, 1, 120)
             if (n == 5) exit }
           END { print out }'
}

# A registration on stdin -> "ok <max_age_minutes> <health path>" or
# "bad <reason>". Blank and # lines are ignored; anything else unknown is bad.
parse_registration() {
  awk 'BEGIN { max = 15 }
       /^[ \t]*$/ || /^[ \t]*#/ { next }
       /^health=/ { path = substr($0, 8); next }
       /^max_age_minutes=/ { m = substr($0, 17); if (m !~ /^[0-9]+$/ || m + 0 < 2 || m + 0 > 2880) bad = "max_age_minutes must be 2-2880"; else max = m + 0; next }
       { bad = "unexpected line" }
       END {
         if (bad == "" && path == "") bad = "health= missing"
         if (bad == "" && length(path) > 1024) bad = "health path over 1024 characters"
         if (bad == "" && (path !~ /^\/[A-Za-z0-9._\/-]+$/ || index(path, "..") > 0)) bad = "bad health path"
         if (bad != "") print "bad", bad; else print "ok", max, path
       }'
}

# A health file on stdin -> first line "ok", "problem" or "unknown <reason>",
# then for "problem" the raw problem: lines (cleaned by the caller).
parse_health() {
  awk 'NR == 1 { sub(/\r$/, ""); if ($0 != "format: app-health/1") { print "unknown unknown format"; bad = 1; exit } next }
       { sub(/\r$/, "") }
       /^state: / { states++; st = substr($0, 8); next }
       /^problem: / { p[++n] = substr($0, 10); next }
       END {
         if (bad) exit
         if (NR == 0) { print "unknown unknown format"; exit }
         if (states != 1 || (st != "ok" && st != "problem")) { print "unknown no state"; exit }
         print st
         if (st == "problem") for (i = 1; i <= n; i++) print p[i]
       }'
}

# Owner uid, octal mode and type of a path, without following a final link.
file_facts() {
  stat -c '%u %a %F' -- "$1" 2>/dev/null
}

# True when a path's facts allow trusting it: the right type, owned by root
# (or by the running user, for normal-user test runs), not writable by group
# or others.
trusted() {
  local facts="$1" want="$2" uid mode type
  read -r uid mode type <<<"$facts"
  case "$want:$type" in
    regular:"regular file"|regular:"regular empty file"|directory:directory) ;;
    *) return 1 ;;
  esac
  [ "$uid" = "0" ] || [ "$uid" = "$(id -u)" ] || return 1
  [ $(( 8#$mode & 8#022 )) -eq 0 ]
}

# Why a path failed trusted(), for the record.
untrusted_reason() {
  local uid mode type
  read -r uid mode type <<<"$1"
  if [ -z "$uid" ]; then echo "registration could not be read"
  elif [ "$uid" != "0" ] && [ "$uid" != "$(id -u)" ]; then echo "registration not owned by root"
  elif [ "$type" != "regular file" ] && [ "$type" != "regular empty file" ]; then echo "registration is not a regular file"
  else echo "registration writable by group or others"
  fi
}

# Reads a health file as nobody (or directly when not root): prints its
# modification time, then at most 4 KB of it. Exit 4 = not readable by others,
# 5 = not a regular file, 124 = too slow.
read_health() {
  local path="$1"
  # Single quotes on purpose: "$1" is expanded by the inner sh, not here.
  # shellcheck disable=SC2016
  local script='test -r "$1" || exit 4; test -f "$1" || exit 5; stat -c %Y -- "$1" && head -c 4096 -- "$1"'
  if is_root; then
    guarded health "$path" "$APP_READ_SECONDS" runuser -u nobody -- sh -c "$script" sh "$path"
  else
    guarded health "$path" "$APP_READ_SECONDS" sh -c "$script" sh "$path"
  fi
}

# One app -> "state<TAB>records" for its two keys.
judge_app() {
  local reg="$1" facts verdict max path out rc mtime body result records now
  facts=$(file_facts "$reg")
  if ! trusted "$facts" regular; then
    printf 'unknown\tskipped: %s\n' "$(untrusted_reason "$facts")"
    return
  fi
  verdict=$(parse_registration < "$reg")
  case "$verdict" in
    bad\ *) printf 'unknown\tbad registration: %s\n' "${verdict#bad }"; return ;;
  esac
  read -r _ max path <<<"$verdict"
  # As root: to `nobody`, a file in a folder closed to others would look missing. Not the
  # shell's own test: that one could hang on a dead network folder and take the run with it.
  guarded health "$path" "$APP_READ_SECONDS" test -e "$path"; rc=$?
  case "$rc" in
    0) out=$(read_health "$path"); rc=$? ;;
    1) printf 'problem\tnot updating\n'; return ;;
  esac
  case "$rc" in
    0) ;;
    4) printf 'unknown\thealth file not readable by others\n'; return ;;
    5) printf 'unknown\thealth file is not a regular file\n'; return ;;
    124|137) printf 'unknown\thealth file read timed out\n'; return ;;
    *) printf 'unknown\thealth file could not be read\n'; return ;;
  esac
  mtime="${out%%$'\n'*}"
  body="${out#*$'\n'}"
  [ "$mtime" != "$out" ] || body=""
  now=$(date +%s)
  if ! [[ "$mtime" =~ ^[0-9]+$ ]] || [ $((now - mtime)) -gt $((max * 60)) ]; then
    printf 'problem\tnot updating\n'; return
  fi
  result=$(printf '%s\n' "$body" | parse_health)
  case "${result%%$'\n'*}" in
    ok) printf 'ok\tnone\n' ;;
    problem)
      records=$(printf '%s\n' "$result" | tail -n +2 | clean_records)
      printf 'problem\t%s\n' "${records:-problem reported, no details}" ;;
    *) printf 'unknown\t%s\n' "${result#unknown }" ;;
  esac
}

# All registered apps -> their vitals lines (through kv), in name order.
probe_apps() {
  local reg name key state records count=0 line
  [ -e "$APPS_DIR" ] || return 0
  if ! trusted "$(file_facts "$APPS_DIR")" directory; then
    kv apps_dir unsafe
    return 0
  fi
  for reg in "$APPS_DIR"/*; do
    [ -e "$reg" ] || continue
    name="${reg##*/}"
    valid_app_name "$name" || continue
    key=$(app_key "$name")
    count=$((count + 1))
    if [ "$count" -gt "$APPS_MAX" ]; then
      line=$'unknown\tskipped: more than 16 apps'
    else
      line=$(judge_app "$reg")
    fi
    state="${line%%$'\t'*}"
    records="${line#*$'\t'}"
    kv "$key" "$state"
    kv "${key}_problems" "$records"
  done
}

# --- config and delivery -------------------------------------------------------

# Read STIX_* settings without executing the file.
load_config() {
  local k v
  STIX_ROLE="${STIX_ROLE:-}"; STIX_HUB_HOST="${STIX_HUB_HOST:-}"; STIX_HUB_USER="${STIX_HUB_USER:-vitals}"
  [ -f "$CONFIG_FILE" ] || return 0
  while IFS='=' read -r k v; do
    v="${v%\"}"; v="${v#\"}"
    case "$k" in
      STIX_ROLE) STIX_ROLE="$v" ;;
      STIX_HUB_HOST) STIX_HUB_HOST="$v" ;;
      STIX_HUB_USER) STIX_HUB_USER="$v" ;;
    esac
  done < <(grep -E '^STIX_[A-Z_]+=' "$CONFIG_FILE")
}

deliver_node() {
  local file="$1" host="$2" err rc target
  case "$STIX_HUB_HOST" in ''|-*|*[!A-Za-z0-9.:-]*) die "bad STIX_HUB_HOST in $CONFIG_FILE" ;; esac
  case "$STIX_HUB_HOST" in *:*) target="[$STIX_HUB_HOST]" ;; *) target="$STIX_HUB_HOST" ;; esac
  case "$STIX_HUB_USER" in ''|*[!a-z0-9_-]*) die "bad STIX_HUB_USER in $CONFIG_FILE" ;; esac
  [ -r "$NODE_KEY" ] || die "missing node key $NODE_KEY (run: sudo stix setup node)"
  chmod 640 "$file"
  # scp's and ssh's messages are folded into our single error line (one stderr line per failure);
  # no -q, which would hide ssh's reason ("Connection timed out", "Host key verification failed").
  err=$(timeout 60 scp -i "$NODE_KEY" \
      -o BatchMode=yes -o ConnectTimeout=10 \
      -o StrictHostKeyChecking=yes -o UserKnownHostsFile="\"$KNOWN_HOSTS\"" \
      -o GlobalKnownHostsFile=/dev/null -o IdentitiesOnly=yes \
      "$file" "${STIX_HUB_USER}@${target}:${REMOTE_DIR}/${host}.vitals" 2>&1 >/dev/null) && return 0
  rc=$?
  [ "$rc" -eq 124 ] && err="timed out after 60 s"
  die "scp to ${STIX_HUB_USER}@${STIX_HUB_HOST} failed: $(one_line "${err:-exit $rc}")"
}

deliver_hub() {
  local file="$1" host="$2" tmp
  # The temp file goes in the folder above, which only root can write (the chroot,
  # /var/server-status). In $HUB_DIR the vitals account could swap it for a symlink
  # between install's chown and chmod, and root would chmod the link's target
  # (audit A-S1). The rename into $HUB_DIR replaces a link, never follows one.
  tmp="${HUB_DIR%/*}/.${host}.tmp"
  if is_root; then
    install -o vitals -g vitals -m 640 "$file" "$tmp" 2>/dev/null \
      || die "can't write $tmp: $(write_reason "${tmp%/*}")"
  else
    # Test runs as a normal user (see docs/test-bot.md): no owner change.
    install -m 640 "$file" "$tmp" 2>/dev/null || die "can't write $tmp: $(write_reason "${tmp%/*}")"
  fi
  mv -f "$tmp" "$HUB_DIR/${host}.vitals" || die "cannot move $tmp into $HUB_DIR"
}

# --- main ----------------------------------------------------------------------

main() {
  local host ts load1 nproc load_pct mem_total mem_avail mem_used_pct root_pct home_pct
  local up_s uptime_h ips hung current history_old history_count ring

  load_config
  case "$STIX_ROLE" in
    '')
      # Not set up: nothing to do. But a node key without a role means the settings were
      # removed (apt purge, then install again): say so instead of stopping quietly.
      [ -e "$NODE_KEY" ] && die "no STIX_ROLE in $CONFIG_FILE, but $NODE_KEY exists: run 'sudo stix setup node --hub ADDR' again"
      exit 0 ;;
    hub|node) ;;
    *) die "unknown STIX_ROLE '$STIX_ROLE' in $CONFIG_FILE" ;;
  esac

  exec 9>"$LOCK_FILE"
  flock -n 9 || exit 0

  mkdir -p "$STATE_DIR" && chmod 700 "$STATE_DIR"
  # Left by a run that was killed; the lock says that none is busy now.
  # A folder with such a name is no reason to stop.
  rm -f "$STATE_DIR"/out.?????? 2>/dev/null || true
  HUNG_FILE=$(mktemp "$STATE_DIR/out.XXXXXX" 2>/dev/null) || HUNG_FILE=""

  host="${STIX_HOSTNAME:-$(hostname -s)}"
  case "$host" in ''|*[!A-Za-z0-9._-]*|.*) die "unusable hostname '$host'" ;; esac

  ts=$(date -u +%Y-%m-%dT%H:%M:%SZ)
  load1=$(awk '{ print $1; exit }' /proc/loadavg)
  nproc=$(nproc)
  load_pct=$(awk -v l="$load1" -v n="$nproc" 'BEGIN { printf "%.0f", (l / n) * 100 }')
  mem_total=$(awk '/^MemTotal:/ { print $2 }' /proc/meminfo)
  mem_avail=$(awk '/^MemAvailable:/ { print $2 }' /proc/meminfo)
  mem_used_pct=$(awk -v t="$mem_total" -v a="$mem_avail" 'BEGIN { printf "%.0f", ((t - a) / t) * 100 }')
  root_pct=$(probe_root_pct)
  home_pct=$(probe_home_pct)
  up_s=$(awk '{ print int($1) }' /proc/uptime)
  uptime_h="$((up_s / 86400))d $(((up_s % 86400) / 3600))h"
  ips=$(probe_ips)

  current=$(
    kv timestamp "$ts"
    kv load "$load1"
    kv load_pct "$load_pct"
    kv mem_used_pct "$mem_used_pct"
    kv root_pct "$root_pct"
    [ -z "$home_pct" ] || kv home_pct "$home_pct"
    kv zfs "$(probe_zfs)"
    kv failed_units "$(probe_failed_units)"
    kv failed_logins "$(probe_failed_logins)"
    kv gpu_util "$(probe_gpu)"
    kv smart "$(probe_smart)"
  )

  history_old=""
  [ -f "$STATE_DIR/history" ] && history_old=$(grep -E '^history_[0-9]+_' "$STATE_DIR/history" || true)
  history_count=$(printf '%s\n' "$history_old" | count_history)

  OUT_FILE=$(mktemp "$STATE_DIR/out.XXXXXX" 2>/dev/null) \
    || die "can't write in $STATE_DIR: $(write_reason "$STATE_DIR")"
  exec 3>&2
  trap on_exit EXIT
  # The shell's own "write error" lines are dropped; on_exit prints one plain line instead.
  WRITING="$OUT_FILE"
  {
    kv schema "$SCHEMA"
    kv hostname "$host"
    kv machine_id "$(probe_machine_id)"
    kv nproc "$nproc"
    printf '%s\n' "$current"
    kv uptime "$uptime_h"
    kv ips "$ips"
    kv last_login "$(probe_last_login)"
    kv sudo_recent "$(probe_sudo)"
    kv last_upgrade "$(probe_last_upgrade)"
    kv updates_available "$(probe_updates)"
    kv fail2ban "$(probe_fail2ban)"
    # After the last probe, so none is missed.
    hung=$(probes_hung)
    [ -z "$hung" ] || kv probes_hung "$hung"
    probe_apps
    kv history_count "$history_count"
    [ -z "$history_old" ] || printf '%s\n' "$history_old"
    kv end 1
  } > "$OUT_FILE" 2>/dev/null

  # This sample becomes history_1 for the next run, whatever happens to delivery.
  ring=$(printf '%s\n' "$current" | sed 's/^/history_1_/'; printf '%s\n' "$history_old" | shift_history)
  WRITING="$STATE_DIR/history"
  printf '%s\n' "$ring" 2>/dev/null > "$STATE_DIR/history.tmp"
  mv -f "$STATE_DIR/history.tmp" "$STATE_DIR/history"
  WRITING=""

  if [ "$STIX_ROLE" = hub ]; then deliver_hub "$OUT_FILE" "$host"
  else deliver_node "$OUT_FILE" "$host"
  fi
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  main "$@"
fi
