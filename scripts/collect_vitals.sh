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
#   smart_warning (only when smart=warning means that a drive warns and none is failing: its words, or empty);
#   smart_last_seen (only when smart=warning means that a drive that was failing is gone: the day);
#   smart_unsure (only when smart=warning means that one was failing of which no name was noted, and a listed drive
#     gives no verdict: failing for 30 days, then maybe);
#   probes_hung (the tools that didn't answer in time, only when there are any);
#   probes_failed (the readings that were asked for and got no answer, READING:TOOL, or none);
#   gpu_card (only with gpu_util=not_present: the graphics cards that no tool here can read, by model or maker);
#   failed_units_ignored (a desktop's failed units that its list ignores, only when there are any);
#   one pair per app registered in /etc/stix/apps.d (docs/app-health.md):
#     app_<name>, app_<name>_problems; and apps_dir=unsafe when that folder is unsafe;
#   web_N_name, web_N_addr and web_N_note for N = 1 .. 20: the programs with a web page.
#   History: history_count, then history_N_<key> for N = 1 (newest) .. 12, keys:
#     timestamp load load_pct mem_used_pct root_pct zfs failed_units
#     failed_logins gpu_util smart fail2ban, home_pct, smart_warning, smart_last_seen and smart_unsure when there was
#     one, and probes_failed
#     when one of these or an app got no answer
#
# Config: /etc/default/stix (STIX_ROLE=hub|node|desktop, STIX_HUB_HOST, STIX_HUB_USER). A desktop
# reports like a node, but to an account of its own on the hub. It is silent while the hub can't be
# reached, its last login is the one at the login screen, and /etc/stix/ignored_units counts.
# No role set means a client-only machine: exit quietly.
#
# The history keys are those built into "current" in main, and the two added to it at the end.
#
# The functions below take tool output on stdin so tests/collector_test.sh can
# feed them sample text; main only runs when the script is executed.

set -euo pipefail
export LC_ALL=C

readonly SCHEMA=1
readonly HISTORY_MAX=12

CONFIG_FILE="${STIX_CONFIG:-/etc/default/stix}"
# Set when `stix setup` asks about that file.
ASKED=""
# What some editors put at the start of a file.
readonly BOM=$'\xEF\xBB\xBF'
STATE_DIR="${STIX_STATE_DIR:-/var/lib/stix}"
# The hub's own disk path, and the same folder as the chrooted vitals account sees it.
HUB_DIR="${STIX_HUB_DIR:-/var/server-status/files}"
REMOTE_DIR="/files"
# The exit status of a desktop's run that couldn't reach the hub; src/setup/node.rs knows it too.
readonly NOT_REACHED=75
NODE_KEY="${STIX_NODE_KEY:-/etc/stix/node_key}"
KNOWN_HOSTS="${STIX_KNOWN_HOSTS:-/etc/stix/known_hosts}"
LOCK_FILE="${STIX_LOCK:-/run/stix.lock}"
APPS_DIR="${STIX_APPS_DIR:-/etc/stix/apps.d}"
APPS_MAX=16
# The machine's own list of web pages, beside the ones that are found.
WEB_LIST="${STIX_WEB_LIST:-/etc/stix/web_addresses}"
# A desktop's own list of units whose failure is no problem.
UNIT_LIST="${STIX_IGNORED_UNITS:-/etc/stix/ignored_units}"
# In front of every path of the programs whose web pages are looked for; for the tests.
WEB_ROOT="${STIX_WEB_ROOT:-}"
# For all of that search together, what is kept of it for the accounts' own programs, and how much
# later whatever still runs is ended: enough to stop a tool that hangs in the last step, and to note
# one that can't be killed. The most entries; and the most bytes of one settings file.
WEB_SECONDS=10
WEB_HOMES_SECONDS=3
WEB_ENDING_SECONDS=3
WEB_MAX=20
WEB_FILE_MAX=65536
APP_READ_SECONDS=5
SMART_MAX_AGE_MIN=1440
HISTORY_FILE_MAX=1000000
DRIVE_GONE_DAYS=30
SMART_WORDS_MAX=40
# How long --forget-drives waits for a run that is busy.
FORGET_WAIT_SECONDS=60
# Every probe's tool is stopped after this many seconds, and killed PROBE_GRACE seconds later
# if it ignores that. The client's text names the seconds: PROBE_SECONDS in
# src/status/rules.rs, to be changed together. A tool that hangs would otherwise hold up this run and every later one.
PROBE_SECONDS=20
PROBE_GRACE=2
# The most a tool may write, in bytes. Far more than any of them has to say.
OUTPUT_MAX=1000000
# Every tool the probes run, by the name probes_hung uses for it. `df` is the reading of a disk (see statfs).
readonly PROBE_TOOLS="df ip zpool systemctl journalctl nvidia-smi rocm-smi smartctl last zcat apt-check apt-get fail2ban-client"
# The tools that ran out of time in this run, one name per line, what `no_answer` notes, and what
# journalctl says of files that it can't read. A file, because the probes run in subshells.
HUNG_FILE=""
# The readings that a client can raise a problem from, apart from the apps.
readonly JUDGED="zfs smart root_pct home_pct failed_units failed_logins gpu_util fail2ban"
# The clock was set, and didn't only drift, when it is off by more than this against the uptime.
readonly CLOCK_MOVED=300
# Only there when these are in use.
SYSTEMD_RUN=/run/systemd/system
ZFS_MODULE=/sys/module/zfs
ZFS_NODE=/dev/zfs
NVIDIA_NODE=/dev/nvidiactl
AMD_NODE=/dev/kfd
FAIL2BAN_SOCKET=/run/fail2ban/fail2ban.sock
PCI_DEVICES=/sys/bus/pci/devices
NVIDIA_CARDS=/proc/driver/nvidia/gpus
DRIVE_LINKS=/dev/disk/by-id
UPTIME=/proc/uptime
MEMINFO=/proc/meminfo
ARCSTATS=/proc/spl/kstat/zfs/arcstats
ABDSTATS=/proc/spl/kstat/zfs/abdstats
# What systemd, Docker and Podman put into a container, and the environment of its first process.
CONTAINER_SIGNS=(/run/systemd/container /run/host/container-manager /.dockerenv /run/.containerenv)
INIT_ENV=/proc/1/environ
APT_CHECK=/usr/lib/update-notifier/apt-check
APT_HISTORY=/var/log/apt/history.log
MOUNTINFO=/proc/self/mountinfo
FSTAB=/etc/fstab
# The accounts stix and syncstix log in with, every few minutes or less: not people.
SERVICE_ACCOUNTS="vitals vitals-desktops stix syncstix"
# Global, not local to main: the EXIT trap runs after main returns.
OUT_FILE=""

# --- helpers -----------------------------------------------------------------

die() { echo "collect_vitals: $*" >&2; exit 1; }

# statfs FORMAT FOLDER: what the kernel says of the file system that the folder is on, in `stat -f`'s words. Not
# by df: that of uutils (Ubuntu 26.10) looks at every mount on the machine, whichever folder it is asked for, so one
# dead network mount makes it hang. This asks about the one folder. With a time limit, because that can hang too.
# In reports it is called df, as it always was: clients know it by that name.
statfs() { TOOL_NAME="df" run stat -f -c "$1" "$2"; }

# "AVAILABLE BLOCKSIZE INODES FREE" on stdin -> why a write there failed: "disk full" with under
# 64 KB left (a vitals file may not fit), or no inodes left on a filesystem that counts them; else
# "write error". Less than nothing available shows as an enormous number in some versions of stat.
disk_reason() {
  awk 'NR == 1 && /^-?[0-9]+ [0-9]+ [0-9]+ [0-9]+$/ { full = ($1 * $2 < 65536 || $1 >= 9223372036854775808 || ($3 > 0 && $4 == 0)) }
       END { print (full ? "disk full" : "write error") }'
}

# The same for a folder. When the answer hangs, it must not hold the run and the lock, and then the
# reason is "write error".
write_reason() { TOOL_SUBJECT="$1" statfs '%a %S %c %d' "$1" | disk_reason || true; }

# The file being written, for on_exit: a write that fails under `set -e` ends the script
# there, and on_exit turns that into the single error line.
WRITING=""
on_exit() {
  local rc=$? IFS=$' \t\n'  # not that of a `read` that a signal ended
  rm -f "${OUT_FILE:-}" "$STATE_DIR/history.tmp" "$HUNG_FILE"
  if [ "$rc" -ne 0 ] && [ -n "$WRITING" ]; then
    # fd 3 is the real stderr: the exit can come from inside a block whose own stderr
    # is /dev/null.
    echo "collect_vitals: can't write $WRITING: $(write_reason "${WRITING%/*}")" >&3
  fi
}

# Sets NOW, the seconds since boot, for a time limit. Bash's SECONDS goes by the wall clock and jumps
# when that is set, so it only helps out when UPTIME can't be read, isn't a number or stands still:
# then the seconds since the last good reading are its, so that every limit still comes.
# UPTIME has hundredths, so two readings can be alike only when they are that close. It stands still when
# it reads the same UPTIME_TRIES times in a row, which takes longer than a hundredth on any machine, and
# no clock is asked. That is only tried when SECONDS says that time went by.
NOW=0
UPTIME_LAST="" UPTIME_NOW=0 UPTIME_SECONDS=0 UPTIME_STILL=""
readonly UPTIME_TRIES=1000
uptime_now() {
  local text up passed tries=0
  while :; do
    text=""
    { IFS= read -r text < "$UPTIME" || true; } 2>/dev/null
    up="${text%%[. ]*}"
    # Never taken as octal.
    if [ "$text" != "$UPTIME_LAST" ] && [[ "$up" =~ ^[0-9]{1,12}$ ]]; then
      UPTIME_LAST="$text" UPTIME_NOW=$((10#$up)) UPTIME_SECONDS=$SECONDS UPTIME_STILL="" NOW=$((10#$up))
      return 0
    fi
    passed=$((SECONDS - UPTIME_SECONDS))
    if [ -z "$text" ] || [ "$text" != "$UPTIME_LAST" ] || [ -n "$UPTIME_STILL" ] || [ "$passed" -eq 0 ]; then break; fi
    tries=$((tries + 1)); [ "$tries" -lt "$UPTIME_TRIES" ] || UPTIME_STILL=yes
  done
  # The clock was set back: from here on, then.
  if [ "$passed" -lt 0 ]; then UPTIME_NOW=$NOW UPTIME_SECONDS=$SECONDS passed=0; fi
  NOW=$((UPTIME_NOW + passed))
}

# Sets PROC_GROUP, PROC_PARENT and PROC_START (in ticks since boot) for process $1: fields 5, 4 and 22
# of its stat file, counted from the last bracket, because the command's name can hold anything. All
# empty when it is gone, a zombie included. No subshell: survivor reads every process.
read_process() {
  local stat="" f
  PROC_GROUP="" PROC_PARENT="" PROC_START=""
  { IFS= read -r -d '' stat < "/proc/$1/stat" || true; } 2>/dev/null
  read -ra f <<<"${stat##*) }"
  case "${f[0]:-Z}" in Z|X) return 0 ;; esac
  PROC_GROUP="${f[2]:-}" PROC_PARENT="${f[1]:-}" PROC_START="${f[19]:-}"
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

# let_go [KEEP]: closes the files that bash keeps open for itself. Inside a `{ ...; } 2>file` that is the
# outer one, cron's pipe for one, under a number from 10 up. For a process that can outlive the run.
# 255 is the script; KEEP is one that is still needed.
let_go() {
  local fd
  for fd in "/proc/$BASHPID/fd"/[0-9][0-9]*; do
    fd="${fd##*/}"
    # The pattern itself when there is none.
    case "$fd" in *[!0-9]*|255|"${1:-none}") ;; *) exec {fd}>&- ;; esac
  done
}

# supervise FD TOOL...: runs the tool, its output through `relay` to FD, and writes what
# happens to stdout, a line each: "COPIER PID" (relay's process and the tool's), the tool's
# exit status, relay's. It has no time limit of its own: `limited` watches the clock.
# Each `wait` is for one process, by its id. Don't use `wait -n` for "this one or a timer":
# bash (seen in 5.3) doesn't notice a child that ends just before it goes to sleep, and sleeps
# on till the timer ends. That took 20 seconds, or called a quick tool hung.
supervise() {
  local to="$1" out copier pid rc=0
  shift
  # A HUP or TERM can reach this process too. INT can't: bash ignores it in the background.
  # shellcheck disable=SC2064  # $! as it is then
  trap 'kill -KILL -- "-$!" "$!"; exit' HUP TERM
  exec 3>&- 9>&-
  let_go "$to"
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
      # By itself when it has no group of its own yet.
      if still_runs "${pid:-0}" "$start" && [ "$PROC_GROUP" != "$pid" ]; then kill -KILL "$pid" || true; fi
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
  local IFS=$' \t\n'  # not that of the `read` it came in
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
  [ "$OUTCOME" != hung ] || note "$name"
  [ -z "$OUTCOME" ] && [ "$rc" -ne 137 ] && { [ -z "${MUST_SUCCEED:-}" ] || [ "$rc" -eq 0 ]; }
}

# note LINE: adds it to the run's notes, if there are any. Notes that can't be written, as on a full disk, go:
# without them the report doesn't say which probes failed, and with half of them it would say too little.
# The run itself tells of the disk.
note() { [ ! -e "$HUNG_FILE" ] || { printf '%s\n' "$1" >> "$HUNG_FILE"; } 2>/dev/null || rm -f "$HUNG_FILE" 2>/dev/null || true; }

# no_answer READING TOOL [THERE]: notes that TOOL was asked for READING and gave none, for probes_failed.
# An `unknown` that isn't noted means that there was nothing to ask. THERE is empty where the tool is
# installed without what it is for: then its failure means just that, unless it hung.
no_answer() {
  [ -e "$HUNG_FILE" ] || return 0
  if [ -z "${3-yes}" ] && ! grep -qxF -e "$2" "$HUNG_FILE"; then return 0; fi
  note "$1:$2"
}

# Whether the tool of READING has ever given a value here: then there is something to check on this machine,
# and an error from the tool is a failure, whatever else speaks for "there is nothing". The file can hold more:
# a line for each drive or graphics card that has given one.
has_answered() { [ -e "$STATE_DIR/answered.$1" ]; }
answered() { has_answered "$1" || { : > "$STATE_DIR/answered.$1"; } 2>/dev/null || true; }
# What that file holds: nothing unless it is an ordinary one of a sensible size.
marks() {
  local file="$STATE_DIR/answered.$1"
  if [ -L "$file" ] || [ ! -f "$file" ] || [ "$(stat -c %s "$file" 2>/dev/null || echo 0)" -gt "$HISTORY_FILE_MAX" ]; then return 0; fi
  cat "$file" 2>/dev/null || true
}
# one_answered READING ID: whether this is one of those lines. It never leaves this machine.
one_answered() { grep -qxF -e "$2" <<<"$(marks "$1")"; }
# those_answered READING LINES: these lines and no others from now on. Written only when that changes something,
# and anything else in the place of the file goes. Fails when they can't be written; then the file is as it was.
those_answered() {
  local file="$STATE_DIR/answered.$1" lines
  lines=$(sort -u <<<"$2" | sed '/^$/d')
  if [ -f "$file" ] && [ ! -L "$file" ] && [ "$(marks "$1")" = "$lines" ]; then return 0; fi
  { rm -f "$file.tmp" && printf '%s' "${lines:+$lines$'\n'}" > "$file.tmp" && mv -fT "$file.tmp" "$file"; } 2>/dev/null \
    || { rm -f "$file.tmp" 2>/dev/null || true; return 1; }
}

# Once, after an upgrade from a version that didn't keep this: the newest value in the samples counts. Once,
# because an admin can remove a mark. Only stix writes that file, so whatever else is there is left alone.
answered_before() {
  local reading samples="$STATE_DIR/history"
  ! has_answered history || return 0
  if [ -L "$samples" ] || [ ! -f "$samples" ] || [ "$(stat -c %s "$samples" 2>/dev/null || echo 0)" -gt "$HISTORY_FILE_MAX" ]; then
    samples=/dev/null
  fi
  while read -r reading; do
    answered "$reading"
  done < <(awk '
      match($0, /^history_[0-9]+_(gpu_util|zfs|fail2ban)=/) {
        n = substr($0, 9) + 0
        key = substr($0, 1, RLENGTH - 1); sub(/^history_[0-9]+_/, "", key)
        value = substr($0, RLENGTH + 1)
        if (value == "" || value == "unknown" || (key in at && at[key] < n)) next
        at[key] = n; newest[key] = value
      }
      END { for (key in newest) if (newest[key] ~ /^([0-9]+|healthy|not_healthy|banned [0-9]+)$/) print key }
    ' "$samples" 2>/dev/null)
  answered history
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

# The same as `date`: epoch seconds, or 0 for what is no time.
epoch_of() { { [ -n "$1" ] && date -d "$1" +%s 2>/dev/null; } || echo 0; }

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

# `systemctl --failed --no-legend --plain` with its errors: the units, `none` for an empty list, or
# `unknown` when there is text but no list. A row is UNIT LOAD ACTIVE SUB and the description.
parse_failed_units() {
  awk '$1 ~ /\.[a-z]+$/ && $3 == "failed" { units = units (units == "" ? "" : " ") $1; next }
       NF { text = 1 }
       END { print (units != "" ? units : text ? "unknown" : "none") }'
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
# With the argument `ssh` a login over SSH has " ssh" after it: on a pseudo terminal, from a machine.
# A window on the screen has ":0" there, and tmux and screen names with other signs in them.
parse_last_login() {
  awk -v service=" $SERVICE_ACCOUNTS " -v mark="${1:-}" 'NF == 0 { next }
       index(service, " " $1 " ") || $1 == "reboot" || $1 == "shutdown" { next }
       $1 == "wtmp" || $1 == "btmp" || $1 == "wtmpdb" { next }
       { for (i = 2; i <= NF; i++) if ($i ~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T/) {
           over = mark == "ssh" && i > 3 && $2 ~ /^(pts\/|ssh)/ && $3 ~ /^(::)?[0-9A-Za-z][0-9A-Za-z.:%_-]*$/
           print $1, $i (over ? " ssh" : ""); exit } }'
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
# With the argument `graphical` only a session on a graphical screen counts, which logind calls x11,
# wayland or mir: that is what a display manager opens for a person.
# With `ssh` a login over SSH has " ssh" after it: one of which sshd's line is there, just before it.
parse_session_login() {
  awk -v service=" $SERVICE_ACCOUNTS " -v graphical="$([ "${1:-}" != graphical ] || echo yes)" -v mark="$([ "${1:-}" != ssh ] || echo yes)" '
       function field(name) {
         if (!match($0, "\"" name "\" ?: ?\"([^\"\\\\]|\\\\\\\\)*\"")) return ""
         name = substr($0, RSTART, RLENGTH - 1); sub(/^"[^"]*" ?: ?"/, "", name)
         gsub(/\\\\/, "\\", name); return name
       }
       { user = field("USER_ID"); class = field("CLASS"); at = substr(field("__REALTIME_TIMESTAMP"), 1, 10)
         if (graphical && field("TYPE") !~ /^(x11|wayland|mir)$/) next
         by_sshd = user == "" && split(field("MESSAGE"), word, " ") > 4 && word[1] == "Accepted" && word[3] == "for" &&
             word[2] ~ /^(publickey|password|keyboard-interactive.*)$/
         if (by_sshd) { user = word[4]; class = "user" }
         if (found != "") {
           if (at != "" && at < since - 120) exit
           if (by_sshd && field("_PID") == leader) { found = found " ssh"; exit }
           next
         }
         if (user != "" && at != "" && class ~ /^user(-|$)/ && !index(service, " " user " ")) {
           found = user " @" at; since = at; leader = field("LEADER")
           if (mark && by_sshd) found = found " ssh"
           if (!mark || by_sshd || leader == "") exit
         }
       }
       END { if (found != "") print found }'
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
# any vitals key can read every file on the hub.
parse_sudo() {
  local t user out=""
  while read -r t _ _ user _; do
    case "$user" in ''|*[!A-Za-z0-9._-]*) user="?" ;; esac
    out="${out:+$out|}$user $(utc_iso "$t")"
  done < <(grep 'COMMAND=' | tail -n 5)
  printf '%s\n' "$out"
}

# `nvidia-smi --query-gpu=pci.bus_id,utilization.gpu --format=csv,noheader,nounits`: a line `<card> <use in %>`
# for each card that tells its use, `<card> none` for one that has none to tell ("[N/A]" or "[Not
# Supported]"). Nothing for the others, nor for an error text. A card's name is that of its folder in
# NVIDIA_CARDS: 00000000:0A:00.0 is 0000:0a:00.0 there.
parse_nvidia() {
  awk -F', *' '
       { card = tolower($1); gsub(/[ \t]/, "", card); use = $2; gsub(/^[ \t]+|[ \t]+$/, "", use) }
       NF != 2 || card !~ /^[0-9a-f]+:[0-9a-f]+:[0-9a-f]+\.[0-9a-f]+$/ { next }
       { sub(/^0000/, "", card); if (card ~ /^:/) card = "0000" card }
       use ~ /^[0-9]+$/ && use + 0 <= 100 { print card, use + 0 }
       use == "[N/A]" || use == "[Not Supported]" { print card, "none" }'
}

# `rocm-smi --showuse`: the highest GPU use in %, or nothing.
parse_gpu() {
  awk '{ v = $NF; gsub(/[^0-9]/, "", v); if (v != "" && (best == "" || v + 0 > best + 0)) best = v }
       END { if (best != "") print best }'
}

# `fail2ban-client status`: jail names, one per line. Fails without the line that lists them; with no
# jails it is there too, and empty.
parse_jail_list() {
  awk -F':' '/Jail list:/ { found = 1; gsub(/[ \t]/, "", $2); n = split($2, j, ","); for (i = 1; i <= n; i++) if (j[i] != "") print j[i] }
              END { exit !found }'
}

# `fail2ban-client status <jail>`: currently banned count. Fails without one.
parse_banned() {
  awk -F':' '/Currently banned:/ { gsub(/[ \t]/, "", $2); if (found = $2 ~ /^[0-9]+$/) print $2 + 0; exit }
             END { exit !found }'
}

# `smartctl -H`: ok, failed, `none` for a drive without SMART, with SMART switched off, or that smartctl has
# no way to ask, `warns` and the drive's words when a SAS drive warns of something else than its failure, such as
# its temperature (asc=b), `unclear` for any other word of one, or nothing when it gave no verdict. A SAS drive
# that will fail says asc=5d; "(false)" is a test.
parse_smart_health() {
  awk '/FAILED/ || /SMART Health Status: .*\[asc=5d,/ && !/\(false\)/ { v = "failed"; exit }
       /PASSED|SMART Health Status: OK/ { v = "ok" }
       v == "" && /SMART Health Status: .*\[asc=b,/ {
         v = $0; sub(/.*SMART Health Status: */, "", v); sub(/ *\[asc=b,.*/, "", v); sub(/^Warning( - )?/, "", v)
         v = v == "" ? "warns" : "warns " v
       }
       v == "" && /SMART Health Status: ./ { v = "unclear" }
       v == "" && /SMART support is: +(Unavailable|Disabled)|SMART Disabled|Unable to detect device type|Unknown USB bridge|please try adding .-d / { v = "none" }
       END { if (v != "") print v }'
}

# A drive's words as the report may carry them: letters, digits, spaces and simple punctuation, at most
# SMART_WORDS_MAX characters, cut after a whole word. Nothing when there is anything else in them. The client
# checks the same (`drive_warning` in src/vitals.rs).
drive_words() {
  local words="$1"
  [[ "$words" =~ ^[A-Za-z0-9\ .,:/()%+-]*$ ]] || return 0
  while [ "${#words}" -gt "$SMART_WORDS_MAX" ]; do
    case "$words" in *" "*) words="${words% *}" ;; *) return 0 ;; esac
  done
  printf '%s\n' "$words"
}

# The lasting names of the drive that these arguments of `smartctl` stand for, one a line. LINKS: what links to
# what in DRIVE_LINKS. sda can be another drive after a reboot, so its own name counts only when it has no
# other. So do the arguments when they pick one drive behind a controller (`-d megaraid,3`). An NVMe drive is
# nvme0 for smartctl, and the links lead to nvme0n1.
drive_names() { # LINKS ARGUMENT...
  local links="$1" names=""
  shift
  case " $* " in
    *,*) ;;
    *) names=$(awk -v drive="${1##*/}" '
         { to = $2; sub(/.*\//, "", to) }
         to == drive || (drive ~ /^nvme[0-9]+$/ && to ~ ("^" drive "n[0-9]+$")) { print $1 }' <<<"$links") ;;
  esac
  printf '%s\n' "${names:-$*}"
}

# What is known of the drives, on stdin, -> what that means for the server. Lines with tabs; first those of
# answered.smart, each behind an `m`:
#   round NUMBER DAY       the last round, and the day of it. Rounds are counted, because a clock can be wrong.
#   CAME MISSED DAYS STATE NAME...    a drive by all its names.
#     CAME    the round in which it was new here; 0 when it isn't new any more, because it stands for another one
#     MISSED  `-` while it is listed, else the first round without it
#     DAYS    on how many days a round has missed it
#     STATE   `ok`, or `failed SINCE DAY` by its last verdict: the round in which that began, and the last day it was
#             listed; `out SINCE DAY` for a failing one with another in its place; without a verdict ever `none`, when
#             it said that it has no SMART, `odd` when it said a word that isn't known, or `seen`
#   The name `?` is a drive that was failing, and nobody knows which. Its CAME is on how many days a listed drive
#   without a verdict could be it.
# then those of this round, each behind a `d`: VERDICT NAME... with a verdict of parse_smart_health, or `hung`.
# Prints the result, whether to `keep` it for the day or `ask` again in the next run, and the new lines.
#
# Every failing drive that isn't listed must be accounted for by a drive of its own: one that is new since the
# failing began, and has given a verdict. Until then it is gone, for DRIVE_GONE_DAYS at most. But a drive often
# gives no answer and loses its links before it is gone. So one without a lasting name, that came when a failing
# one went and never gave a verdict, is taken for that one. The one without a name can be any listed drive without a
# verdict: that is a failure for DRIVE_GONE_DAYS (`unsure failing`), and a warning from then on (`unsure maybe`).
judge_drives() {
  awk -F'\t' -v today="$(date -u +%F)" -v max="$DRIVE_GONE_DAYS" '
    function add(d, name) { if (!(name in owner)) { owner[name] = d; names[d] = names[d] "\t" name } }
    function told(d) { return state[d] == "ok" || state[d] == "failed" }
    function away(d) { return !(d in here) && !(d in dropped) }
    # Whether a drive went when `c` came, so that perhaps only its name changed: a known good one, or one that
    # never answered. Of a failing one without a name, those of the first round may be it.
    function went(d, c) {
      return away(d) && missed[d] == came[c] && (state[d] == "ok" || state[d] ~ /^(odd|seen)$/ && !(lost && came[d] <= since[lost]))
    }

    $1 == "m" && $2 == "round" { round = $3 + 0; last = $4; next }
    $1 == "m" {
      if ($2 !~ /^[0-9]+$/ || $3 !~ /^(-|[0-9]+)$/ || $5 !~ /^(ok|none|odd|seen|(failed|out) [0-9]+ [0-9-]+)$/ || $6 == "") next
      n++; came[n] = $2 + 0; missed[n] = $3; days[n] = $4 + 0
      split($5, word, " "); state[n] = word[1]; since[n] = word[2] + 0; day[n] = word[3]
      if ($6 == "?") { names[n] = "\t?"; lost = n } else for (i = 6; i <= NF; i++) add(n, $i)
    }
    $1 == "d" {
      d = 0
      for (i = 3; i <= NF && !d; i++) if ($i in owner) d = owner[$i]
      if (!d) { d = ++n; state[d] = "seen"; came[d] = round + 1; missed[d] = "-" }
      for (i = 3; i <= NF; i++) add(d, $i)
      # It is back, so what came in its place before this is no account of it any more.
      if (state[d] == "out") { state[d] = "failed"; since[d] = round + 1 }
      if (missed[d] != "-" && !told(d)) came[d] = round + 1
      here[d] = 1; missed[d] = "-"; days[d] = 0; nameless[d] = $3 ~ /^\//
      if ($2 == "failed") {
        # The first verdict of a drive that was there then: this is the one without a name.
        if (lost && !told(d) && came[d] <= since[lost]) dropped[lost] = 1
        if (state[d] != "failed") since[d] = round + 1
        state[d] = "failed"; day[d] = today; fails = 1
      } else if ($2 == "ok" || $2 ~ /^warns/) {
        state[d] = "ok"
        if ($2 == "ok") healthy = 1
        else if (warns == "" || warns == "warns") warns = $2
      } else if (state[d] == "failed") {
        fails = ask = 1; day[d] = today
      } else {
        if ($2 == "hung" || $2 == "unclear" || $2 == "" && state[d] ~ /^(ok|odd)$/) ask = 1
        if (state[d] != "ok") state[d] = $2 == "none" ? "none" : $2 == "unclear" || state[d] == "odd" ? "odd" : "seen"
      }
    }
    END {
      round++
      for (d = 1; d <= n; d++) if (away(d)) {
        if (missed[d] == "-") missed[d] = round
        if (d != lost && last != today && ++days[d] > max) dropped[d] = 1
      }
      # One that only changed its name is not new.
      for (c = 1; c <= n; c++) while ((c in here) && told(c) && came[c]) {
        old = 0
        for (d = 1; d <= n; d++) if (went(d, c) && (!old || state[d] == "ok")) old = d
        if (!old) break
        dropped[old] = 1; came[c] = state[old] == "ok" ? 0 : came[old]
      }
      # The failing ones that are not listed. Those that began last come first: for them the fewest are new enough.
      while (1) {
        f = 0
        for (d = 1; d <= n; d++) if (away(d) && state[d] == "failed" && !(d in judged) && (!f || since[d] > since[f])) f = d
        if (!f) break
        judged[f] = 1; other = maybe = silent = 0
        for (c = 1; c <= n; c++) if (c in here) {
          if (told(c)) { if (came[c] > since[f]) other = c }
          else if (came[c] >= missed[f]) {
            if (nameless[c] || f == lost) maybe = 1
            if (state[c] != "none") silent = 1
          }
        }
        if (maybe) {
          day[f] = today; days[f] = 0
          if (f != lost) fails = ask = 1
          else if ((came[f] += last != today) > max) unsure = "maybe"
          else { unsure = "failing"; ask = 1 }
        }
        else if (other && !silent) { came[other] = 0; if (f == lost) dropped[f] = 1; else state[f] = "out" }
        else if (f == lost && last != today && ++days[f] > max) dropped[f] = 1
        else if (day[f] > gone) gone = day[f]
      }
      if (fails) print "warning"
      else if (unsure != "") print "warning\tunsure " unsure
      else if (ask) print "unknown"
      else if (gone != "") print "warning\tgone " gone
      else if (warns != "") print "warning\t" warns
      else if (healthy) print "healthy"
      else print "not_present"
      print ask ? "ask" : "keep"
      print "round\t" round "\t" today
      for (d = 1; d <= n; d++) if (!(d in dropped))
        print came[d] "\t" missed[d] "\t" days[d] "\t" state[d] (state[d] ~ /^(failed|out)$/ ? " " since[d] " " day[d] : "") names[d]
    }'
}

# Whether every drive of a round, as `judge_drives` reads them, was listed the last time too.
same_drives() {
  awk -F'\t' '
    $1 == "m" && $3 == "-" { for (i = 6; i <= NF; i++) known[$i] }
    $1 == "d" { found = 0; for (i = 3; i <= NF; i++) if ($i in known) found = 1; if (!found) other = 1 }
    END { exit other }'
}

# The lines of answered.smart, on stdin, without the failing drives that are gone. Before them, for each of those a
# line `forgot`, `unnamed` for the one that nobody knows, or `maybe NAME` when that drive is listed, has no lasting
# name and never gave a verdict: it stays. And `silent NAME` for each other listed one without a verdict.
without_gone() {
  awk -F'\t' '
    { line[NR] = $0 }
    $1 == "round" { next }
    $2 == "-" && $4 ~ /^(none|odd|seen)$/ { came[$5] = $1 + 0 }
    $2 != "-" && $4 ~ /^failed / { gone[NR] = $2 + 0; if ($5 == "?") lost = NR }
    END {
      for (i in gone) {
        name = ""
        if (i != lost) for (c in came) if (c ~ /^\// && came[c] >= gone[i]) name = c
        if (name != "") { print "maybe " name; named[name]; stays[i] } else print i == lost ? "unnamed" : "forgot"
      }
      for (c in came) if (!(c in named)) print "silent " c
      for (i = 1; i <= NR; i++) if (!(i in gone) || i in stays) print line[i]
    }'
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

# With its errors, because it can end well without a list (in a chroot, for one).
probe_failed_units() {
  local out
  out=$(MUST_SUCCEED=1 TOOL_NAME=systemctl run sh -c 'exec systemctl --failed --no-legend --plain 2>&1' | parse_failed_units) \
    || out=unknown
  [ "$out" != unknown ] || no_answer failed_units systemctl "$([ ! -d "$SYSTEMD_RUN" ] || echo yes)"
  echo "$out"
}

# journalctl ARGUMENT...: what it says beside its answer goes to the run's notes, for `journal_whole`.
journal() {
  local notes=/dev/null
  [ ! -e "$HUNG_FILE" ] || notes="$HUNG_FILE"
  # Inside, because `run` throws away what a tool says there.
  # shellcheck disable=SC2016  # sh's own arguments
  TOOL_NAME=journalctl run sh -c 'exec journalctl "$@" 2>> "$0"' "$notes" "$@"
}

# journal_there READING: whether the journal has anything at all to show. journalctl also ends well when
# there is no journal, so that it found nothing is an answer only when this is so. As JSON, because the
# newest entry can be one without a text. No answer to this either is one that READING didn't get.
journal_there() {
  local out rc=0
  out=$(MUST_SUCCEED=1 journal -q -n 1 --no-pager -o json) || rc=$?
  [ -z "$out" ] || return 0
  [ "$rc" -eq 0 ] || no_answer "$1" journalctl
  return 1
}

# journal_whole SINCE: whether journalctl could read every journal file that was written to after SINCE, in
# epoch seconds. It leaves out one that is cut off or damaged, that a newer systemd wrote or that it can't open,
# says so (see `journal`), and ends well. An older one is no matter: what is asked for isn't in it. A folder that
# it can't open always is, because its time says nothing about the files in it.
journal_whole() {
  local line path written
  while IFS= read -r line; do
    path="${line#Journal file }"; path="${path#An error was encountered while opening journal file or directory }"
    path="${path%, ignoring file[.:]*}"
    path="${path% is truncated}"; path="${path% corrupted}"; path="${path% uses an unsupported feature}"
    [ ! -d "$path" ] || return 1
    written=$(stat -c %Y -- "$path" 2>/dev/null) || continue
    [ "$written" -lt "$1" ] || return 1
  done < <(grep -E '^(Journal file .*, ignoring file\.$|An error was encountered while opening journal file or directory .*, ignoring file: )' \
    "$HUNG_FILE" 2>/dev/null)
}

# _UID=0: any user can log as "sshd", but sshd writes these lines from a process of root's.
probe_failed_logins() {
  local n
  command -v journalctl >/dev/null 2>&1 || { echo unknown; return; }
  n=$(ENDLESS_OK=1 MUST_SUCCEED=1 journal -S -60min --no-pager -o short-iso -t sshd -t sshd-session _UID=0 \
    | parse_failed_logins) || { n=unknown; no_answer failed_logins journalctl; }
  [ "$n" != 0 ] || journal_there failed_logins || n=unknown
  [ "$n" = unknown ] || journal_whole "$((EPOCHSECONDS - 3600))" || { n=unknown; no_answer failed_logins journalctl; }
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
  out=$(ENDLESS_OK=1 MUST_SUCCEED=1 journal -t sudo -n 200 --no-pager -o short-iso | parse_sudo) \
    || { out=unknown; no_answer sudo_recent journalctl; }
  [ -n "$out" ] || journal_there sudo_recent || out=unknown
  # The newest is the last. A file that is newer still could have a newer one.
  [ "$out" = unknown ] || journal_whole "$(epoch_of "${out##* }")" || { out=unknown; no_answer sudo_recent journalctl; }
  echo "${out:-none}"
}

# `last` first (wtmp); where it is not installed, as on stock 26.04 and 26.10, the journal.
# Both list the newest first and hold every kind of login, so one found before the time ran
# out stands; none found is then `unknown`, not `none`, and the journal can't settle it for
# `last`.
# journal_login HOW MATCH...: puts the newest login of those records into the caller's `line`, empty when
# there is none. HOW is for parse_session_login. Fails when the journal gave no whole answer.
journal_login() {
  local how="$1" fields=MESSAGE,USER_ID,CLASS
  shift
  case "$how" in graphical) fields+=,TYPE ;; ssh) fields+=,LEADER,_PID ;; esac
  IFS= read -r line < <(exec 3>&- 9>&-; ENDLESS_OK=1 MUST_SUCCEED=1 journal -q -r --no-pager -o json \
    --output-fields="$fields" "$@" | parse_session_login "$how") || wait "$!"
}

# On a desktop: the last person at the login screen, whoever came over SSH since. Only when there was
# none, whoever a server would name, and then with " ssh" after it when that was over SSH.
probe_last_login() {
  local line="" user when how="" over="" from=journal
  [ "${STIX_ROLE:-}" != desktop ] || how=ssh
  if [ "${STIX_ROLE:-}" = desktop ] && command -v journalctl >/dev/null 2>&1; then
    journal_login graphical "${LOGIN_RECORDS[@]:0:2}" || { no_answer last_login journalctl; echo unknown; return; }
  fi
  if [ -n "$line" ]; then :
  elif command -v last >/dev/null 2>&1; then
    # No row limit: syncstix alone can fill any number. The parser stops at the first person.
    # `read` returns as soon as there is a line; the rest ends by itself, without the lock.
    IFS= read -r line < <(exec 3>&- 9>&-; ENDLESS_OK=1 run last -w --time-format iso | parse_last_login "$how") \
      || wait "$!" || { no_answer last_login last; echo unknown; return; }
    [ -z "$line" ] || from=last
  fi
  if [ -z "$line" ] && command -v journalctl >/dev/null 2>&1; then
    journal_login "$how" "${LOGIN_RECORDS[@]}" || { no_answer last_login journalctl; echo unknown; return; }
    [ -n "$line" ] || journal_there last_login || { echo unknown; return; }
  elif [ -z "$line" ] && ! command -v last >/dev/null 2>&1; then
    echo unknown; return
  fi
  # As with sudo: a file that couldn't be read and is newer could have a newer login.
  if [ "$from" = journal ]; then
    when="${line% ssh}"
    journal_whole "$(epoch_of "${when#* }")" || { no_answer last_login journalctl; echo unknown; return; }
  fi
  [ -n "$line" ] || { echo none; return; }
  [ "$line" = "${line% ssh}" ] || { line="${line% ssh}"; over=" ssh"; }
  user="${line%% *}"
  when=$(utc_iso "${line#* }")
  echo "$user ${when:-unknown}$over"
}

# The older log only when the newer one has no upgrade.
probe_last_upgrade() {
  local raw="" when
  [ -f "$APT_HISTORY" ] && raw=$(parse_last_upgrade 2>/dev/null < "$APT_HISTORY")
  if [ -z "$raw" ] && [ -f "$APT_HISTORY.1.gz" ]; then
    raw=$(ENDLESS_OK=1 run zcat "$APT_HISTORY.1.gz" | parse_last_upgrade) || { raw=""; no_answer last_upgrade zcat; }
  fi
  when=$(utc_iso "$raw")
  echo "${when:-unknown}"
}

probe_updates() {
  local counts n="" tool=""
  if [ -x "$APT_CHECK" ]; then
    tool=apt-check
    # apt-check prints "upgrades;security" on stderr.
    # shellcheck disable=SC2016  # "$1" is for the inner sh
    counts=$(TOOL_NAME=apt-check run sh -c 'exec "$1" 2>&1 >/dev/null' sh "$APT_CHECK") || counts=""
    n="${counts%%;*}"
  elif command -v apt-get >/dev/null 2>&1; then
    tool=apt-get
    n=$(MUST_SUCCEED=1 run apt-get -s -o Debug::NoLocking=1 upgrade | { grep -c '^Inst ' || true; }) || n=""
  fi
  case "$n" in
    ''|*[!0-9]*) [ -z "$tool" ] || no_answer updates_available "$tool"; echo unknown ;;
    0) echo no ;;
    *) echo yes ;;
  esac
}

# "yes" when a graphics card of this maker is there (its PCI number). ATI's Rage, Radeon 7000 and ES1000 are
# none: in a server they only give its console a picture, and no tool was ever made for them.
has_card() {
  local dev vendor class model
  for dev in "$PCI_DEVICES"/*; do
    { read -r vendor < "$dev/vendor" && read -r class < "$dev/class"; } 2>/dev/null || continue
    case "$class:$vendor" in 0x03*:"$1") ;; *) continue ;; esac
    model=""
    { read -r model < "$dev/device"; } 2>/dev/null || true
    case "$vendor:$model" in 0x1002:0x47*|0x1002:0x5159|0x1002:0x515e|0x1002:0x5969) continue ;; esac
    echo yes; return
  done
}

# The graphics cards, where there is no tool to ask for their use: a model when NVIDIA's driver names it,
# else the maker, each once. What only gives a virtual machine or a server's console its picture, which
# other makers' numbers stand for, is none. In a container the cards are the host's: nothing about them.
# A driver that doesn't answer leaves the maker, and isn't named as a hung tool: no reading is lost.
probe_gpu_card() {
  local maker number name model out=""
  ! in_container || return 0
  for maker in 0x10de:NVIDIA 0x1002:AMD 0x8086:Intel; do
    number="${maker%%:*}" name="${maker#*:}"
    [ -n "$(has_card "$number")" ] || continue
    if [ "$name" = NVIDIA ]; then
      model=$(guarded nvidia-driver "" "$PROBE_SECONDS" \
        sed -n 's/^Model:[[:space:]]*//p' "$NVIDIA_CARDS"/*/information | sort -u | paste -sd, | sed 's/,/, /g') || true
      name="${model:-$name}"
    fi
    out+="${out:+, }$name"
  done
  out=$(one_line "$out")
  echo "${out:0:80}"
}

# The highest use among these lines of `parse_nvidia`, `none` when no card has one to tell, or nothing: also
# when a card that the driver has gave none, and has told its use before. One that never did can be left out
# on purpose. What a card told is kept for as long as the driver has it.
nvidia_use() { # LINES
  local card use best="" mute="" lost="" known="" there=""
  while read -r card use; do
    case "$use" in
      '') ;;
      none) mute=none ;;
      *) known+="$card"$'\n'; [ "$use" -le "${best:--1}" ] || best=$use ;;
    esac
  done <<<"$1"
  for card in "$NVIDIA_CARDS"/*; do
    [ -e "$card" ] || continue
    there=yes card="${card##*/}"
    one_answered gpu_util "${card,,}" || continue
    known+="${card,,}"$'\n'
    grep -q "^${card,,} " <<<"$1" || lost=yes
  done
  if [ -n "$best" ] || has_answered gpu_util; then
    [ -n "$there" ] || known+=$(marks gpu_util)
    those_answered gpu_util "$known" || true
  fi
  [ -n "$lost" ] || echo "${best:-$mute}"
}

# A card can be there without anything to ask: it doesn't tell its use, or its driver isn't loaded, as with
# another driver or in a container. The driver's device tells that, and whether there was ever a number.
probe_gpu() {
  local out="" said tool vendor node there=""
  if command -v nvidia-smi >/dev/null 2>&1; then
    # It can end with an error and still have told all: its lines decide, not its exit status.
    tool=nvidia-smi vendor=0x10de node="$NVIDIA_NODE"
    said=$(run nvidia-smi --query-gpu=pci.bus_id,utilization.gpu --format=csv,noheader,nounits) || said=""
    out=$(nvidia_use "$(parse_nvidia <<<"$said")")
    case "$said" in *"No devices were found"*) node="" ;; esac
  elif command -v rocm-smi >/dev/null 2>&1; then
    tool=rocm-smi vendor=0x1002 node="$AMD_NODE"
    # How it ends stands after its answer: without a number that decides.
    # shellcheck disable=SC2016  # sh's own $?
    said=$(TOOL_NAME=rocm-smi run sh -c 'rocm-smi --showuse; printf "\nended %s\n" "$?"') || said=""
    out=$(grep 'GPU use' <<<"$said" | parse_gpu) || out=""
    if [ -z "$out" ] && [ "${said##*$'\n'}" = "ended 0" ]; then out=none; fi
  else
    echo not_present; return
  fi
  case "$out" in
    none) echo unknown; return ;;
    '')
      if has_answered gpu_util || { [ -n "$node" ] && [ -e "$node" ]; }; then there=$(has_card "$vendor"); fi
      no_answer gpu_util "$tool" "$there"
      echo unknown; return ;;
  esac
  answered gpu_util
  echo "$out"
}

# After fail2ban-client gave no answer: what there is to say about that. A service that is switched off, or
# that isn't there, has none to give. One that should run and doesn't is "stopped". Without systemd it is in
# use when it has answered before, or its server has left its socket: a clean stop removes that.
fail2ban_silent() {
  local says there=""
  if [ ! -d "$SYSTEMD_RUN" ]; then
    if has_answered fail2ban || [ -e "$FAIL2BAN_SOCKET" ]; then there=yes; fi
    no_answer fail2ban fail2ban-client "$there"
    return 0
  fi
  if ! grep -qxF fail2ban-client "$HUNG_FILE" 2>/dev/null; then
    says=$(MUST_SUCCEED=1 run systemctl show -p ActiveState -p UnitFileState fail2ban.service) || says=""
    case "$says" in
      *ActiveState=inactive*|*ActiveState=failed*)
        case $'\n'"$says"$'\n' in
          *$'\nUnitFileState=\n'*|*UnitFileState=disabled*|*UnitFileState=masked*) return 0 ;;
        esac
        no_answer fail2ban fail2ban-client:stopped
        return 0 ;;
    esac
  fi
  no_answer fail2ban fail2ban-client
}

probe_fail2ban() {
  local status jails jail n banned=0
  command -v fail2ban-client >/dev/null 2>&1 || { echo not_present; return; }
  is_root || { echo unknown; return; }
  status=$(MUST_SUCCEED=1 run fail2ban-client status) || status=""
  [ -n "$status" ] || { fail2ban_silent; echo unknown; return; }
  jails=$(printf '%s\n' "$status" | parse_jail_list) || { fail2ban_silent; echo unknown; return; }
  while read -r jail; do
    [ -n "$jail" ] || continue
    n=$(MUST_SUCCEED=1 run fail2ban-client status "$jail" | parse_banned) || { fail2ban_silent; echo unknown; return; }
    banned=$((banned + n))
  done <<<"$jails"
  answered fail2ban
  echo "banned $banned"
}

# In a container the host's module shows, but its pools can't be reached: there is no device.
probe_zfs() {
  local out there=""
  command -v zpool >/dev/null 2>&1 || { echo not_present; return; }
  out=$(run zpool status -x | parse_zfs) || out=unknown
  case "$out" in
    unknown)
      if has_answered zfs || { [ -e "$ZFS_MODULE" ] && [ -e "$ZFS_NODE" ]; }; then there=yes; fi
      no_answer zfs zpool "$there" ;;
    not_present) rm -f "$STATE_DIR/answered.zfs" 2>/dev/null || true ;;
    *) answered zfs ;;
  esac
  echo "$out"
}

# "BLOCKS FREE AVAILABLE" on stdin -> the percentage that df shows: what is used, of that and what is left for
# everyone but root, rounded up. Fails when there is none.
parse_used() {
  local total free avail used
  read -r total free avail || return 1
  [[ "$total $free $avail" =~ ^[0-9]+\ [0-9]+\ -?[0-9]+$ ]] && [ "${#free}" -le "${#total}" ] || return 1
  # Less than nothing is left: a negative number, which some versions of stat show as an enormous one.
  if [[ "$avail" == -* ]] || [ "${#avail}" -gt "${#total}" ]; then avail=0; fi
  # A hundred times 16 digits still fits in bash's numbers.
  while [ "${#total}" -gt 16 ]; do total="${total%?}" free="${free%?}" avail="${avail%?}"; done
  used=$((10#$total - 10#0$free)) avail=$((10#0$avail))
  [ "$avail" -le "$((10#$total))" ] || avail=0
  [ "$used" -ge 0 ] && [ "$((used + avail))" -gt 0 ] || return 1
  echo $(((used * 100 + used + avail - 1) / (used + avail)))
}

# used_pct FOLDER READING: how full its file system is, in percent. TOOL_SUBJECT, so that an answer that is stuck
# on /home doesn't keep the root from being asked.
used_pct() {
  local pct
  pct=$(TOOL_SUBJECT="${1#/}" statfs '%b %f %a' "$1" | parse_used) || pct=unknown
  [[ "$pct" =~ ^[0-9]+$ ]] || { pct=unknown; no_answer "$2" df; }
  echo "$pct"
}

probe_root_pct() { used_pct / root_pct; }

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

# Whether this is a container: by what its manager leaves there for programs to see.
in_container() {
  local sign
  for sign in "${CONTAINER_SIGNS[@]}"; do [ ! -e "$sign" ] || return 0; done
  grep -qz '^container=' "$INIT_ENV" 2>/dev/null
}

# arcstats and abdstats of /proc/spl/kstat/zfs on stdin -> how many kB of ZFS' cache it can give back to
# programs, and that the kernel doesn't count as available. By ZFS' own rule (arc_evictable_memory in its
# source) it can give back what is clean, down to the least size of the cache. What isn't clean is partly
# among the kernel's available memory already. So are the blocks that ZFS doesn't keep in pages of their
# own, since 2.3: by default those under 1536 bytes, and by its settings up to all of them. Those
# are taken off whole, clean or not, in every version: rather too much memory in use than too little.
# 0 when a number is missing, or when they are about another amount of memory than $1, in kB.
zfs_cache_spare() {
  awk -v total="$1" '
    $3 !~ /^[0-9]+$/ { next }
    $1 == "size" { size = $3; n++ }
    $1 == "c_min" { least = $3; n++ }
    $1 == "memory_all_bytes" { all = $3 / 1024; n++ }
    $1 == "linear_data_size" { small = $3; n++ }
    $1 ~ /^m[rf]u_evictable_(data|metadata)$/ { clean += $3; n++ }
    END {
      spare = size - least
      if (spare > clean) spare = clean
      spare -= small
      same = (all > total * 0.99 && all < total * 1.01)
      printf "%.0f", (n == 8 && same && spare > 0) ? spare / 1024 : 0
    }'
}

# The memory in use, in percent: what programs can't get, neither free nor from a cache. A container sees
# the cache of the whole machine, so there it isn't asked. More to give back than is in use can't be
# right, and then it doesn't count either.
mem_used_pct() {
  local total avail spare=""
  total=$(awk '/^MemTotal:/ { print $2 }' "$MEMINFO")
  avail=$(awk '/^MemAvailable:/ { print $2 }' "$MEMINFO")
  # Where ZFS shows and its device doesn't, it is the host's as well.
  in_container || [ ! -e "$ZFS_NODE" ] || spare=$(cat "$ARCSTATS" "$ABDSTATS" 2>/dev/null | zfs_cache_spare "$total") || true
  awk -v t="$total" -v a="$avail" -v z="${spare:-0}" 'BEGIN {
    used = t - a
    if (z <= used) used -= z
    printf "%.0f", (used / t) * 100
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
# value: there was no answer, or it is in fstab and not mounted.
probe_home_pct() {
  case "$(home_mount 2>/dev/null < "$MOUNTINFO" || true)" in
    own) used_pct /home home_pct ;;
    nothing) if home_expected 2>/dev/null < "$FSTAB"; then echo unknown; fi ;;
  esac
}

probe_ips() {
  local ips
  ips=$(MUST_SUCCEED=1 run ip -4 -o addr show | parse_ips) || { ips=unknown; no_answer ips ip; }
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

# What `no_answer` noted, each once; the apps by their keys alone.
probes_failed() { awk '/^[a-z0-9_]+:[a-z0-9-]+(:stopped)?$|^app[a-z0-9_]+$/ && !seen[$0]++ { out = out (out == "" ? "" : " ") $0 } END { print out }' "$HUNG_FILE"; }

# Of that, what a client can raise a problem from: `probes_failed` for the samples.
judged_failed() {
  local entry out=""
  for entry in $1; do
    case " $JUDGED apps_dir " in *" ${entry%%:*} "*) ;; *) [[ "$entry" == app_* ]] || continue ;; esac
    out+="${out:+ }$entry"
  done
  echo "$out"
}

# SMART once a day; the result is kept in STATE_DIR between runs. A drive that
# hangs is passed over, but the second one ends the round, so a hung controller costs two
# limits and not one per drive. A drive whose smartctl is stuck counts as hung. A hang means
# `unknown`, unless a drive that answered has failed, or one that doesn't was failing, and that result is not
# kept: the next run asks again. So does an error from a drive that has given a verdict before. One that never
# did may have none to give, whatever the error says, and the others decide. `answered.smart` holds the drives
# (see judge_drives). Without it, as after an upgrade, the kept result doesn't count (see drive_marks).
#
# `warning` has a second line when no drive is known to be failing: `warns` and the words of a drive that warns, `gone`
# and the last day of one that was failing, or `unsure` (see judge_drives). After the last two each run looks whether
# another drive is there. `ask` there: this result is over, and only says that a drive was failing.
probe_smart() {
  local result="$STATE_DIR/smart" drives links seen kept=""
  command -v smartctl >/dev/null 2>&1 || { echo not_present; return; }
  is_root || { echo unknown; return; }
  seen=$(drive_marks | sed 's/^/m\t/')
  if marked_drives && [ -f "$result" ] && [ -z "$(find "$result" -mmin +"$SMART_MAX_AGE_MIN" 2>/dev/null)" ]; then
    kept=$(head -n 2 "$result")
    case "$kept" in
      *$'\ngone '*|*$'\nunsure '*) ;;
      *$'\nask') kept="" ;;
      *) [[ "$seen" == *$'\t?'* ]] || { printf '%s\n' "$kept"; return; }
        kept="" ;;
    esac
  fi
  drives=$(list_drives) || { no_answer smart smartctl; echo unknown; return; }
  links=$(drive_links)
  if [ -n "$kept" ] && { printf '%s\n' "$seen"; listed_drives "$links" "$drives"; } | same_drives; then
    printf '%s\n' "$kept"; return
  fi
  ask_drives "$links" "$drives" "$seen" || true
}

list_drives() {
  local drives
  drives=$(MUST_SUCCEED=1 run smartctl --scan) || return 1
  sed 's/#.*//; /^[ \t]*$/d' <<<"$drives"
}
drive_links() { find "$DRIVE_LINKS" -type l -printf '%f %l\n' 2>/dev/null || true; }

# ask_drives LINKS DRIVES SEEN: asks each drive, prints the result, and keeps that and the marks. SEEN: the marks until
# now. Fails when the marks can't be written.
ask_drives() {
  local result="$STATE_DIR/smart" line verdict round="" hung=0
  local -a args names
  while read -r line; do
    read -ra args <<<"$line"
    [ "${#args[@]}" -gt 0 ] || continue
    mapfile -t names < <(drive_names "$1" "${args[@]}")
    if [ "$hung" -ge 2 ]; then verdict=hung
    elif ! verdict=$(TOOL_SUBJECT="${args[*]}" run smartctl -H "${args[@]}" | parse_smart_health); then
      verdict=hung; hung=$((hung + 1))
    fi
    case "$verdict" in warns*) verdict=$(drive_words "${verdict#warns}"); verdict="warns${verdict:+ ${verdict# }}" ;; esac
    round+=$'\n'"d"$'\t'"$verdict"$(printf '\t%s' "${names[@]}")
  done <<<"$2"
  mapfile -t names < <(printf '%s\n' "$3$round" | judge_drives)
  verdict="${names[0]/$'\t'/$'\n'}"
  [ "$verdict" != unknown ] || no_answer smart smartctl
  printf '%s\n' "$verdict"
  # The result only with its marks: without those of a failing drive, nobody would miss it later.
  those_answered smart "$(printf '%s\n' "${names[@]:2}")" || return 1
  if [ "${names[1]}" = ask ]; then
    # An older result is over: it goes. That a drive was failing stays there, for when the marks are lost.
    case "$(head -n 2 "$result" 2>/dev/null)" in
      warning|warning$'\ngone '*|warning$'\nunsure '*|warning$'\nask') verdict=$'warning\nask' ;;
      *) rm -f "$result" 2>/dev/null || true; return 0 ;;
    esac
  fi
  # No older result beside newer marks, where the new one can't be written: then the next run asks again.
  { printf '%s\n' "$verdict" > "$result.tmp" && mv -f "$result.tmp" "$result"; } 2>/dev/null \
    || rm -f "$result.tmp" "$result" 2>/dev/null || true
}

# Whether answered.smart holds what judge_drives wrote.
marked_drives() { grep -qE $'^round\t[0-9]+\t' <<<"$(marks smart)"; }

# What it holds. Without that, a kept result of `warning` means that a drive was failing, and not which one: `?`
# stands for it, since the round that comes now. So it is after an upgrade from a version that didn't note the
# drives, and when the file was damaged or deleted.
drive_marks() {
  local result="$STATE_DIR/smart" kept day
  if marked_drives; then marks smart; return; fi
  if [ -L "$result" ] || [ ! -f "$result" ]; then return 0; fi
  kept=$(head -c 100 "$result" 2>/dev/null) || return 0
  case "$kept" in
    warning|warning$'\ngone '*|warning$'\nunsure '*|warning$'\nask') ;;
    *) return 0 ;;
  esac
  day="${kept#warning}"; day="${day#$'\ngone '}"
  [[ "$day" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || day=$(date -u -r "$result" +%F)
  printf '0\t0\t0\tfailed 1 %s\t?\n' "$day"
}

# `--forget-drives`: the way to end "a drive that was failing is gone", by an admin who replaced it or took it out.
# The drives are asked first, so that one taken out a minute ago is gone, and one that is listed is not forgotten. The
# marks come before the kept result: where they can't be written, as on a full disk, all stays as it was. Without the
# result the next run asks the drives.
forget_drives() {
  local drives lines said name forgot no_room="can't write $STATE_DIR/answered.smart"
  is_root || die "run it as root: sudo $0 --forget-drives"
  [ -d "$STATE_DIR" ] || { echo "No drive is noted here."; return; }
  exec 9>"$LOCK_FILE"
  flock -w "$FORGET_WAIT_SECONDS" 9 || die "another run is busy; try again in a minute"
  if command -v smartctl >/dev/null 2>&1; then
    echo "Asking the drives. That can take a minute or more."
    drives=$(list_drives) || die "smartctl gives no list of the drives; nothing was forgotten"
    ask_drives "$(drive_links)" "$drives" "$(drive_marks | sed 's/^/m\t/')" > /dev/null \
      || die "$no_room: $(write_reason "$STATE_DIR"); nothing was forgotten"
  fi
  lines=$(drive_marks | without_gone)
  said=$(grep -E '^(forgot$|unnamed$|maybe |silent )' <<<"$lines" || true)
  lines=$(grep -vE '^(forgot$|unnamed$|maybe |silent )' <<<"$lines" || true)
  forgot=$(grep -c '^forgot$' <<<"$said" || true)
  if grep -qE '^(forgot|unnamed)$' <<<"$said"; then
    those_answered smart "$lines" || die "$no_room: $(write_reason "$STATE_DIR"); nothing was forgotten"
    rm -f "$STATE_DIR/smart" 2>/dev/null || die "can't remove $STATE_DIR/smart; the problem stays until that file is gone"
    [ "$forgot" -eq 0 ] || echo "Forgot $forgot failing drive$([ "$forgot" -eq 1 ] || echo s) that this machine doesn't see any more."
    ! grep -q '^unnamed$' <<<"$said" || echo "Forgot that a drive was failing of which no name was noted."
    echo "The next report says so."
  else
    echo "Nothing to forget: no failing drive is gone."
  fi
  while read -r said name; do
    case "$name" in /*) ;; *) name="$DRIVE_LINKS/$name" ;; esac
    case "$said" in
      maybe) echo "$name gives no verdict and may be the drive that was failing, so that stays a problem: sudo smartctl -H $name" ;;
      silent) echo "$name gives no verdict. If it was the failing one, look at it: sudo smartctl -H $name" ;;
    esac
  done <<<"$said"
  if grep -qE $'^[0-9]+\t-\t[0-9]+\tfailed ' <<<"$lines"; then echo "A drive that is here is failing. That stays a problem."; fi
}

# The drives of a --scan as a round without verdicts.
listed_drives() { # LINKS DRIVES
  local line
  local -a args names
  while read -r line; do
    read -ra args <<<"$line"
    [ "${#args[@]}" -gt 0 ] || continue
    mapfile -t names < <(drive_names "$1" "${args[@]}")
    printf 'd\t'; printf '\t%s' "${names[@]}"; echo
  done <<<"$2"
}

# What probe_smart gave -> its lines in the report.
smart_lines() {
  local more=""
  kv smart "${1%%$'\n'*}"
  [[ "$1" != *$'\n'* ]] || more="${1#*$'\n'}"
  case "$more" in
    warns*) more="${more#warns}"; kv smart_warning "${more# }" ;;
    gone\ *) kv smart_last_seen "${more#gone }" ;;
    unsure\ *) kv smart_unsure "${more#unsure }" ;;
  esac
}

# --- app health (docs/app-health.md) ------------------------------------------

# App names: 1-32 of [a-z0-9-], starting with a letter or digit.
valid_app_name() {
  # Not ending in -problems: app_<name>_problems is the problems key of app <name>, so
  # such an app would hide itself or clash with another.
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
    note apps_dir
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
    [ "$state" != unknown ] || note "$key"
    kv "$key" "$state"
    kv "${key}_problems" "$records"
  done
}

# --- web pages (a directory: never a problem, a CHECK, or a line on stderr) ------

# The search starts nothing more when NOW reaches this.
WEB_END=0

# web_run SUBJECT SECONDS TOOL...: `guarded` for this search: for that long at most, and never past
# WEB_END. Not `run`: a tool that hangs here is no CHECK. One that has to be stopped takes half
# a second more. The tool gets nothing to read.
web_run() {
  local subject="$1" most="$2" left PROBE_GRACE=0.5
  shift 2
  uptime_now; left=$((WEB_END - NOW))
  [ "$left" -ge 1 ] || return 124
  [ "$most" -le "$left" ] || most="$left"
  guarded web "$subject" "$most" "$@" < /dev/null
}

# read_address TEXT: sets ADDRESS to that IPv4 or IPv6 address in its one full form, to compare.
# Fails when it is none.
ADDRESS=""
read_address() {
  local text="${1#::[fF][fF][fF][fF]:}" part head=() tail=() zeros=() i
  ADDRESS=""
  if [[ "$text" =~ ^[0-9]+(\.[0-9]+){3}$ ]]; then
    IFS=. read -ra head <<<"$text"
    for part in "${head[@]}"; do
      if ! [[ "$part" =~ ^(0|[1-9][0-9]{0,2})$ ]] || [ "$part" -gt 255 ]; then return 1; fi
    done
    ADDRESS="$text"
    return 0
  fi
  [ "$text" = "$1" ] || return 1
  case "$text" in *[!0-9A-Fa-f:]*|*:::*|*::*::*|:[!:]*|*[!:]:) return 1 ;; esac
  IFS=: read -ra head <<<"${text%%::*}"
  case "$text" in
    *::*)
      IFS=: read -ra tail <<<"${text#*::}"
      for ((i = ${#head[@]} + ${#tail[@]}; i < 8; i++)); do zeros+=(0); done
      [ "${#zeros[@]}" -ge 1 ] || return 1 ;;
  esac
  head+=("${zeros[@]}" "${tail[@]}")
  [ "${#head[@]}" -eq 8 ] || return 1
  for part in "${head[@]}"; do
    [[ "$part" =~ ^[0-9A-Fa-f]{1,4}$ ]] || return 1
    printf -v part %x "0x$part"
    ADDRESS+="${ADDRESS:+:}$part"
  done
}

# This machine's own addresses, in their full form; none when they can't be read. And the one
# that others reach it at.
declare -A WEB_MINE=()
WEB_OWN=""

# web_addresses HUB FIRST: sets both. HUB is empty on the hub, whose own address is FIRST.
web_addresses() {
  local to="$1" text line
  WEB_MINE=() WEB_OWN="$2"
  text=$(web_run addresses 1 ip -o addr | awk '$3 ~ /^inet6?$/ { sub(/\/.*/, "", $4); print $4 }') || text=""
  while IFS= read -r line; do
    if read_address "$line"; then WEB_MINE[$ADDRESS]=yes; fi
  done <<<"$text"
  [ -n "$to" ] || return 0
  WEB_OWN=""
  case "$to" in
    *:*) ;;
    *[!0-9.]*) to=$(web_run hub 2 getent ahosts "$to" | awk '!/^(fe[89ab]|169\.254\.)/ && !n++ { print $1 }') || return 0 ;;
  esac
  [ -n "$to" ] || return 0
  WEB_OWN=$(web_run route 1 ip -o route get "$to" \
    | awk '{ for (i = 1; i < NF; i++) if ($i == "src" && !n++) print $(i + 1) }') || WEB_OWN=""
}

# web_address SCHEME HOST PORT PATH -> "ADDRESS|NOTE" for a program that listens there. The
# settings are the program's word only, so an address counts when this machine has it. Anything
# else, and anything unclear, gives "|unknown".
web_address() {
  local scheme="$1" host="$2" port="$3" path="$4" note=""
  if ! [[ "$scheme" =~ ^https?$ && "$port" =~ ^0*[0-9]{1,5}$ && "$path" =~ ^(/[A-Za-z0-9/._-]*)?$ ]] \
    || [ $((10#$port)) -lt 1 ] || [ $((10#$port)) -gt 65535 ]; then echo "|unknown"; return; fi
  case "$host" in '['*']') host="${host#\[}"; host="${host%\]}" ;; esac
  if [ "$host" = localhost ]; then note=local
  else
    case "$host" in ''|'*') host=0.0.0.0 ;; esac
    if ! read_address "$host"; then echo "|unknown"; return; fi
    case "$ADDRESS" in
      0.0.0.0|0:0:0:0:0:0:0:0)
        host="$WEB_OWN"
        if ! read_address "$host"; then echo "|unknown"; return; fi ;;
    esac
    case "$ADDRESS" in
      127.*|0:0:0:0:0:0:0:1) note=local ;;
      # A link-local one can be opened on that link only.
      fe[89ab]?:*|169.254.*) echo "|unknown"; return ;;
      *) [ -n "${WEB_MINE[$ADDRESS]:-}" ] || { echo "|unknown"; return; } ;;
    esac
    case "$ADDRESS" in *:*) host="[$host]" ;; *) host="$ADDRESS" ;; esac
  fi
  echo "$scheme://$host:$((10#$port))$path|$note"
}

# The settings of one program on stdin -> "SCHEME|HOST|PORT|PATH", "none" when it has no web page,
# or "unknown". These files hold keys and password hashes too: nothing else of them is ever
# printed, put in a variable of the shell, or in a command line, where every user could see it.
# A file with nothing in it, and one of more than WEB_FILE_MAX bytes, is unknown.

# Forgejo's app.ini, section [server].
parse_forgejo() {
  awk -v most="$WEB_FILE_MAX" '
    { size += length($0) + 1; sub(/\r$/, "") }
    NR == 1 { sub(/^\357\273\277/, "") }
    /^[ \t]*[#;]/ { next }
    # A value of several lines, in any section: what follows may not be what it looks like.
    /"""|\\[ \t]*$/ || (/^[^=:`]*[=:][ \t]*`/ && !/`.*`/) { bad = 1 }
    /^[ \t]*\[/ { s = $0; sub(/^[ \t]*\[[ \t]*/, "", s); sub(/[ \t]*\].*/, "", s); on = (s == "server"); next }
    on && /^[ \t]*(PROTOCOL|HTTP_ADDR|HTTP_PORT)[ \t]*[=:]/ {
      k = $0; sub(/[ \t]*[=:].*/, "", k); sub(/^[ \t]*/, "", k)
      v = $0; sub(/^[^=:]*[=:][ \t]*/, "", v)
      q = substr(v, 1, 1)
      if (q == "`" || q == "\"" || q == "\047") { v = substr(v, 2); if (substr(v, index(v, q) + 1) !~ /^[ \t]*([#;].*)?$/ || !index(v, q)) bad = 1; v = substr(v, 1, index(v, q) - 1) }
      else sub(/[ \t]*([#;].*)?$/, "", v)
      # "%(NAME)s" stands for another setting.
      if (v ~ /[%|]/) bad = 1
      val[k] = v
    }
    END {
      scheme = val["PROTOCOL"] == "" ? "http" : val["PROTOCOL"]
      if (!size || size > most || bad || (scheme != "http" && scheme != "https")) { print "unknown"; exit }
      print scheme "|" (val["HTTP_ADDR"] == "" ? "0.0.0.0" : val["HTTP_ADDR"]) "|" (val["HTTP_PORT"] == "" ? 3000 : val["HTTP_PORT"]) "|"
    }'
}

# Jellyfin's network.xml.
parse_jellyfin() {
  awk -v most="$WEB_FILE_MAX" '
    # What stands between <name> and </name>, or `other` without them.
    function text(name, other,    i, j) {
      i = index(xml, "<" name ">")
      if (!i) return other
      i += length(name) + 2
      j = index(substr(xml, i), "</" name ">")
      return j ? substr(xml, i, j - 1) : ""
    }
    # Whether others can reach it (3), maybe (2), or only this machine (1).
    function rank(a) { return a ~ /^(127\.|::1$)/ ? 1 : a ~ /^([Ff][Ee][89ABab][0-9A-Fa-f]:|169\.254\.)/ ? 2 : 3 }
    function yes(name, other,    v) { v = text(name, other); return v == "true" || v == "1" }
    { size += length($0) + 1; if (size <= most) xml = xml $0 " " }
    END {
      if (size > most || !index(xml, "</NetworkConfiguration>") || index(xml, "<!--") || !yes("EnableIPv4", "true")) { print "unknown"; exit }
      http = text("InternalHttpPort", "8096"); https = text("InternalHttpsPort", "8920")
      if (http == https) { http = 8096; https = 8920 }
      # Without a certificate it serves no https, whatever else is set.
      tls = yes("EnableHttps", "false") && yes("RequireHttps", "false") && text("CertificatePath", "") ~ /[^ \t]/
      host = "*"; best = 0
      n = split(text("LocalNetworkAddresses", ""), part, /<string>/)
      for (i = 2; i <= n; i++) {
        sub(/<\/string>.*/, "", part[i]); gsub(/^[ \t]+|[ \t]+$/, "", part[i])
        # An empty first one means all addresses.
        if (part[i] == "") { if (i == 2) break; continue }
        if (rank(part[i]) > best) { host = part[i]; best = rank(host) }
      }
      path = text("BaseUrl", ""); gsub(/^[ \t]+|[ \t]+$/, "", path)
      if (path != "" && path !~ /^\//) path = "/" path
      sub(/\/$/, "", path)
      if (length(path) > 64 || path !~ /^[A-Za-z0-9\/._-]*$/ || index(path, "..") || index(path, "//")) { print "unknown"; exit }
      gsub(/[|]/, "?", host)
      print (tls ? "https" : "http") "|" host "|" (tls ? https : http) "|" path
    }'
}

# Syncthing's config.xml: only its <gui> element.
parse_syncthing() {
  awk -v most="$WEB_FILE_MAX" '
    function flag(name, other,    v) {
      if (!match(tag, "[ \t]" name "[ \t]*=[ \t]*[\"\047][^\"\047]*")) return other
      v = substr(tag, RSTART, RLENGTH); sub(/^[^"\047]*["\047]/, "", v)
      return v
    }
    { size += length($0) + 1; if (size <= most) xml = xml $0 " " }
    END {
      start = match(xml, /<gui[ \t>]/)
      rest = substr(xml, start + 4)
      if (size > most || !start || !index(xml, "</configuration>") || index(xml, "<!--") || match(rest, /<gui[ \t>]/)) { print "unknown"; exit }
      tag = substr(rest, 1, index(rest, ">") - 1)
      on = flag("enabled", "true"); tls = flag("tls", "false")
      if (on == "false") { print "none"; exit }
      rest = substr(rest, 1, index(rest, "</gui>") - 1)
      i = index(rest, "<address>"); j = index(rest, "</address>")
      a = i && j > i ? substr(rest, i + 9, j - i - 9) : ""
      gsub(/^[ \t]+|[ \t]+$/, "", a)
      # Without a port, or a socket.
      if (on != "true" || (tls != "true" && tls != "false") || a !~ /:[0-9]+$/ || a ~ /[\/|]/) { print "unknown"; exit }
      port = a; sub(/.*:/, "", port); sub(/:[0-9]+$/, "", a)
      print (tls == "true" ? "https" : "http") "|" a "|" port "|"
    }'
}

# CUPS' cupsd.conf. Of several lines the first that others can reach. A missing WebInterface line
# means yes: so cupsd is built for Ubuntu 26.04 and 26.10, whatever its manual page says.
# DefaultEncryption asks for encryption at a login only, on the same port: that stays http.
parse_cups() {
  awk -v most="$WEB_FILE_MAX" '
    BEGIN { web = 1 }
    { size += length($0) + 1; sub(/\r$/, ""); sub(/#.*/, ""); sub(/^[ \t]+/, ""); sub(/[ \t]+$/, "") }
    /^<\// { inside = 0; next }
    /^</ { inside = 1; next }
    inside || $0 == "" { next }
    { k = tolower($1); v = $0; sub(/^[^ \t]+[ \t]*/, "", v) }
    k == "webinterface" {
      v = tolower(v)
      if (v ~ /^(true|on|enabled|yes)$/ || v + 0 != 0) web = 1
      else if (v ~ /^(false|off|disabled|no|0)$/) web = 0
      next
    }
    k ~ /^(ssl)?(listen|port)$/ && v !~ /^\// && v != "" {
      if (v ~ /^[0-9]+$/) { host = "*"; port = v }
      else if (v ~ /:[^]:]*$/) { host = v; sub(/:[^:]*$/, "", host); port = v; sub(/.*:/, "", port) }
      else { host = v; port = 631 }
      if (host == "") host = "*"
      gsub(/[|]/, "?", host); gsub(/[|]/, "?", port)
      if (tolower(host) == "localhost") host = "localhost"
      # A name that is no address hides whether others can reach it, and a link-local address has
      # no form that opens everywhere, so these come before "local" and after the others.
      if (host == "localhost" || host ~ /^(127\.|\[?::1\]?$)/) rank = 1
      else if (host ~ /^(\[?[Ff][Ee][89ABab][0-9A-Fa-f]:|169\.254\.)/) rank = 2
      else rank = (host ~ /^[0-9.]+$|^\[?[0-9A-Fa-f:]*:|^\*$/) ? 3 : 2
      if (rank > best) { best = rank; found = (k ~ /^ssl/ ? "https" : "http") "|" host "|" port "|" }
    }
    END {
      if (!size || size > most) print "unknown"
      else if (!web || !best) print "none"
      else print found
    }'
}

# root_only FILE: whether nobody but root can change what is there: root's file, in folders that
# are root's up to the top, without a link.
root_only() {
  local path="$1" want=regular
  while trusted "$(file_facts "${path:-/}")" "$want"; do
    if [ -z "$path" ] || [ "$path" = "$WEB_ROOT" ]; then return 0; fi
    path="${path%/*}"; want=directory
  done
  return 1
}

# To read a file with: never through a link in the last step, never waiting for a fifo, and one
# byte more than WEB_FILE_MAX at most.
WEB_DD="iflag=nofollow,nonblock,count_bytes bs=65536 count=$((WEB_FILE_MAX + 1)) status=none"

# web_read_as UID GID SUBJECT TOOL...: `web_run` with the rights of that account and that group, and
# with none of root's. Both are numbers that were looked up and checked; the "+" keeps setpriv
# from taking one for a name. Not with `runuser`, which writes two lines into the journal each time.
web_read_as() {
  local uid="$1" gid="$2" subject="$3"
  shift 3
  if ! [[ "$uid" =~ ^[1-9][0-9]*$ && "$gid" =~ ^[1-9][0-9]*$ ]]; then return 1; fi
  if ! is_root; then web_run "$subject" 1 "$@"; return; fi
  web_run "$subject" 1 setpriv --reuid="+$uid" --regid="+$gid" --clear-groups --inh-caps=-all --no-new-privs -- "$@"
}

# read_settings ACCOUNT GROUP FILE: a service's settings, read as the account that its unit names,
# so that this account can't lead root to a file that it can't read itself. Fails when there is no
# such account, and when it is root under another name. Without an account the service is root's
# own, and then nobody else may be able to change the file.
read_settings() {
  local account="$1" group="$2" file="$WEB_ROOT$3" line name uid gid own
  case "$3" in /*) ;; *) return 1 ;; esac
  if [ -z "$account" ]; then
    root_only "$file" || return 1
    # shellcheck disable=SC2086  # words of our own
    web_run "$file" 1 dd if="$file" $WEB_DD
    return
  fi
  line=$(web_run "account $account" 1 getent passwd -- "$account") || return 1
  IFS=: read -r name _ uid own _ <<<"$line"
  [ "$name" = "$account" ] || [ "$uid" = "$account" ] || return 1
  if [ -n "$group" ]; then
    line=$(web_run "group $group" 1 getent group -- "$group") || return 1
    IFS=: read -r name _ gid _ <<<"$line"
    [ "$name" = "$group" ] || [ "$gid" = "$group" ] || return 1
  else gid="$own"
  fi
  # shellcheck disable=SC2086  # words of our own
  web_read_as "$uid" "$gid" "$file" dd if="$file" $WEB_DD
}

# web_found NAME RESULT: the line for what a parser found, "is|NAME|ADDRESS|NOTE", or "none|NAME" for
# a program that isn't there or a page that is switched off.
web_found() {
  local scheme host port path
  case "$2" in
    none) echo "none|$1" ;;
    *'|'*) IFS='|' read -r scheme host port path <<<"$2"; echo "is|$1|$(web_address "$scheme" "$host" "$port" "$path")" ;;
    *) echo "is|$1||unknown" ;;
  esac
}

# Whether the unit $1 is installed, from its file: for when systemd doesn't say.
unit_file() {
  local dir
  for dir in /etc/systemd/system /usr/lib/systemd/system; do
    dir="$WEB_ROOT$dir/$1"
    if [ -L "$dir" ] && [ "$dir" -ef /dev/null ]; then return 1; fi
    [ ! -e "$dir" ] || return 0
  done
  return 1
}

# For Open WebUI only its snap is read; any other kind has an unknown address.
open_webui_file() { [ -d "$WEB_ROOT/snap/open-webui" ] || unit_file open-webui.service; }

# The lines of the services that are installed. One that is masked can't run and has no page.
# What hangs is unknown, and the others go on.
web_services() {
  local text k v id="" state="" as="" in="" run="" file found
  local -A account=() group=() exec=()
  if text=$(web_run services 2 systemctl show -p Id,LoadState,User,Group,ExecStart -- \
    forgejo.service jellyfin.service cups.service open-webui.service); then
    while IFS='=' read -r k v; do
      case "$k" in
        Id) id="$v" ;;
        LoadState) state="$v" ;;
        User) as="$v" ;;
        Group) in="$v" ;;
        ExecStart) run="${run:-$v}" ;;
        '')
          if [ "$state" = loaded ]; then account[$id]="$as"; group[$id]="$in"; exec[$id]="$run"; fi
          id="" state="" as="" in="" run="" ;;
      esac
    done <<<"$text"$'\n'
  else
    web_unread ""
    [ -d "$WEB_ROOT/snap/open-webui" ] || return 0
  fi

  id=forgejo.service
  if [ -n "${account[$id]+is}" ]; then
    file=/etc/forgejo/app.ini
    if [[ "${exec[$id]}" =~ argv\[\]=[^\;]*[[:space:]](--config|-c)[=[:space:]]([^[:space:]]+) ]]; then file="${BASH_REMATCH[2]}"; fi
    found=$(read_settings "${account[$id]}" "${group[$id]}" "$file" | parse_forgejo) || found=unknown
    web_found Forgejo "$found"
  else web_found Forgejo none
  fi
  id=jellyfin.service
  if [ -n "${account[$id]+is}" ]; then
    found=$(read_settings "${account[$id]}" "${group[$id]}" /etc/jellyfin/network.xml | parse_jellyfin) || found=unknown
    web_found Jellyfin "$found"
  else web_found Jellyfin none
  fi
  id=cups.service
  if [ -n "${account[$id]+is}" ]; then
    found=$(read_settings "${account[$id]}" "${group[$id]}" /etc/cups/cupsd.conf | parse_cups) || found=unknown
    web_found CUPS "$found"
  else web_found CUPS none
  fi
  if [ -d "$WEB_ROOT/snap/open-webui" ]; then
    # With an unset name `snap get` gives nothing at all.
    found=$(web_run snap 2 snap get open-webui host port | awk '$1 == "host" { h = $2 } $1 == "port" { p = $2 } END { print "http|" h "|" p "|" }') \
      || found=$(web_run snap 2 snap get open-webui port | awk 'NR == 1 { print "http|127.0.0.1|" $1 "|" }') || found=unknown
    web_found "Open WebUI" "$found"
  elif [ -n "${account[open-webui.service]+is}" ]; then
    web_found "Open WebUI" unknown
  else web_found "Open WebUI" none
  fi
}

# web_unread LINES: the lines for the services that LINES say nothing about: unknown when their files
# say that they are installed. With nothing but what bash does itself, so that it can't hang.
web_unread() {
  local name
  for name in Forgejo Jellyfin CUPS "Open WebUI"; do
    case $'\n'"$1" in *$'\n'"is|$name|"*|*$'\n'"none|$name"$'\n'*) continue ;; esac
    if [ "$name" = "Open WebUI" ]; then open_webui_file || continue
    else unit_file "${name,,}.service" || continue
    fi
    web_found "$name" unknown
  done
}

# The kernel's list of what is mounted, and from it the type for each place; the last line for a
# place is the one on top.
WEB_MOUNTS=/proc/self/mounts
declare -A WEB_MOUNTED=()
web_mounts() {
  local place type
  WEB_MOUNTED=()
  # The kernel writes a space in a name as \040.
  while read -r _ place type _; do printf -v place %b "$place"; WEB_MOUNTED[$place]="$type"; done < "$WEB_MOUNTS"
}

# far_away FOLDER: whether it lies on a network, FUSE or automount file system. Asked of the
# kernel's list, a step at a time, so that such a place is never touched to find out. More than
# 8 links on the way count as far away.
far_away() {
  local rest="$1/" at="" part links=0 target
  while :; do
    case "${WEB_MOUNTED[${at:-/}]:-}" in
      nfs*|cifs|smb*|afs|9p|ceph|glusterfs|lustre|beegfs|gfs2|ocfs2|gpfs|orangefs|pvfs2|coda|ncpfs|fuse|fuse.*|autofs) return 0 ;;
    esac
    if [ -n "$at" ] && [ -L "$WEB_ROOT$at" ]; then
      links=$((links + 1)); [ "$links" -le 8 ] || return 0
      target=$(readlink -- "$WEB_ROOT$at") || return 0
      rest="$target/$rest"
      case "$target" in /*) at="" ;; *) at="${at%/*}" ;; esac
    fi
    while :; do
      [ -n "$rest" ] || return 1
      part="${rest%%/*}"; rest="${rest#*/}"
      case "$part" in ''|.) ;; ..) at="${at%/*}" ;; *) at="$at/$part"; break ;; esac
    done
  done
}

# The lines of the ordinary accounts with settings of Syncthing, read with that account's rights.
# Only accounts of this machine's own list, and the first of each name, as the system does it; 20
# entries at most. Syncthing takes ~/.config first, and ~/.local/state only when no settings are
# there. An account's name is always shown: it is that account's word where its page is.
web_homes() {
  local account uid gid home found rc all=yes known=yes text i entries=0
  local -A had=() shown=() number=()
  local accounts=() uids=() gids=() homes=()
  # shellcheck disable=SC2016  # expanded by the inner sh
  local script='cd -- "$1" || exit 3
    for d in .config .local/state; do
      f="$d/syncthing/config.xml"
      [ -e "$f" ] || [ -L "$f" ] || continue
      for part in "${d%/*}" "$d" "$d/syncthing"; do [ ! -L "$part" ] || exit 4; done
      shift
      exec dd if="$f" "$@"
    done
    exit 3'
  type -P syncthing > /dev/null || return 0
  web_mounts 2>/dev/null || true
  if [ "${#WEB_MOUNTED[@]}" -eq 0 ]; then web_found Syncthing unknown; return 0; fi
  while IFS=: read -r account _ uid gid _ home _; do
    [ -n "$account" ] && [ -z "${had[$account]:-}" ] || continue
    had[$account]=yes
    [[ "$uid" =~ ^[1-9][0-9]{3,4}$ ]] && [ "$uid" -lt 60000 ] || continue
    # Not one whose main group is root's: there are no rights to read it with.
    [[ "$gid" =~ ^[1-9][0-9]*$ ]] || continue
    case "$home" in /?*) ;; *) continue ;; esac
    accounts+=("$account"); uids+=("$uid"); gids+=("$gid"); homes+=("$home")
  done < "$WEB_ROOT/etc/passwd"
  [ "${#accounts[@]}" -gt 0 ] || return 0

  # The system must know the name by the same number. Asked before the homes are read, which may
  # take all the time there is.
  text=$(web_run accounts 1 getent passwd -- "${accounts[@]}") || [ "$?" -eq 2 ] || known=""
  while IFS=: read -r account _ uid _; do [ -z "$account" ] || number[$account]="$uid"; done <<<"$text"

  for i in "${!accounts[@]}"; do
    account="${accounts[$i]}"; uid="${uids[$i]}"; gid="${gids[$i]}"; home="${homes[$i]}"
    [ -z "$known" ] || [ "${number[$account]:-}" = "$uid" ] || continue
    [ "$entries" -lt "$WEB_MAX" ] || break
    uptime_now; [ "$NOW" -lt "$WEB_END" ] || { all=""; break; }
    if far_away "$home"; then continue; fi
    rc=0
    # shellcheck disable=SC2086  # words of our own
    found=$(web_read_as "$uid" "$gid" "home $uid" sh -c "$script" sh "$WEB_ROOT$home" $WEB_DD | parse_syncthing) || rc=$?
    # 3: this account has none.
    case "$rc" in 0) ;; 3) continue ;; *) found=unknown ;; esac
    [ -n "$known" ] || [ "$found" = none ] || found=unknown
    entries=$((entries + 1))
    # A name that is long or has other characters is cut and gets its number, so that two never
    # look the same.
    if ! [[ "$account" =~ ^[A-Za-z0-9._-]{1,20}$ ]] || [ -n "${shown[${account,,}]:-}" ]; then
      account="${account//[!A-Za-z0-9._-]/?}"; account="${account:0:14}~$uid"
    fi
    shown[${account,,}]=yes
    web_found "Syncthing ($account)" "$found"
  done
  # Not every account was looked at.
  [ -n "$all" ] || web_found Syncthing unknown
}

# The machine's own list on stdin (docs/formats.md) -> "add|NAME|ADDRESS", "hide|NAME" and
# "bad|LINE|REASON" lines. A bad line is never quoted: it could hold a password by mistake.
parse_web_list() {
  awk -v max="$WEB_MAX" '
    function bad(why) { print "bad|" NR "|" why }
    function ipv4(h,    p, i) {
      if (split(h, p, ".") != 4) return 0
      for (i = 1; i <= 4; i++) if (p[i] !~ /^(0|[1-9][0-9]?[0-9]?)$/ || p[i] + 0 > 255) return 0
      return 1
    }
    function ipv6(h,    p, i, n, short) {
      if (h ~ /:::|::.*::|^:[^:]|[^:]:$/) return 0
      short = sub(/::/, ":", h); gsub(/^:|:$/, "", h)
      n = h == "" ? 0 : split(h, p, ":")
      for (i = 1; i <= n; i++) if (p[i] !~ /^[0-9A-Fa-f][0-9A-Fa-f]?[0-9A-Fa-f]?[0-9A-Fa-f]?$/) return 0
      return short ? n < 8 : n == 8
    }
    { sub(/\r$/, ""); sub(/^[ \t]*#.*/, ""); sub(/[ \t]+#.*/, ""); gsub(/^[ \t]+|[ \t]+$/, "") }
    $0 == "" { next }
    !index($0, "=") { bad("not NAME = ADDRESS or NAME = hide"); next }
    {
      name = substr($0, 1, index($0, "=") - 1); sub(/[ \t]+$/, "", name)
      a = substr($0, index($0, "=") + 1); sub(/^[ \t]+/, "", a)
      if (name == "") { bad("no name"); next }
      if (name ~ /:\/\/|@/) { bad("name that looks like an address"); next }
      if (length(name) > 32) { bad("name longer than 32 characters"); next }
      if (name ~ /  /) { bad("name with more than one space in a row"); next }
      if (name ~ /[^ -~]|[|]/) { bad("name with a character other than plain letters, digits and signs"); next }
      if (tolower(name) in had) { bad("name is there already"); next }
      if (a == "hide") { had[tolower(name)] = 1; print "hide|" name; next }
      if (a !~ /^https?:\/\//) { bad("address doesn\047t start with http:// or https://"); next }
      if (length(a) > 200) { bad("address longer than 200 characters"); next }
      if (index(a, "@")) { bad("address with a user name or password"); next }
      if (a ~ /[?#]/) { bad("address with a part after ? or #"); next }
      host = a; sub(/^https?:\/\//, "", host); path = host
      sub(/\/.*/, "", host); path = substr(path, length(host) + 1)
      port = host
      if (host ~ /^\[/) { sub(/^\[[^\]]*\]/, "", port); sub(/\].*/, "]", host); ok = host ~ /^\[.*\]$/ && ipv6(substr(host, 2, length(host) - 2)) }
      else { sub(/^[^:]*/, "", port); sub(/:.*/, "", host); ok = host ~ /[^0-9.]/ ? host ~ /^[A-Za-z0-9]([A-Za-z0-9.-]*[A-Za-z0-9.])?$/ : ipv4(host) }
      if (port != "" && (port !~ /^:[0-9][0-9]?[0-9]?[0-9]?[0-9]?$/ || substr(port, 2) + 0 < 1 || substr(port, 2) + 0 > 65535)) ok = 0
      if (!ok) { bad("no such host or port"); next }
      if (path !~ /^[A-Za-z0-9\/._~-]*$/) { bad("path with a character other than letters, digits and / . _ ~ -"); next }
      if (++n > max) { bad("more than " max " addresses"); next }
      had[tolower(name)] = 1
      print "add|" name "|" a
    }'
}

NOT_READ="could not be read"
# own_list FILE PARSER: a list of this machine's admin, parsed; "bad|0|REASON" when the whole file is
# ignored. Only inside `in_time`.
own_list() {
  local file="$1" parser="$2" facts text read=(dd if="$1")
  # shellcheck disable=SC2206  # words of our own
  read+=($WEB_DD)
  facts=$(file_facts "$file") || return 0
  if ! trusted "$facts" regular; then
    facts=$(untrusted_reason "$facts"); echo "bad|0|${facts#registration }"
  elif ! root_only "$file"; then echo "bad|0|in a folder that others than root can change"
  elif [ "$(stat -c %s -- "$file")" -gt "$WEB_FILE_MAX" ]; then echo "bad|0|larger than $WEB_FILE_MAX bytes"
  elif text=$(web_run list 1 "${read[@]}" | tr -d '\000' | "$parser"); then [ -z "$text" ] || printf '%s\n' "$text"
  else echo "bad|0|$NOT_READ"
  fi
}

# list_faults MEANING: the "bad" lines of own_list on stdin, as people read them. MEANING: what follows
# when the whole file is ignored.
list_faults() {
  awk -F'|' -v meaning="$1" '$1 != "bad" { next } $2 == 0 { print "ignored: " $3 "; " meaning; next } { print "line " $2 ": " $3 }'
}

# note_list FILE NAME FAULTS PARSED: tells the journal once per change of the machine's own list what is
# wrong in it, as the function FAULTS puts it. That is not worth a mail from cron. The file as it was
# then is kept in STATE_DIR as NAME, and where that can't be written nothing is told, or it would be
# told again in every run. That it could not be read has nothing to do with a change: it is told when it
# begins, which NAME.unread remembers, and again only after it could be read.
note_list() {
  local list="$1" file="$STATE_DIR/$2" now last="" tmp faults
  now=$(stat -c '%d %i %u %a %s %y %z' -- "$list" 2>/dev/null) || { rm -f "$file" "$file.unread"; return 0; }
  if [ "$4" = "bad|0|$NOT_READ" ]; then file+=.unread now=unread; else rm -f "$file.unread"; fi
  if [ -f "$file" ] && [ ! -L "$file" ]; then IFS= read -r last < "$file" || true; fi
  [ "$now" != "$last" ] || return 0
  tmp=$(mktemp "$STATE_DIR/out.XXXXXX" 2>/dev/null) || return 0
  { printf '%s\n' "$now" > "$tmp" && mv -fT "$tmp" "$file"; } 2>/dev/null || { rm -f "$tmp"; return 0; }
  faults=$(printf '%s\n' "$4" | "$3" | awk 'NR <= 5 { out = out (NR > 1 ? "; " : "") $0 } END { if (NR > 5) out = out "; and " NR - 5 " more"; print out }')
  [ -z "$faults" ] || web_run journal 2 systemd-cat -t stix -p warning printf '%s\n' "$list: $faults" > /dev/null || true
}

web_list() { own_list "$WEB_LIST" parse_web_list; }
web_list_faults() { list_faults "entries that it hides may show"; }
note_web_list() { note_list "$WEB_LIST" web_list web_list_faults "$1"; }

# web_table: the search's lines and those of the machine's own list on stdin -> the web_N_* keys.
# Whatever stands in an address or a note that doesn't belong there makes it unknown. No awk: it
# comes after the time is up, and bash alone can't hang here.
web_table() {
  local kind name address note k i adds=0 listed=0 out=0
  local good='^https?://([A-Za-z0-9.-]+|\[[0-9A-Fa-f:]+\])(:[0-9]+)?(/[A-Za-z0-9/._~-]*)?$'
  local names=() keys=() late=() early=()
  local -A addresses=() notes=() gone=() by_hand=()
  while IFS='|' read -r kind name address note _; do
    case "$kind" in
      is) early+=("$name|$address|$note") ;;
      add) adds=$((adds + 1)); by_hand[${name,,}]=1; late+=("$name|$address|hand") ;;
      hide) gone[${name,,}]=1 ;;
    esac
  done
  # Those by hand last: they take the place of what was found.
  for i in "${early[@]}" "${late[@]}"; do
    IFS='|' read -r name address note <<<"$i"
    if [ "${#address}" -gt 200 ] || { [ -n "$address" ] && ! [[ "$address" =~ $good ]]; } || ! [[ "$note" =~ ^(local|hand)?$ ]]; then
      address="" note=unknown
    fi
    k="${name,,}"
    if [ -z "${notes[$k]+is}" ]; then names+=("$name"); keys+=("$k"); fi
    addresses[$k]="$address" notes[$k]="$note"
  done
  for i in "${!names[@]}"; do
    k="${keys[$i]}"
    if [ -z "${by_hand[$k]:-}" ]; then
      [ -z "${gone[$k]:-}" ] || continue
      # The own list has room first.
      listed=$((listed + 1)); [ "$listed" -le $((WEB_MAX - adds)) ] || continue
    fi
    out=$((out + 1))
    printf 'web_%d_name=%s\nweb_%d_addr=%s\n' "$out" "${names[$i]}" "$out" "${addresses[$k]}"
    [ -z "${notes[$k]}" ] || printf 'web_%d_note=%s\n' "$out" "${notes[$k]}"
  done
}

# web_search HUB ADDRESS END: the search itself. Each line goes out as soon as it is known, and stays
# when the search is ended after it. "end|homes" and "end|search" say how far it came.
web_search() {
  local list
  WEB_END="$3"
  list=$(web_list) || list=""
  [ -z "$list" ] || printf '%s\n' "$list"
  note_web_list "$list"
  WEB_END=$(($3 - WEB_HOMES_SECONDS))
  web_addresses "$1" "$2"
  web_services || true
  WEB_END="$3"
  web_homes || true
  echo "end|homes"
}

# end_search GROUP: ends the search with all that it started. The tools have a process group of their
# own each. Everything is stopped first, so that nothing new is started meanwhile.
end_search() {
  local leader="$1" dir
  local -A inside=() tools=()
  kill -STOP -- "-$leader" 2>/dev/null || return 0
  for dir in /proc/[0-9]*; do
    read_process "${dir#/proc/}"
    if [ "$PROC_GROUP" = "$leader" ]; then inside[${dir#/proc/}]=yes
    elif [ -n "$PROC_GROUP" ]; then tools[$PROC_GROUP]+=" $PROC_PARENT"
    fi
  done
  for dir in "${!tools[@]}"; do
    # Each word is the parent of one process of that group.
    for PROC_PARENT in ${tools[$dir]}; do
      [ -z "${inside[$PROC_PARENT]:-}" ] || kill -KILL -- "-$dir" 2>/dev/null || true
    done
  done
  kill -KILL -- "-$leader" 2>/dev/null || true
}

# A signal during the search: it isn't in our process group, so it has to be ended too. The names are
# `in_time`'s own.
search_interrupted() {
  local IFS=$' \t\n'  # not that of the `read` it came in
  # So early that its group isn't known yet.
  if [ -z "$leader" ] && [ -n "$from" ]; then IFS='|' read -r -t 2 -u "$from" _ leader || true; fi
  [ -z "$leader" ] || end_search "$leader"
  trap - "$1"
  kill -s "$1" "$BASHPID"
}

# heard: waits for the next line of the search, a second at most, and puts it where it belongs. Fails
# when there are no more. `read` goes by the wall clock: when that is set it can give up in the middle of
# a line, so the part that came is kept for the next time.
heard() {
  local text="" rc=0
  IFS= read -r -t 1 -u "$from" text || rc=$?
  part+="$text"
  [ "$rc" -le 128 ] || return 0
  [ "$rc" -eq 0 ] || return 1
  case "$part" in
    'end|homes') done_homes=yes ;;
    'end|search') over=yes ;;
    *) found+="$part"$'\n' ;;
  esac
  part=""
}

# in_time FUNCTION ARGUMENTS...: runs that search, which has WEB_SECONDS from the caller's NOW, and ends it
# with all that it started where it still runs WEB_ENDING_SECONDS after those. Its lines are in the caller's `found`;
# `over` is empty when it was ended, and `done_homes` when it hadn't come so far.
in_time() {
  local from="" leader="" part="" end sig
  # shellcheck disable=SC2064  # this signal, now
  for sig in INT TERM HUP; do trap "search_interrupted $sig" "$sig"; done
  end=$((NOW + WEB_SECONDS + WEB_ENDING_SECONDS))
  # With job control the search gets a process group of its own, whose number it tells first. Inside it
  # that is off again, see `limited`. Where nobody listens any more it doesn't begin. It holds neither
  # the lock nor cron's mail.
  exec {from}< <(exec 3>&- 9>&-; let_go; set -m
    { set +em; echo "group|$BASHPID" || exit; "$@"; echo "end|search"; } < /dev/null &)
  # No time limit: only bash itself has a hand in this line.
  IFS='|' read -r -u "$from" _ leader || true
  while uptime_now; [ -z "$over" ] && [ "$NOW" -lt "$end" ] && heard; do :; done
  if [ -z "$over" ]; then
    [ -z "$leader" ] || end_search "$leader"
    # What was on its way.
    uptime_now; end=$((NOW + 2))
    while uptime_now; [ "$NOW" -lt "$end" ] && heard; do :; done
  fi
  exec {from}<&-
  trap - INT TERM HUP
}

# probe_web HUB IPS: the web_N_* lines. The search takes WEB_SECONDS, and each step has its own limit,
# so that one that hangs doesn't cost the others their turn; the last three seconds are kept for the
# homes. Those limits hold for the tools. All the rest, such as an awk that gets no turn, is held by
# the one around it, `in_time`. What was found by then stays, and the rest is unknown.
probe_web() {
  local first="" ip found="" over="" done_homes="" files=() file
  for ip in $2; do
    case "$ip" in unknown|169.254.*) ;; *) first="$ip"; break ;; esac
  done
  uptime_now
  in_time web_search "$1" "$first" "$((NOW + WEB_SECONDS))"
  if [ -z "$over" ]; then
    found+=$(web_unread "$found")$'\n'
    if [ -z "$done_homes" ] && type -P syncthing > /dev/null; then found+="is|Syncthing||unknown"$'\n'; fi
    # Its files that weren't put in their place.
    for file in "$STATE_DIR"/out.??????; do
      if [ -f "$file" ] && [ "$file" != "$HUNG_FILE" ] && [ "$file" != "$OUT_FILE" ]; then files+=("$file"); fi
    done
    [ "${#files[@]}" -eq 0 ] || PROBE_GRACE=0.5 limited 1 rm -f -- "${files[@]}" || true
  fi
  # Not `<<<`: that puts more than a pipe holds into a file.
  printf '%s' "$found" | web_table
}

# check_list LIST FAULTS FILE: for `stix setup`: what is wrong in one of the machine's own lists, if
# anything. Two functions of ours, and the list's file. Under the same limit; past it, it says so and fails.
check_list() {
  # shellcheck disable=SC2034  # `heard` sets them
  local found="" over="" done_homes=""
  uptime_now; WEB_END=$((NOW + WEB_SECONDS))
  in_time checked "$1" "$2"
  [ -n "$over" ] || die "could not check $3 in time"
  printf '%s' "$found"
}
checked() { "$1" | "$2"; }

# --- a desktop's ignored units -------------------------------------------------

# The list on stdin (docs/formats.md) -> "unit|NAME" and "bad|LINE|REASON" lines.
parse_unit_list() {
  awk '
    function bad(why) { print "bad|" NR "|" why }
    { sub(/\r$/, ""); sub(/^[ \t]*#.*/, ""); sub(/[ \t]+#.*/, ""); gsub(/^[ \t]+|[ \t]+$/, "") }
    $0 == "" { next }
    /[ \t]/ { bad("more than one name"); next }
    /[*?\[\]]/ { bad("a pattern; only whole names count"); next }
    /[^A-Za-z0-9:_.\\@-]/ { bad("not a unit name"); next }
    !/\.(service|socket|device|mount|automount|swap|target|path|timer|slice|scope)$/ { $0 = $0 ".service" }
    length($0) > 255 { bad("longer than 255 characters"); next }
    /^[.@]/ { bad("not a unit name"); next }
    /@\.[a-z]+$/ { bad("a template; name the unit made from it, as in NAME@this.service"); next }
    { print "unit|" $0 }'
}
unit_list() { own_list "$UNIT_LIST" parse_unit_list; }
unit_list_faults() { list_faults "every failed unit counts"; }

# unit_search END UNITS: what `in_time` runs. Of those units the ones that the list names, a "unit|NAME"
# each, then a word to the journal. Only those go out, since the caller takes a line at a time and the
# list can have thousands. After "end|homes" the answer is whole.
unit_search() {
  local list
  WEB_END="$1"
  list=$(unit_list) || list=""
  printf '%s\n' "$2" "$list" | awk '
    NR == 1 { n = split($0, unit, " "); for (i = 1; i <= n; i++) failed[unit[i]]; next }
    sub(/^unit\|/, "") && ($0 in failed) { print "unit|" $0; delete failed[$0] }'
  echo "end|homes"
  note_list "$UNIT_LIST" ignored_units unit_list_faults "$list"
}

# split_failed UNITS: puts those that the list names into FAILED_IGNORED and the others into FAILED, both
# as names with a space between. UNITS is what probe_failed_units said; without a list that is read, all
# of it stays.
FAILED="" FAILED_IGNORED=""
split_failed() {
  local found="" over="" done_homes="" unit units WEB_SECONDS=5
  FAILED="$1" FAILED_IGNORED=""
  case "$1" in none|unknown) ;; *) FAILED="" ;; esac
  uptime_now
  in_time unit_search "$((NOW + WEB_SECONDS))" "$1"
  if [ -z "$done_homes" ]; then
    # Ended before it had an answer, so before it could tell.
    found=""
    uptime_now; WEB_END=$((NOW + 3))
    note_list "$UNIT_LIST" ignored_units unit_list_faults "bad|0|$NOT_READ"
  fi
  [ -z "$FAILED" ] || return 0
  read -ra units <<<"$1"
  for unit in "${units[@]}"; do
    case $'\n'"$found" in
      *$'\n'"unit|$unit"$'\n'*) FAILED_IGNORED+="${FAILED_IGNORED:+ }$unit" ;;
      *) FAILED+="${FAILED:+ }$unit" ;;
    esac
  done
  FAILED="${FAILED:-none}"
}

# --- config and delivery -------------------------------------------------------

# refuse REASON: the settings can't be gone by. On stderr in every run, which cron mails, and once per
# change of the file in the journal too. `stix setup`, which asks, shows it itself, and says that it
# changed nothing.
refuse() {
  [ -n "$ASKED" ] || set -- "$1; nothing was sent"
  local file="$STATE_DIR/settings" now last=""
  if [ -z "$ASKED" ] && mkdir -p "$STATE_DIR" 2>/dev/null && chmod 700 "$STATE_DIR" 2>/dev/null; then
    now=$(stat -L -c '%d %i %u %a %s %y %z' -- "$CONFIG_FILE" 2>/dev/null) || now=none
    if [ -f "$file" ] && [ ! -L "$file" ]; then IFS= read -r last < "$file" || true; fi
    # Where it can't be kept nothing is told, or it would be told again in every run.
    if [ "$now" != "$last" ] && printf '%s\n' "$now" 2>/dev/null > "$file.tmp" && mv -fT "$file.tmp" "$file" 2>/dev/null; then
      timeout -k 1 5 systemd-cat -t stix -p warning printf '%s\n' "$1" > /dev/null 2>&1 < /dev/null || true
    fi
  fi
  die "$1"
}

# Read STIX_* settings without executing the file. This is the one rule for what a machine is:
# `stix setup` asks for it here (`--settings`). Lines are read as 0.1.5 did, so that a machine that
# reported goes on reporting: NAME=VALUE from the start of the line, with or without double quotes, and
# the last one counts. All else is passed over. Only where that gives no role is a line refused that
# was meant to give one: such a file must not pass for one of a machine that isn't set up.
load_config() {
  local k v line
  STIX_ROLE="${STIX_ROLE:-}"; STIX_HUB_HOST="${STIX_HUB_HOST:-}"; STIX_HUB_USER="${STIX_HUB_USER:--}"
  ROLES=0
  # A link to /dev/null is a file with nothing in it.
  if [ ! "$CONFIG_FILE" -ef /dev/null ] && { [ -e "$CONFIG_FILE" ] || [ -L "$CONFIG_FILE" ]; }; then
    if [ -d "$CONFIG_FILE" ]; then
      refuse "$CONFIG_FILE is a folder, not a file; move it away (for example to $CONFIG_FILE.old) and run setup again"
    elif [ ! -f "$CONFIG_FILE" ]; then
      refuse "$CONFIG_FILE is not a regular file; move it away and run setup again"
    elif [ ! -r "$CONFIG_FILE" ]; then
      refuse "$CONFIG_FILE can't be read (owner and rights: $(stat -L -c '%U:%G %a' -- "$CONFIG_FILE" 2>/dev/null || echo unknown))"
    # Setup shows such a file, or writes it anew.
    elif [ -z "$ASKED" ] && [ "$(tr -dc '\0' 2>/dev/null < "$CONFIG_FILE" | head -c 1 | wc -c)" -gt 0 ]; then
      refuse "$CONFIG_FILE is not a text file (it has a zero byte in it); move it away and run setup again"
    fi
    while IFS='=' read -r k v; do
      v="${v%\"}"; v="${v#\"}"
      case "$k" in
        STIX_ROLE) STIX_ROLE="$v"; ROLES=$((ROLES + 1)) ;;
        STIX_HUB_HOST) STIX_HUB_HOST="$v" ;;
        STIX_HUB_USER) STIX_HUB_USER="$v" ;;
      esac
    done < <(grep -E '^STIX_[A-Z_]+=' "$CONFIG_FILE" 2>/dev/null)
    if [ -z "$STIX_ROLE" ]; then
      line=$(grep -aiE "^($BOM)?[[:space:]]*(export[[:space:]]+(.*[[:space:]])?)?STIX_ROLE[[:space:]]*=[[:space:]\"']*[a-z]" "$CONFIG_FILE" \
        | tr -d '\0' | grep -avE -m 1 '^STIX_ROLE=') || line=""
      [ -z "$line" ] || refuse "$CONFIG_FILE: the line '$(one_line "${line:0:80}")' gives no role; it must be STIX_ROLE=hub, STIX_ROLE=node or STIX_ROLE=desktop, from the start of the line"
    fi
  fi
  case "$STIX_ROLE:$STIX_HUB_HOST$STIX_HUB_USER" in
    :*|hub:*) ;;
    *$'\r'*) refuse "$CONFIG_FILE has Windows line ends; save it with Unix ones (\`sudo sed -i 's/\\r\$//' $CONFIG_FILE\` does that)" ;;
  esac
  case "$STIX_ROLE" in
    ''|hub|node|desktop) ;;
    *) refuse "unknown STIX_ROLE '$(one_line "${STIX_ROLE:0:80}")' in $CONFIG_FILE; it must be hub, node or desktop, with nothing before or after it" ;;
  esac
  # Not said. An empty one is a mistake, which deliver_node tells.
  case "$STIX_HUB_USER $STIX_ROLE" in
    '- desktop') STIX_HUB_USER=vitals-desktops ;;
    '- '*) STIX_HUB_USER=vitals ;;
  esac
}

# unreachable TEXT: whether that, all that scp and ssh said, means that the hub can't be reached: no name,
# no route, refused, or no answer in time. ssh's own words, each a line of its own (LC_ALL=C). With
# any other line in it, such as a refused key after a first address that didn't answer, it isn't that.
unreachable() {
  local line seen=""
  while IFS= read -r line; do
    case "${line%$'\r'}" in
      'ssh: Could not resolve hostname '*': '*) seen=yes ;;
      'ssh: connect to host '*' port '*': '*)
        case "${line##*: }" in
          'No route to host'*|'Connection refused'*|'Connection timed out'*|'Network is unreachable'*|'Network is down'*|'Host is down'*) seen=yes ;;
          *) return 1 ;;
        esac ;;
      'Connection timed out during banner exchange') seen=yes ;;
      ''|'Connection to '*' port '*' timed out'|'scp: Connection closed'|'lost connection') ;;
      *) return 1 ;;
    esac
  done <<<"$1"
  [ -n "$seen" ]
}

# For `stix setup`: what this machine is and reports to, by its file alone, and how many lines give a
# role when that is more than one.
say_settings() {
  STIX_ROLE="" STIX_HUB_HOST="" STIX_HUB_USER="" ASKED=yes
  load_config
  printf 'role=%s\nhub=%s\n' "$STIX_ROLE" "$STIX_HUB_HOST"
  [ "$ROLES" -lt 2 ] || printf 'roles=%s\n' "$ROLES"
}

# A desktop that doesn't reach its hub says nothing to anyone. After a day without a report delivered,
# and after each day more, the journal gets a line. `delivered` in STATE_DIR has "SINCE FROM BOOT UPTIME":
# when a report was last delivered, or before the first one when this began, and the moment from which the
# day counts. Within one boot it counts by the uptime, which goes on while the machine sleeps and
# which no clock moves. After another boot there is only the clock. It can be wrong then, until it is set
# by the network; so the first run after a boot tells nothing, it only goes on counting by the uptime. When
# the clock has moved against the uptime since, or a time noted here is still to come, the times say
# nothing, and it all begins anew.
# write_delivered SINCE [UPTIME]
write_delivered() {
  local boot tmp
  boot=$(boot_id)
  tmp=$(mktemp "$STATE_DIR/out.XXXXXX" 2>/dev/null) || return 1
  { printf '%s %s %s %s\n' "$1" "$(($(date +%s) - NOW + ${2:-$NOW}))" "${boot:--}" "${2:-$NOW}" > "$tmp" \
    && mv -fT "$tmp" "$STATE_DIR/delivered"; } 2>/dev/null || { rm -f "$tmp"; return 1; }
}

# note_delivered: a report was delivered.
note_delivered() {
  [ "$STIX_ROLE" = desktop ] || return 0
  uptime_now
  write_delivered "$(date +%s)" || true
}

# note_undelivered: none was. Where that can't be kept nothing is told, or it would be in every run.
note_undelivered() {
  local file="$STATE_DIR/delivered" line="" since=0 from=0 boot="" up=0 now passed moved=0
  [ "$STIX_ROLE" = desktop ] || return 0
  uptime_now
  now=$(date +%s)
  if [ -f "$file" ] && [ ! -L "$file" ]; then { IFS= read -r -n 200 line < "$file" || true; } 2>/dev/null; fi
  if [[ "$line" =~ ^[0-9]{1,12}\ [0-9]{1,12}\ [0-9a-f-]+\ -?[0-9]{1,12}$ ]]; then read -r since from boot up <<<"$line"; fi
  since=$((10#$since)) from=$((10#$from)) passed=$((now - from))
  if [ "$boot" = "$(boot_id)" ]; then
    case "$up" in -*) up=$((-10#${up#-})) ;; *) up=$((10#$up)) ;; esac
    moved=$((passed - (NOW - up))) passed=$((NOW - up))
  fi
  if [ -z "$boot" ] || [ "$since" -gt "$now" ] || [ "$passed" -lt 0 ] || [ "${moved#-}" -gt "$CLOCK_MOVED" ]; then
    write_delivered "$now" || true
  elif [ "$boot" != "$(boot_id)" ]; then write_delivered "$since" "$((NOW - passed))" || true
  elif [ "$passed" -ge 86400 ] && write_delivered "$since"; then
    timeout -k 1 5 systemd-cat -t stix -p warning printf '%s\n' \
      "no report delivered to the hub since $(date -d "@$since" '+%Y-%m-%d %H:%M')" > /dev/null 2>&1 < /dev/null || true
  fi
}

# Whether a server or a desktop knows where to report to. `--settings` leaves this out: setup writes the
# hub's address anew.
check_hub() {
  case "$STIX_HUB_HOST" in
    '') refuse "no STIX_HUB_HOST in $CONFIG_FILE; it must be the hub's address" ;;
    -*|*[!A-Za-z0-9.:-]*) refuse "bad STIX_HUB_HOST '$(one_line "${STIX_HUB_HOST:0:80}")' in $CONFIG_FILE; it must be the hub's address" ;;
  esac
  case "$STIX_HUB_USER" in
    ''|*[!a-z0-9_-]*) refuse "bad STIX_HUB_USER '$(one_line "${STIX_HUB_USER:0:80}")' in $CONFIG_FILE; it must be an account on the hub, or take the line out" ;;
  esac
}

deliver_node() {
  local file="$1" host="$2" err rc target
  case "$STIX_HUB_HOST" in *:*) target="[$STIX_HUB_HOST]" ;; *) target="$STIX_HUB_HOST" ;; esac
  [ -r "$NODE_KEY" ] || die "missing node key $NODE_KEY (run: sudo stix setup $STIX_ROLE)"
  chmod 640 "$file"
  # scp's and ssh's messages are folded into our single error line (one stderr line per failure);
  # no -q, which would hide ssh's reason ("Connection timed out", "Host key verification failed").
  err=$(timeout 60 scp -i "$NODE_KEY" \
      -o BatchMode=yes -o ConnectTimeout=10 \
      -o StrictHostKeyChecking=yes -o UserKnownHostsFile="\"$KNOWN_HOSTS\"" \
      -o GlobalKnownHostsFile=/dev/null -o IdentitiesOnly=yes \
      "$file" "${STIX_HUB_USER}@${target}:${REMOTE_DIR}/${host}.vitals" 2>&1 >/dev/null) && { note_delivered; return 0; }
  rc=$?
  note_undelivered
  # A desktop is away from its hub now and then: the next run tries again. Whoever runs this by hand is
  # told, and `stix setup` by the exit status.
  if [ "$STIX_ROLE" = desktop ] && [ "$rc" -eq 255 ] && unreachable "$err"; then
    [ ! -t 2 ] || echo "collect_vitals: the hub can't be reached: $(one_line "$err")" >&2
    exit "$NOT_REACHED"
  fi
  [ "$rc" -eq 124 ] && err="timed out after 60 s"
  die "scp to ${STIX_HUB_USER}@${STIX_HUB_HOST} failed: $(one_line "${err:-exit $rc}")"
}

deliver_hub() {
  local file="$1" host="$2" tmp
  # The temp file goes in the folder above, which only root can write (the chroot,
  # /var/server-status). In $HUB_DIR the vitals account could swap it for a symlink
  # between install's chown and chmod, and root would chmod the link's target.
  # The rename into $HUB_DIR replaces a link, never follows one.
  tmp="${HUB_DIR%/*}/.${host}.tmp"
  [ ! -d "$HUB_DIR/$host.vitals" ] || [ -L "$HUB_DIR/$host.vitals" ] || die "$HUB_DIR/$host.vitals is a folder, not a file; remove it"
  if is_root; then
    install -o vitals -g vitals -m 640 "$file" "$tmp" 2>/dev/null \
      || die "can't write $tmp: $(write_reason "${tmp%/*}")"
  else
    # Test runs as a normal user (see docs/test-bot.md): no owner change.
    install -m 640 "$file" "$tmp" 2>/dev/null || die "can't write $tmp: $(write_reason "${tmp%/*}")"
  fi
  # -T: never into a folder of that name, where the report would be lost.
  mv -fT "$tmp" "$HUB_DIR/${host}.vitals" || die "cannot move $tmp into $HUB_DIR"
}

# --- main ----------------------------------------------------------------------

main() {
  local host ts load1 nproc load_pct mem_used_pct root_pct home_pct
  local uptime_h ips hung failed bans login current history_old history_count ring said card

  load_config
  case "$STIX_ROLE" in
    '')
      # Not set up: nothing to do. But with a node key there were settings. Without the file they were
      # removed (apt purge, then install again) and setup makes them anew. With it setup refuses, and
      # this says what setup says (src/setup/node.rs).
      [ -e "$NODE_KEY" ] || exit 0
      if [ -e "$CONFIG_FILE" ] || [ -L "$CONFIG_FILE" ]; then
        refuse "$CONFIG_FILE names no role, but this machine has $NODE_KEY, the key of a server or a desktop; look at the file and put its STIX_ROLE= line right, or move the file away and run setup again"
      fi
      refuse "no $CONFIG_FILE, but $NODE_KEY exists: run 'sudo stix setup node --hub ADDR' again (or setup desktop)" ;;
    hub) ;;
    *) check_hub ;;
  esac

  exec 9>"$LOCK_FILE"
  flock -n 9 || exit 0

  mkdir -p "$STATE_DIR" 2>/dev/null || die "can't make $STATE_DIR: $(write_reason "${STATE_DIR%/*}")"
  said=$(LC_ALL=C chmod 700 "$STATE_DIR" 2>&1) || die "can't write in $STATE_DIR: ${said##*: }"
  # Left by a run that was killed; the lock says that none is busy now.
  # A folder with such a name is no reason to stop.
  # The settings are good, so what `refuse` told of them is over.
  rm -f "$STATE_DIR"/out.?????? "$STATE_DIR/settings" 2>/dev/null || true
  HUNG_FILE=$(mktemp "$STATE_DIR/out.XXXXXX" 2>/dev/null) || HUNG_FILE=""
  answered_before

  host="${STIX_HOSTNAME:-$(hostname -s)}"
  case "$host" in ''|*[!A-Za-z0-9._-]*|.*) die "unusable hostname '$host'" ;; esac

  ts=$(date -u +%Y-%m-%dT%H:%M:%SZ)
  load1=$(awk '{ print $1; exit }' /proc/loadavg)
  nproc=$(nproc)
  load_pct=$(awk -v l="$load1" -v n="$nproc" 'BEGIN { printf "%.0f", (l / n) * 100 }')
  mem_used_pct=$(mem_used_pct)
  root_pct=$(probe_root_pct)
  home_pct=$(probe_home_pct)
  uptime_now
  uptime_h=unknown
  [ -z "$UPTIME_LAST" ] || uptime_h="$((NOW / 86400))d $(((NOW % 86400) / 3600))h"
  ips=$(probe_ips)
  FAILED=$(probe_failed_units)
  [ "$STIX_ROLE" != desktop ] || split_failed "$FAILED"

  current=$(
    kv timestamp "$ts"
    kv load "$load1"
    kv load_pct "$load_pct"
    kv mem_used_pct "$mem_used_pct"
    kv root_pct "$root_pct"
    [ -z "$home_pct" ] || kv home_pct "$home_pct"
    kv zfs "$(probe_zfs)"
    kv failed_units "$FAILED"
    kv failed_logins "$(probe_failed_logins)"
    kv gpu_util "$(probe_gpu)"
    smart_lines "$(probe_smart)"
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
    login=$(probe_last_login)
    kv last_login "${login% ssh}"
    [ "$login" = "${login% ssh}" ] || kv last_login_via ssh
    kv sudo_recent "$(probe_sudo)"
    kv last_upgrade "$(probe_last_upgrade)"
    kv updates_available "$(probe_updates)"
    bans=$(probe_fail2ban)
    kv fail2ban "$bans"
    # After the last probe, so none is missed.
    hung=$(probes_hung)
    [ -z "$hung" ] || kv probes_hung "$hung"
    [ -z "$FAILED_IGNORED" ] || kv failed_units_ignored "$FAILED_IGNORED"
    case "$current" in
      *$'\ngpu_util=not_present\n'*) card=$(probe_gpu_card); [ -z "$card" ] || kv gpu_card "$card" ;;
    esac
    probe_apps
    # Not when nothing could be noted, or `none` would be made up.
    failed=""
    if [ -e "$HUNG_FILE" ]; then failed=$(probes_failed); kv probes_failed "${failed:-none}"; fi
    # Whatever goes wrong in there, the report is worth more.
    if [ "$STIX_ROLE" = hub ]; then probe_web "" "$ips" || true; else probe_web "$STIX_HUB_HOST" "$ips" || true; fi
    kv history_count "$history_count"
    [ -z "$history_old" ] || printf '%s\n' "$history_old"
    kv end 1
  } > "$OUT_FILE" 2>/dev/null

  # This sample becomes history_1 for the next run, whatever happens to delivery.
  current+=$'\n'$(kv fail2ban "$bans")
  # With `none` in it a sample tells that what is unknown there had nothing to check.
  if [ -e "$HUNG_FILE" ]; then failed=$(judged_failed "$failed"); current+=$'\n'$(kv probes_failed "${failed:-none}"); fi
  ring=$(printf '%s\n' "$current" | sed 's/^/history_1_/'; printf '%s\n' "$history_old" | shift_history)
  WRITING="$STATE_DIR/history"
  rm -f "$STATE_DIR/history.tmp" 2>/dev/null || true
  printf '%s\n' "$ring" 2>/dev/null > "$STATE_DIR/history.tmp"
  mv -f "$STATE_DIR/history.tmp" "$STATE_DIR/history"
  WRITING=""

  if [ "$STIX_ROLE" = hub ]; then deliver_hub "$OUT_FILE" "$host"
  else deliver_node "$OUT_FILE" "$host"
  fi
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  case "${1:-}" in
    --check-web-list) check_list web_list web_list_faults "$WEB_LIST" ;;
    --check-ignored-units) check_list unit_list unit_list_faults "$UNIT_LIST" ;;
    --settings) say_settings ;;
    --forget-drives) forget_drives ;;
    *) main "$@" ;;
  esac
fi
