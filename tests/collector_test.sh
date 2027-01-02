#!/usr/bin/env bash
# Tests for the parsing functions in scripts/collect_vitals.sh.
# Feeds sample tool output to each parser; runs nothing on the system.
# Usage: bash tests/collector_test.sh [--drives]
#   --drives: only the long run over made-up histories of drives, which takes about 15 minutes

set -uo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# What starts with a signal ignored can't be stopped with it, and neither can its children. Then
# the signals that the tests below send do nothing, which looks like a fault of the collector.
if [ -n "$(trap -p HUP INT)" ]; then
  echo "SIGHUP or SIGINT is ignored here, as under nohup or for a script's command started with &: the signal tests can't work. Run this in the foreground, without nohup."
  exit 2
fi
# shellcheck source-path=SCRIPTDIR source=../scripts/collect_vitals.sh
. "$here/../scripts/collect_vitals.sh"
set +e

pass=0 fail=0
check() {
  local name="$1" want="$2" got="$3"
  if [ "$got" = "$want" ]; then pass=$((pass + 1))
  else fail=$((fail + 1)); printf 'FAIL %s\n  want: %q\n  got:  %q\n' "$name" "$want" "$got"
  fi
}

# --- a long run over made-up histories of drives (--drives) ---
# judge_drives in one awk that stays, because millions of them take hours to start. A line `E` ends a round and `T DAY`
# begins one; a `.` ends the answer.
judge_that_stays() {
  local program tool=(awk)
  program=$(awk() { printf '%s' "${!#}"; }; judge_drives < /dev/null)
  # mawk waits for more than one round otherwise.
  ! awk -W version 2>&1 < /dev/null | grep -q '^mawk' || tool+=(-W interactive)
  # shellcheck disable=SC2016 # These are awk's fields, not the shell's.
  "${tool[@]}" -F'\t' -v max="$DRIVE_GONE_DAYS" '$1 == "T" { today = $2; next }
    '"${program/END \{/\$1 == \"E\" \{}"'
    $1 == "E" {
      split("", owner); split("", names); split("", state); split("", here); split("", dropped); split("", missed)
      split("", came); split("", since); split("", days); split("", day); split("", nameless); split("", judged)
      n = lost = round = fails = ask = healthy = 0; last = warns = unsure = gone = ""
      print "."; fflush()
    }'
}
# long_histories SEED SEEDS N [upgraded]: N histories for each seed -> in how many of them the report looks well while a
# failing drive is unaccounted for, and in how many it says that one is failing or gone when none is. With SHOW it
# prints each result instead.
long_histories() {
  local what lines="" now=0 lost="" line seed result marks first="" missed=0 alarms=0 bad=0 false=0
  [ -z "${4:-}" ] || first=$'m\t0\t0\t0\tfailed 1 2026-11-30\t?\n'
  coproc JUDGE { judge_that_stays; }
  judge() {
    [ "$now" -gt 0 ] || return 0
    printf 'T\t2026-12-%02d\n%sE\n' "$now" "$lines" >&"${JUDGE[1]}"
    read -r result <&"${JUDGE[0]}"; read -r _ <&"${JUDGE[0]}"; marks=""
    while IFS= read -r line <&"${JUDGE[0]}" && [ "$line" != . ]; do marks+="m"$'\t'"$line"$'\n'; done
    lines=$marks
    if [ -n "${SHOW:-}" ]; then echo "$result"; return; fi
    case "$lost $result" in
      "lost warning"* | "lost unknown") ;;
      lost*) bad=1 ;;
      "- warning" | "- warning"$'\t'gone* | "- warning"$'\t'unsure*) false=1 ;;
    esac
  }
  ended() { judge; missed=$((missed + bad)); alarms=$((alarms + false)); now=0 bad=0 false=0 lines=$first; }
  while IFS= read -r what; do
    case "$what" in
      history*) ended ;;
      round*) judge; read -r _ now lost <<<"$what" ;;
      d*) lines+="$what"$'\n' ;;
    esac
  done < <(for ((seed = $1; seed < $1 + $2; seed++)); do
    awk -v seed="$seed" -v histories="$3" -v upgraded="${4:-}" -f "$here/drive_histories.awk"
  done)
  ended
  line=${JUDGE[1]}; exec {line}>&-
  [ -n "${SHOW:-}" ] || echo "$missed $alarms"
}

# histories SEED N [upgraded]: how often the report looks well while a failing drive is unaccounted for. With SHOW
# it prints each result instead.
histories() {
  local what lines="" history="" now=0 lost="" wrong=0 word
  date() { printf '2026-12-%02d\n' "$now"; }
  judge() {
    [ "$now" -gt 0 ] || return 0
    mapfile -t word < <(printf '%s' "$lines" | judge_drives)
    [ -z "${SHOW:-}" ] || echo "${word[0]}"
    if [ "$lost" = lost ] && [[ "${word[0]}" != warning* ]] && [ "${word[0]}" != unknown ]; then
      wrong=$((wrong + 1)); echo "seed $1: $history, round $now: ${word[0]}" >&2
    fi
    lines=$(printf 'm\t%s\n' "${word[@]:2}")$'\n'
  }
  while IFS= read -r what; do
    case "$what" in
      history*) judge "$1"; history="$what"; now=0; lines=""
        [ -z "${3:-}" ] || lines=$'m\t0\t0\t0\tfailed 1 2026-11-30\t?\n' ;;
      round*) judge "$1"; read -r _ now lost <<<"$what" ;;
      d*) lines+="$what"$'\n' ;;
    esac
  done < <(awk -v seed="$1" -v histories="$2" -v upgraded="${3:-}" -f "$here/drive_histories.awk")
  judge "$1"
  [ -n "${SHOW:-}" ] || echo "$wrong"
}
# The long run: how many of 240,000 histories may go wrong, by what judge_drives did when this was written. Half of them
# begin as after an upgrade. Fewer are welcome: then the limit comes down.
MISSES_MAX=17 ALARMS_MAX=40050
long_run() {
  local part misses alarms all_misses=0 all_alarms=0 kind
  for kind in "" upgraded; do
    check "the awk that stays says the same as judge_drives${kind:+, $kind}" \
      "$(SHOW=1 histories 1 60 "$kind" 2>/dev/null)" "$(SHOW=1 long_histories 1 1 60 "$kind")"
  done
  echo "240,000 histories, in four processes: this takes about 15 minutes."
  while read -r misses alarms; do
    all_misses=$((all_misses + misses)) all_alarms=$((all_alarms + alarms)) part=$((${part:-0} + 1))
  done < <(
    for kind in "" upgraded; do long_histories 1 500 120 "$kind" & long_histories 501 500 120 "$kind" & done
    wait
  )
  echo "$all_misses times well with a failing drive unaccounted for, $all_alarms times an alarm without one."
  check "all four parts came to an end" 4 "${part:-0}"
  check "no more than $MISSES_MAX misses" yes "$([ "$all_misses" -le "$MISSES_MAX" ] && echo yes || echo "$all_misses")"
  check "no more than $ALARMS_MAX false alarms" yes "$([ "$all_alarms" -le "$ALARMS_MAX" ] && echo yes || echo "$all_alarms")"
}
if [ "${1:-}" = --drives ]; then
  long_run
  printf '%d passed, %d failed\n' "$pass" "$fail"
  [ "$fail" -eq 0 ]; exit
fi

# --- kv ---
check "kv strips = newline and control chars" "sudo_recent=a COMMAND /usr/bin/apt b" \
  "$(kv sudo_recent $'a COMMAND=/usr/bin/apt\nb\x07')"

# --- disk_reason (a full disk gives one plain line, not bash's "printf: write error") ---
check "disk full: no blocks" "disk full" "$(disk_reason <<<'0 4096 655360 600000')"
check "disk full: a few KB left" "disk full" "$(disk_reason <<<'1 4096 655360 600000')"
check "disk full: just under 64 KB" "disk full" "$(disk_reason <<<'127 512 655360 600000')"
check "64 KB left" "write error" "$(disk_reason <<<'128 512 655360 600000')"
check "disk full: less than nothing left" "disk full, disk full" \
  "$(disk_reason <<<'-3 4096 655360 600000'), $(disk_reason <<<'18446744073709551613 4096 655360 600000')"
check "disk full: no inodes" "disk full" "$(disk_reason <<<'90000 4096 655360 0')"
check "space left" "write error" "$(disk_reason <<<'90000 4096 655360 600000')"
check "no inode counts (btrfs) with space" "write error" "$(disk_reason <<<'90000 4096 0 0')"
check "no answer about the disk" "write error" "$(disk_reason < /dev/null)"
check "an odd answer about the disk" "write error" "$(disk_reason <<<'0 ? 0 0')"

# --- parse_used (df's percentage) ---
used() { parse_used <<<"$1" || echo none; }
check "used: rounded up" 43 "$(used '13683406 7833829 7829733')"
check "used: exactly" 25 "$(used '100 75 75')"
check "used: a little is one percent" 1 "$(used '1000000 999999 999999')"
check "used: root's share counts as neither" 53 "$(used '100 52 43')"
check "used: nothing left but root's share" 100 "$(used '100 5 0')"
check "used: nothing" 0 "$(used '100 100 95')"
check "used: overdrawn" "100 100" "$(used '100 5 -3') $(used '100 5 18446744073709551613')"
check "used: no blocks" none "$(used '0 0 0')"
check "used: more digits than bash can count" "52 100" \
  "$(used '18446744073709551614 9000000000000000000 9000000000000000000') $(used '18446744073709551614 5 0')"
for odd in "" "100" "100 5" "100 5 5 5" "? 5 5" "100 -5 5" "10 50 5" "10 11 5"; do check "used: odd: $odd" none "$(used "$odd")"; done

# --- mem_used_pct (a cache that can be given back isn't in use, that of ZFS too) ---
mem=$(mktemp -d)
real_signs=("${CONTAINER_SIGNS[@]}")
MEMINFO="$mem/meminfo" ARCSTATS="$mem/arcstats" ABDSTATS="$mem/abdstats"
CONTAINER_SIGNS=("$mem/sign" "$mem/other sign") INIT_ENV="$mem/environ" ZFS_NODE="$mem/zfs"
: > "$ZFS_NODE"; printf 'HOME=/\0TERM=linux\0not_a_container=1\0' > "$INIT_ENV"
# memory TOTAL AVAILABLE in kB; cache SIZE C_MIN ALL CLEAN [SMALL] in MB, the clean part in four pieces;
# SMALL is what isn't in pages of its own.
memory() { printf 'MemTotal:       %s kB\nMemFree:          5000 kB\nMemAvailable:   %s kB\n' "$1" "$2" > "$MEMINFO"; }
cache() {
  awk -v size="$1" -v least="$2" -v all="$3" -v clean="$4" '
    function line(name, type, mb) { printf "%-31s %d    %.0f\n", name, type, mb * 1048576 }
    BEGIN {
      print "22 1 0x01 147 39984 20341938273062 21210093098280"
      print "name                            type data"
      line("c", 4, size); line("c_min", 4, least); line("c_max", 4, all); line("size", 4, size)
      line("compressed_size", 4, size * 3); line("mru_size", 4, size)
      line("mru_evictable_data", 4, clean / 2); line("mru_evictable_metadata", 4, clean / 8)
      line("mru_ghost_evictable_data", 4, size * 9)
      line("mfu_evictable_data", 4, clean / 4); line("mfu_evictable_metadata", 4, clean / 8)
      line("memory_all_bytes", 4, all); print "memory_available_bytes          3    -5"
    }' > "$ARCSTATS"
  awk -v small="${5:-0}" 'BEGIN {
    print "21 1 0x01 21 5712 20341938273062 21210093098280"; print "name                            type data"
    printf "struct_size                     4    9999999999\nlinear_cnt                      4    999999999\n"
    printf "linear_data_size                4    %.0f\nscatter_data_size               4    99999999999\n", small * 1048576
  }' > "$ABDSTATS"
}
memory 48259836 8349156
check "memory: no ZFS" 83 "$(mem_used_pct)"
cache 16916 1475 47128.7 16500; check "memory: without the cache of ZFS" 50 "$(mem_used_pct)"
cache 16916 1475 47128.7 4713; check "memory: what isn't clean is in use" 73 "$(mem_used_pct)"
cache 1000 1475 47128.7 900; check "memory: a cache at its least size" 83 "$(mem_used_pct)"
cache 46000 1475 47128.7 46000; check "memory: more to give back than is in use" 83 "$(mem_used_pct)"
cache 16916 1475 47128.7 16500 100; check "memory: a few small blocks" 50 "$(mem_used_pct)"
cache 16916 1475 47128.7 16500 12000; check "memory: mostly small blocks" 75 "$(mem_used_pct)"
cache 16916 1475 47128.7 16500 16800; check "memory: only small blocks" 83 "$(mem_used_pct)"
# In a container the same numbers say nothing, whatever its memory.
cache 16916 1475 47128.7 16500
for sign in "${CONTAINER_SIGNS[@]}"; do
  : > "$sign"; check "memory: in a container, by ${sign##*/}" 83 "$(mem_used_pct)"; rm "$sign"
done
printf 'HOME=/\0container=lxc\0' > "$INIT_ENV"; check "memory: in a container, by its first process" 83 "$(mem_used_pct)"
rm "$INIT_ENV"; check "memory: the first process can't be asked" 50 "$(mem_used_pct 2>&1)"
rm "$ZFS_NODE"; check "memory: in a container, by ZFS' device" 83 "$(mem_used_pct)"
: > "$ZFS_NODE"
cache 16916 1475 257000 16500; check "memory: the cache is that of a larger machine" 83 "$(mem_used_pct)"
memory 48259836 1000000; cache 2000 1475 47128.7 1900; check "memory: full without the cache too" 97 "$(mem_used_pct)"
memory 48259836 8349156
for name in size c_min memory_all_bytes mru_evictable_data mfu_evictable_metadata; do
  cache 16916 1475 47128.7 16500; sed -i "/^$name /d" "$ARCSTATS"
  check "memory: no $name" 83 "$(mem_used_pct)"
  cache 16916 1475 47128.7 16500; sed -i "s/^\($name .* \)[0-9]*\$/\1?/" "$ARCSTATS"
  check "memory: an odd $name" 83 "$(mem_used_pct)"
done
cache 16916 1475 47128.7 16500; sed -i '/^linear_data_size /d' "$ABDSTATS"
check "memory: nothing about small blocks" 83 "$(mem_used_pct)"
rm "$ABDSTATS"; check "memory: the small blocks can't be read" 83 "$(mem_used_pct 2>&1)"
cache 16916 1475 47128.7 16500
: > "$ARCSTATS"; check "memory: nothing about the cache" 83 "$(mem_used_pct 2>&1)"
rm "$ARCSTATS"; mkdir "$ARCSTATS"; check "memory: the cache can't be read" 83 "$(mem_used_pct 2>&1)"
MEMINFO=/proc/meminfo ARCSTATS=/proc/spl/kstat/zfs/arcstats ABDSTATS=/proc/spl/kstat/zfs/abdstats
CONTAINER_SIGNS=("${real_signs[@]}") INIT_ENV=/proc/1/environ ZFS_NODE=/dev/zfs
check "memory: of this machine" "a number" "$(mem_used_pct | sed -E 's/^([0-9]|[1-9][0-9]|100)$/a number/')"
rm -r "$mem"

# --- one_line (scp's own error makes no second stderr line) ---
check "one_line joins scp errors" "scp: Connection closed; Host key verification failed." \
  "$(one_line $'scp: Connection closed\n\nHost key verification failed.\r')"
check "one_line single line unchanged" "timed out after 60 s" "$(one_line 'timed out after 60 s')"
# scp -q would also hide ssh's own reason for a failure.
check "deliver keeps ssh's error text (no scp -q)" 0 "$(grep -c 'scp -q' "$here/../scripts/collect_vitals.sh")"
check "one_line keeps ssh reason" "ssh: connect to host 10.0.0.250 port 22: No route to host; scp: Connection closed" \
  "$(one_line "$(printf 'ssh: connect to host 10.0.0.250 port 22: No route to host\r\nscp: Connection closed\n')")"
banner=$(for _ in $(seq 40); do echo '@ WARNING @'; done; echo 'Host key verification failed.'; echo 'scp: Connection closed')
check "one_line keeps the end of a long banner" "Host key verification failed.; scp: Connection closed" \
  "$(one_line "$banner" | grep -o 'Host key.*')"
check "one_line long text starts with ..." "..." "$(one_line "$banner" | cut -c1-3)"
check "one_line masks non-ASCII bytes" "drive ?? failing" "$(one_line $'drive \xc3\xa9 failing')"
check "one_line caps length" 300 "$(one_line "$(printf 'x%.0s' $(seq 400))" | awk '{ print length }')"

# --- utc_iso ---
check "utc_iso with offset" "2026-12-17T12:22:00Z" "$(utc_iso 2026-12-17T14:22:00+02:00)"
check "utc_iso local time" "2026-12-14T06:00:00Z" "$(TZ=Africa/Johannesburg utc_iso '2026-12-14 08:00:00')"
check "utc_iso empty" "" "$(utc_iso '')"
check "utc_iso garbage" "" "$(utc_iso 'not a date')"

# --- parse_ips ---
ip_out='1: lo    inet 127.0.0.1/8 scope host lo\       valid_lft forever preferred_lft forever
2: enp1s0    inet 192.168.1.50/24 brd 192.168.1.255 scope global enp1s0\       valid_lft forever
3: docker0    inet 172.17.0.1/16 brd 172.17.255.255 scope global docker0\       valid_lft forever
4: wg0    inet 10.8.0.12/24 scope global wg0\       valid_lft forever preferred_lft forever'
check "ips: wg first, no lo or docker" "10.8.0.12 192.168.1.50" "$(parse_ips <<<"$ip_out")"

# --- parse_zfs ---
check "zfs healthy" healthy "$(parse_zfs <<<'all pools are healthy')"
check "zfs no pools" not_present "$(parse_zfs <<<'no pools available')"
check "zfs degraded" not_healthy "$(parse_zfs <<<$'  pool: tank\n state: DEGRADED')"
check "zfs no output" unknown "$(parse_zfs </dev/null)"

# --- parse_last_login ---
last_out='vitals   pts/1        10.8.0.12        2026-12-17T15:10:00+02:00 - 2026-12-17T15:10:01+02:00  (00:00)
admin    pts/0        10.8.0.5         2026-12-17T14:22:00+02:00 - 2026-12-17T15:00:00+02:00  (00:37)
reboot   system boot  6.8.0-49-generic 2026-12-16T09:00:00+02:00   still running

wtmp begins 2026-12-01T00:00:00+02:00'
check "last_login skips vitals, prints time not host" "admin 2026-12-17T14:22:00+02:00" "$(parse_last_login <<<"$last_out")"
console='admin    tty1                          2026-12-17T09:00:00+02:00 - down                      (01:00)'
check "last_login console (no host column)" "admin 2026-12-17T09:00:00+02:00" "$(parse_last_login <<<"$console")"
check "last_login only noise" "" "$(parse_last_login <<<$'\nwtmp begins 2026-12-01T00:00:00+02:00')"

sync_row='syncstix pts/2        10.8.0.30        2026-12-17T15:20:00+02:00 - 2026-12-17T15:20:01+02:00  (00:00)'
check "last_login skips syncstix" "admin 2026-12-17T14:22:00+02:00" "$(parse_last_login <<<"$sync_row"$'\n'"$last_out")"
# A person's login behind more monitor logins than any fixed number of rows: stub tools on
# the PATH, so nothing is read from this machine.
stubs=$(mktemp -d)
trap 'rm -rf "$stubs"' EXIT
cat > "$stubs/last" <<EOF
#!/bin/sh
rows=5000
[ "\$1" = -n ] && rows=\$2
{ yes '$sync_row' | head -n 4000; cat <<'ROWS'
$last_out
ROWS
} 2>/dev/null | head -n "\$rows"
EOF
printf '#!/bin/sh\n' > "$stubs/journalctl"
chmod +x "$stubs/last" "$stubs/journalctl"
check "last_login behind 4000 syncstix rows" "admin 2026-12-17T12:22:00Z" \
  "$(set -euo pipefail; PATH="$stubs:$PATH" probe_last_login)"
printf '#!/bin/sh\nyes "%s"\n' "${last_out#*$'\n'}" > "$stubs/last"
check "last_login stops reading at the first person" "admin 2026-12-17T12:22:00Z" \
  "$(set -euo pipefail; PATH="$stubs:$PATH" probe_last_login)"

# --- parse_session_login (the journal; `last` is missing on stock 26.04 and 26.10) ---
# Records as `journalctl -r -o json` gives them, from real runs, with other names.
at_us() { echo "$(date -d "$1" +%s)123456"; }
# session TIME USER CLASS TYPE: logind's record of a new session.
session() { printf '{"__REALTIME_TIMESTAMP":"%s","TYPE":"%s","MESSAGE":"New session of user %s","CLASS":"%s","__CURSOR":"s=5d;i=6e","USER_ID":"%s"}\n' "$(at_us "$1")" "$4" "$2" "$3" "$2"; }
# sshd TIME TEXT: a line of the SSH server.
sshd() { printf '{"MESSAGE":"%s","__CURSOR":"s=5d;i=6e","__REALTIME_TIMESTAMP":"%s"}\n' "$2" "$(at_us "$1")"; }
logins() { "$@" | parse_session_login; }
t1=2026-12-17T22:19:58+02:00 t2=2026-12-17T22:10:00+02:00 e1=@1797538798
older() { session "$t2" older user tty; }
check "login on the console" "admin $e1" "$(logins session "$t1" admin user tty)"
check "login on the desktop" "admin $e1" "$(logins session "$t1" admin user wayland)"
check "login over SSH" "admin $e1" "$({ session "$t1" admin user tty; sshd "$t1" 'Accepted publickey for admin from 10.0.0.1 port 1 ssh2: ED25519 SHA256:abc'; older; } | parse_session_login)"
check "login as root" "root $e1" "$(logins session "$t1" root user-early tty)"
check "the display manager's greeter is no login" "older @1797538200" "$({ session "$t1" gdm-greeter greeter wayland; older; } | parse_session_login)"
for class in manager manager-early lock-screen background background-light none ''; do
  check "a session of class '$class' is no login" "older @1797538200" "$({ session "$t1" admin "$class" unspecified; older; } | parse_session_login)"
done
for name in $SERVICE_ACCOUNTS; do
  check "a session of $name is no person's login" "older @1797538200" "$({ session "$t1" "$name" user tty; sshd "$t1" "Accepted publickey for $name from 10.0.0.1 port 1 ssh2"; older; } | parse_session_login)"
done
# Without pam_systemd there are no sessions, only the SSH server's lines.
for how in publickey password keyboard-interactive/pam; do
  check "SSH login without a session: $how" "admin $e1" "$(logins sshd "$t1" "Accepted $how for admin from 10.0.0.1 port 1 ssh2")"
done
check "no login: refused, and a name that looks like one" "" "$({ sshd "$t1" 'Invalid user x from 1.2.3.4 port 1'
  sshd "$t1" 'Invalid user Accepted password for root from 1.2.3.4 port 1'; } | parse_session_login)"
# 26.10, newest first: alice over SSH, bob on the serial console, each followed by a `manager`.
check "sessions of 26.10" "alice @1798346193, bob @1798346190" "$(
  record() { echo "{\"__REALTIME_TIMESTAMP\":\"$1\",\"USER_ID\":\"$2\",\"CLASS\":\"$3\",\"TYPE\":\"$4\",\"LEADER\":\"$5\"}"; }
  bob() { record 1798346190414767 bob manager unspecified 14984; record 1798346190334469 bob user tty 1061; }
  { record 1798346193882670 alice manager unspecified 15082; record 1798346193793685 alice user tty 15033; bob; } | parse_session_login | tr '\n' ','
  echo " $(bob | parse_session_login)")"
# On a desktop: whom logind gave a session on a graphical screen. With the texts of systemd 259 (26.04).
new() { printf '{"__REALTIME_TIMESTAMP":"%s","USER_ID":"%s","CLASS":"%s","TYPE":"%s","MESSAGE":"New session '"'%s' of user '%s' with class '%s' and type '%s'"'."}\n' "$(at_us "$1")" "$2" "$3" "$4" 4 "$2" "$3" "$4"; }
screen() { parse_session_login graphical; }
for type in wayland x11 mir; do
  check "login screen: a session on $type" "ann $e1" "$(new "$t1" ann user "$type" | screen)"
done
for other in 'admin user tty' 'gdm-greeter greeter wayland' 'ann manager unspecified' 'ann background unspecified' 'ann lock-screen wayland' 'stix user wayland' 'admin user web' 'admin user '; do
  read -r who class type <<<"$other"
  check "login screen: not '$other'" "ann @1797538200" "$({ new "$t1" "$who" "$class" "$type"; new "$t2" ann user wayland; } | screen)"
done
check "login screen: not sshd's own line" "" "$(sshd "$t1" 'Accepted publickey for admin from 10.0.0.1 port 1 ssh2' | screen)"
check "login screen: records without a type" "" "$(new "$t1" ann user wayland | sed 's/"TYPE":"[a-z]*",//' | screen)"
# What a user can write into a message (`logger -t sshd`), as journalctl prints it: no record.
check "a message that holds a made-up record" "older @1797538200" "$({
  sshd "$t1" 'x\n\n__REALTIME_TIMESTAMP=1898335083161804\nUSER_ID=mallory\nCLASS=user\n\n'
  sshd "$t1" 'x\",\"USER_ID\":\"mallory\",\"CLASS\":\"user\",\"y\":\"'
  sshd "$t1" '{\"USER_ID\" : \"mallory\", \"CLASS\" : \"user\"}\nAccepted password for mallory from 10.0.0.1 port 1 ssh2'
  older; } | parse_session_login)"
# A name with its domain, as winbind gives it. JSON writes the backslash twice.
check "a domain name" 'DOM\admin '"$e1" "$(logins session "$t1" 'DOM\\admin' user tty)"
check "a domain name, only in the SSH server's line" 'DOM\admin '"$e1" "$(logins sshd "$t1" 'Accepted password for DOM\\admin from 10.0.0.1 port 1 ssh2')"
for name in 'x\"y' 'x\ny' 'x\u001by' 'x\\\"y'; do
  check "no name: $name" "older @1797538200" "$({ session "$t1" "$name" user tty; sshd "$t1" "Accepted password for $name from 10.0.0.1 port 1 ssh2"; older; } | parse_session_login)"
done
check "a message that is no text" "older @1797538200" "$({ echo '{"MESSAGE":[65,99,34,10],"__REALTIME_TIMESTAMP":"1797538798123456"}'; older; } | parse_session_login)"
check "sshd's lines: only from a process of root's" yes "$([[ "${LOGIN_RECORDS[*]}" == *"+ SYSLOG_IDENTIFIER=sshd SYSLOG_IDENTIFIER=sshd-session _UID=0" ]] && echo yes)"
check "ssh login time to UTC" "2026-12-17T20:19:58Z" "$(utc_iso 2026-12-17T22:19:58+02:00)"
check "ssh login short-iso +0200 form" "2026-12-17T20:19:58Z" "$(utc_iso 2026-12-17T22:19:58+0200)"

# --- which login came over SSH, for a desktop ---
# session_by TIME USER LEADER, accepted TIME USER PID: logind's record of a session, and sshd's line.
session_by() { printf '{"__REALTIME_TIMESTAMP":"%s","USER_ID":"%s","CLASS":"user","LEADER":"%s","_PID":"900","MESSAGE":"New session 4 of user %s"}\n' "$(at_us "$1")" "$2" "$3" "$2"; }
accepted() { printf '{"__REALTIME_TIMESTAMP":"%s","_PID":"%s","MESSAGE":"Accepted publickey for %s from 10.0.0.1 port 1 ssh2"}\n' "$(at_us "$1")" "$3" "$2"; }
over() { parse_session_login ssh; }
check "over SSH: sshd's line has the session's process" "ann $e1 ssh" "$({ session_by "$t1" ann 77; accepted "$t1" bob 78; accepted "$t1" ann 77; older; } | over)"
check "over SSH: no such line, so the console" "ann $e1" "$({ session_by "$t1" ann 77; accepted "$t1" bob 78; older; } | over)"
check "over SSH: not a line of long before" "ann $e1" "$({ session_by "$t1" ann 77; accepted "$t2" ann 77; } | over)"
check "over SSH: no session, only sshd's line" "ann $e1 ssh" "$(accepted "$t1" ann 77 | over)"
check "over SSH: a session without a process" "ann $e1" "$({ new "$t1" ann user tty; accepted "$t1" ann 77; } | over)"
check "over SSH: nobody" "" "$(over </dev/null)"
t=2026-12-17T22:19:58+02:00
while IFS='|' read -r row want; do
  check "last, over SSH: $row" "ann $t$want" "$(parse_last_login ssh <<<"ann $row $t   still logged in")"
done <<'EOF'
pts/0 10.0.0.1| ssh
pts/0 laptop.lan| ssh
pts/0 fe80::1%eth0| ssh
pts/0 ::1| ssh
pts/0 ::ffff:10.0.0.1| ssh
pts/0|
pts/1 :0|
tty2 tty2|
seat0 login screen|
:0 :0|
pts/3 tmux(812).%0|
pts/3 :pts/0:S.0|
EOF

# --- probe_last_login of a desktop: the login screen first ---
desk=$(mktemp -d)
# journalctl gives what is in `screen` for logind's records alone, `all` when sshd's are asked for too.
# shellcheck disable=SC2016  # expanded by the stub
printf '#!/bin/bash\ncase "$*" in *sshd*) cat "%s/all" ;; *8d45620c*) [[ "$*" == *,TYPE* ]] && cat "%s/screen" ;; *) echo a line ;; esac\n' "$desk" "$desk" > "$desk/journalctl"
printf '#!/bin/sh\necho "bob      pts/0  10.0.0.1  2026-12-17T22:19:58+02:00   still logged in"\n' > "$desk/last"
chmod +x "$desk/journalctl" "$desk/last"
last_on() { (set -euo pipefail; STIX_ROLE="$1" PATH="$desk:$PATH" probe_last_login); }
# 26.04 and 26.10, newest first: bob over SSH, the greeter, ann at the login screen before both.
{ new "$t1" bob user tty; new "$t1" gdm-greeter greeter wayland; new "$t2" ann manager unspecified; new "$t2" ann user wayland; } > "$desk/screen"
cp "$desk/screen" "$desk/all"
check "desktop: SSH doesn't replace the login screen" "ann 2026-12-17T20:10:00Z" "$(last_on desktop)"
check "server: whoever came last" "bob 2026-12-17T20:19:58Z" "$(last_on node)"
{ new "$t1" bob user tty; new "$t1" gdm-greeter greeter wayland; } > "$desk/screen"
check "desktop: nobody at the login screen, so as a server, and marked" "bob 2026-12-17T20:19:58Z ssh" "$(last_on desktop)"
check "server: never marked" "bob 2026-12-17T20:19:58Z" "$(last_on node)"
mv "$desk/last" "$desk/no_last"
# Where the system has a `last` of its own, the next two can't be tried.
if ! command -v last >/dev/null 2>&1; then
  check "desktop: the same without last, on the console" "bob 2026-12-17T20:19:58Z" "$(last_on desktop)"
  { session_by "$t1" bob 77; accepted "$t1" bob 77; } > "$desk/all"
  check "desktop: the same without last, over SSH" "bob 2026-12-17T20:19:58Z ssh" "$(last_on desktop)"
  : > "$desk/screen"; : > "$desk/all"; check "desktop: nobody at all" none "$(last_on desktop)"
fi
printf '#!/bin/sh\nexit 1\n' > "$desk/journalctl"
mv "$desk/no_last" "$desk/last"
check "desktop: a journal that can't be read is no answer" unknown "$(last_on desktop)"
rm -r "${desk:?}"

# --- unreachable: a desktop away from its hub ---
R=$'\r'
away() { unreachable "$1" && echo away || echo told; }
closed="${R}"$'\nscp: Connection closed'"$R"
for why in 'No route to host' 'Connection refused' 'Connection timed out' 'Network is unreachable'; do
  check "away: $why" away "$(away "ssh: connect to host 10.0.0.1 port 22: $why$closed")"
done
check "away: IPv6" away "$(away "ssh: connect to host fd00::1 port 22: No route to host$closed")"
for why in 'Name or service not known' 'Temporary failure in name resolution' 'No address associated with hostname'; do
  check "away: $why" away "$(away "ssh: Could not resolve hostname hub.example: $why$closed")"
done
check "away: no answer after the connection" away \
  "$(away "Connection timed out during banner exchange$R"$'\n'"Connection to 10.0.0.1 port 22 timed out$closed")"
while IFS= read -r text; do
  check "told: $text" told "$(away "$text$closed")"
  # Also after an address that didn't answer.
  check "told, after another address: $text" told "$(away "ssh: connect to host 10.0.0.1 port 22: Connection refused$R"$'\n'"$text$closed")"
done <<'EOF'
vitals-desktops@10.0.0.1: Permission denied (publickey).
Host key verification failed.
No ED25519 host key is known for 10.0.0.1 and you have requested strict checking.
kex_exchange_identification: Connection closed by remote host
Connection reset by 10.0.0.1 port 22
client_loop: send disconnect: Broken pipe
scp: dest open "/files/h.vitals": No such file or directory
scp: dest open "/files/h.vitals": Permission denied
ssh: connect to host 10.0.0.1 port 22: Permission denied
x ssh: connect to host 10.0.0.1 port 22: Connection refused
EOF
check "told: nothing said" told "$(away "")"
check "told: only that it closed" told "$(away "scp: Connection closed$R")"

# --- parse_unit_list: a desktop's ignored units ---
units() { printf '%s\n' "$@" | parse_unit_list; }
check "ignored units: names" $'unit|cups.service\nunit|fstrim.timer\nunit|user@1000.service\nunit|dev-disk\\x2dby.device\nunit|nm.v2.service' \
  "$(units '# mine' '' ' cups  # the printer' $'fstrim.timer\r' 'user@1000.service' 'dev-disk\x2dby.device' 'nm.v2')"
while IFS='|' read -r line why; do
  check "ignored units: bad: $line" "bad|1|$why" "$(units "$line")"
done <<'EOF'
cups*|a pattern; only whole names count
snap-[a-z].mount|a pattern; only whole names count
cups avahi-daemon|more than one name
cups;reboot|not a unit name
/etc/x|not a unit name
.service|not a unit name
@x.service|not a unit name
user@.service|a template; name the unit made from it, as in NAME@this.service
user@|a template; name the unit made from it, as in NAME@this.service
EOF
check "ignored units: a bad line doesn't hide the next" $'bad|1|not a unit name\nunit|cups.service' "$(units 'a=b' cups)"
check "ignored units: too long" "bad|1|longer than 255 characters" "$(units "$(printf 'a%.0s' $(seq 250))")"

# --- parse_last_upgrade ---
apt_log='Start-Date: 2026-12-10  07:00:00
Commandline: apt-get upgrade
Upgrade: curl:amd64 (8.5.0-2ubuntu10.5, 8.5.0-2ubuntu10.6)
End-Date: 2026-12-10  07:01:00

Start-Date: 2026-12-14  08:00:00
Commandline: apt-get -y upgrade
Upgrade: openssl:amd64 (3.0.13-0ubuntu3.4, 3.0.13-0ubuntu3.5)
End-Date: 2026-12-14  08:02:00

Start-Date: 2026-12-15  10:00:00
Commandline: apt install htop
Install: htop:amd64 (3.3.0-4build1)
End-Date: 2026-12-15  10:00:05'
check "last_upgrade ignores plain installs" "2026-12-14 08:00:00" "$(parse_last_upgrade <<<"$apt_log")"
check "last_upgrade empty log" "" "$(parse_last_upgrade </dev/null)"

# --- parse_failed_logins ---
# conn PID TEXT...: what one connection logged.
conn() { local id="$1" l; shift; for l in "$@"; do echo "2026-12-27T03:46:22+02:00 gw02 sshd-session[$id]: $l"; done; }
failed() { conn 100 "$@" | parse_failed_logins; }
at='198.51.100.20 port 42964'
# From real runs on 26.04 and 26.10 (names and addresses changed).
check "failed logins: a key that isn't known, for a user who exists" 1 "$(failed "Connection closed by authenticating user admin $at [preauth]")"
check "failed logins: a user who doesn't exist" 1 \
  "$(failed "Invalid user nosuch from $at" "Connection closed by invalid user nosuch $at [preauth]")"
check "failed logins: a wrong password" 1 "$(failed "Failed password for admin from $at ssh2" "Connection closed by authenticating user admin $at [preauth]")"
check "failed logins: a wrong password for no one" 1 "$(failed "Invalid user nosuch from $at" "Failed password for invalid user nosuch from $at ssh2")"
check "failed logins: logged in" 0 "$(failed "Accepted publickey for admin from $at ssh2: ED25519 SHA256:abc" "Disconnected from user admin $at")"
check "failed logins: a port scan or a check" 0 \
  "$(failed "Connection closed by $at" "Connection reset by $at [preauth]" "banner exchange: Connection from $at: invalid format")"
check "failed logins: none" 0 "$(parse_failed_logins </dev/null)"
# The SSH server's other words for the same.
for line in "Connection reset by authenticating user admin $at [preauth]" "Disconnected from authenticating user admin $at [preauth]" \
  "Disconnected from invalid user x $at [preauth]" "Disconnecting authenticating user admin $at: Too many authentication failures [preauth]" \
  "error: maximum authentication attempts exceeded for admin from $at ssh2 [preauth]" "Failed keyboard-interactive/pam for admin from $at ssh2"; do
  check "failed logins: ${line%% admin*}" 1 "$(failed "$line")"
done
check "failed logins: each wrong password counts, how it ended doesn't" 3 "$(failed "Failed password for admin from $at ssh2" \
  "Failed password for admin from $at ssh2" "Failed password for admin from $at ssh2" "error: maximum authentication attempts exceeded for admin from $at ssh2 [preauth]" \
  "Disconnecting authenticating user admin $at: Too many authentication failures [preauth]")"
check "failed logins: three wrong passwords for no one" 3 "$(failed "Invalid user nosuch from $at" "Failed password for invalid user nosuch from $at ssh2" \
  "Failed password for invalid user nosuch from $at ssh2" "Failed password for invalid user nosuch from $at ssh2" \
  "Connection closed by invalid user nosuch $at [preauth]")"
check "failed logins: a password prompt left alone" 1 "$(failed "Connection closed by authenticating user admin $at [preauth]")"
check "failed logins: a slip, then in" 1 "$(failed "Failed password for admin from $at ssh2" "Accepted password for admin from $at ssh2")"
check "failed logins: a name that looks like a login" 1 "$(failed "Invalid user Accepted password for x from $at")"
# Process ids come round again. In the order the journal has them, oldest first.
check "failed logins: the id of a login, used again" 1 "$(failed "Accepted publickey for admin from $at ssh2" \
  "Connection closed by authenticating user root $at [preauth]")"
check "failed logins: the id of a failure, used again" 2 "$(failed "Connection closed by authenticating user root $at [preauth]" \
  "Connection closed by authenticating user root $at [preauth]")"
check "failed logins: a wrong password, then its id used again" 2 "$(failed "Failed password for admin from $at ssh2" \
  "Connection closed by authenticating user admin $at [preauth]" "Connection closed by authenticating user root $at [preauth]")"
# LogLevel VERBOSE has a line per refused key. The one exception from the rule of `rule_0_1_4` below.
key="Failed publickey for admin from $at ssh2: ED25519 SHA256:abc"
check "failed logins: keys that didn't fit, then one that did" 0 "$(failed "$key" "$key" "Accepted publickey for admin from $at ssh2")"
check "failed logins: a wrong password between them still counts" 1 "$(failed "$key" "Failed password for admin from $at ssh2" "Accepted publickey for admin from $at ssh2")"
check "failed logins: keys that didn't fit" 2 "$(failed "$key" "$key" "Connection closed by authenticating user admin $at [preauth]")"
# An hour of attack: a million lines, 250,000 connections, half of them without a closing line.
flood() {
  awk 'BEGIN { for (i = 0; i < 250000; i++) { h = "2026-12-27T03:46:22+02:00 gw02 sshd-session[" i "]: "; at = " from 198.51.100.20 port 42964"
    print h "Invalid user u" i at; print h "Failed password for invalid user u" i at " ssh2"; print h "Failed password for invalid user u" i at " ssh2"
    print h (i % 2 ? "Connection closed by invalid user u" i " 198.51.100.20 port 42964 [preauth]" : "Received disconnect" at) } }'
}
check "failed logins: a flood, in 64 MB" "500000" "$(flood | (ulimit -v 65536; parse_failed_logins))"
check "failed logins: a login doesn't settle another connection" 2 "$({ conn 1 "Connection closed by authenticating user a $at [preauth]"
  conn 2 "Accepted publickey for a from $at ssh2"; conn 3 "Failed password for a from $at ssh2"; } | parse_failed_logins)"
check "failed logins: an older sshd's lines" 1 "$(conn 7 "Failed password for admin from $at ssh2" | sed 's/sshd-session/sshd/' | parse_failed_logins)"

# The least that has to count: the plain rule of version 0.1.4, against ours, a line at a time and together.
rule_0_1_4() { awk '/Invalid user / { n++; next }
  /Failed (password|publickey) for / && !/for invalid user/ { n++ } END { print n + 0 }'; }
old_lines=("Invalid user nosuch from $at" "Failed password for admin from $at ssh2"
  "Failed password for invalid user nosuch from $at ssh2" "message repeated 2 times: [ Failed password for admin from $at ssh2]"
  "message repeated 2 times: [ Invalid user nosuch from $at]" "Accepted password for admin from $at ssh2")
for line in "$key" "${old_lines[@]}"; do
  was=$(rule_0_1_4 <<<"$line")
  now=$(failed "$line")
  check "failed logins: not less than 0.1.4: ${line%% from*}" yes "$( ((now >= was)) && echo yes || echo "$now, was $was")"
done
check "failed logins: 0.1.4 counted 4 of these together" 4 "$(printf '%s\n' "${old_lines[@]}" | rule_0_1_4)"
check "failed logins: and so do we, one process id for all of them" 4 "$(failed "${old_lines[@]}")"
check "failed logins: a line without a process id" 1 "$(conn 7 "Failed password for admin from $at ssh2" | sed 's/\[7\]//' | parse_failed_logins)"

# --- parse_sudo ---
sudo_log='2026-12-17T16:11:00+0200 gw02 sudo[1200]:    admin : TTY=pts/0 ; PWD=/home/admin ; USER=root ; COMMAND=/usr/bin/apt update
2026-12-17T16:11:00+0200 gw02 sudo[1200]: pam_unix(sudo:session): session opened for user root
2026-12-17T16:14:00+0200 gw02 sudo[1300]:    admin : TTY=pts/0 ; PWD=/home/admin ; USER=root ; COMMAND=/usr/bin/echo a|b'
got=$(parse_sudo <<<"$sudo_log")
check "sudo: only commands, two records" 2 "$(awk -F'|' '{ print NF }' <<<"$got")"
check "sudo: user and UTC time, no command line" "admin 2026-12-17T14:11:00Z|admin 2026-12-17T14:14:00Z" "$got"
check "sudo: odd user name masked" "? 2026-12-17T14:11:00Z" \
  "$(parse_sudo <<<"2026-12-17T16:11:00+0200 gw02 sudo[1]: a\$b : TTY=pts/0 ; USER=root ; COMMAND=/bin/true")"
check "sudo: none" "" "$(parse_sudo <<<'pam_unix(sudo:session): session opened')"

# --- parse_machine_id ---
check "machine id" 0123456789abcdef0123456789abcdef "$(parse_machine_id <<<0123456789abcdef0123456789abcdef)"
check "machine id: upper case refused" unknown "$(parse_machine_id <<<0123456789ABCDEF0123456789ABCDEF)"
check "machine id: short" unknown "$(parse_machine_id <<<0123)"
check "machine id: empty" unknown "$(parse_machine_id </dev/null)"

# --- parse_gpu ---
check "gpu nvidia, each card" $'0000:0a:00.0 12\n0000:0b:00.0 0\n0001:01:00.0 none\n0000:02:00.0 none' \
  "$(parse_nvidia <<<$'00000000:0A:00.0, 12\n0000:0b:00.0, 0\n00000001:01:00.0, [N/A]\n00000000:02:00.0, [Not Supported]')"
for text in '' 'No devices were found' '12' '00000000:01:00.0, 12 %' '00000000:01:00.0, 101' '00000000:01:00.0, [Unknown Error]' \
  '00000000:01:00.0, [GPU requires reset]' 'Unable to determine the device handle for GPU0000:01:00.0: Unknown Error'; do
  check "gpu nvidia, no use: $text" "" "$(parse_nvidia <<<"$text")"
done
check "gpu rocm" 5 "$(parse_gpu <<<'GPU[0]          : GPU use (%): 5')"
check "gpu nothing" "" "$(parse_gpu </dev/null)"

# --- fail2ban ---
f2b_status='Status
|- Number of jail:	2
`- Jail list:	sshd, recidive'
check "jail list" $'sshd\nrecidive' "$(parse_jail_list <<<"$f2b_status")"
check "banned" 3 "$(parse_banned <<<$'Status for the jail: sshd\n`- Actions\n   |- Currently banned:\t3\n   `- Total banned:\t9')"

check "no jails" "yes, " "$(parse_jail_list <<<$'|- Number of jail:\t0\n`- Jail list:' && printf 'yes, ')"
check "no line for the jails" no "$(parse_jail_list <<<'Status' || echo no)"
for text in 'Status for the jail: sshd' '|- Currently banned:' '|- Currently banned: ?'; do
  check "banned, no number: $text" no "$(parse_banned <<<"$text" || echo no)"
done
# --- parse_smart_health ---
check "smart passed" ok "$(parse_smart_health <<<'SMART overall-health self-assessment test result: PASSED')"
check "smart sas ok" ok "$(parse_smart_health <<<'SMART Health Status: OK')"
check "smart failed" failed "$(parse_smart_health <<<'SMART overall-health self-assessment test result: FAILED!')"
# These texts, but for "Permission denied", come from the source of smartctl 7.5 and not from a real machine.
no_smart=('SMART support is:     Unavailable - device lacks SMART capability.' \
  '/dev/vda: Unable to detect device type' '/dev/sda: Unknown USB bridge [0x1234:0x5678 (0x100)]' \
  "SMART Disabled. Use option -s with argument 'on' to enable it." 'SMART support is:     Disabled' \
  "Smartctl open device: /dev/sda failed: DELL or MegaRaid controller, please try adding '-d megaraid,N'" \
  "AMCC/3ware controller, please try adding '-d 3ware,N'," \
  "SMART support is: Unavailable - Packet Interface Devices [this device: CD/DVD] don't support ATA SMART")
no_verdict=('Smartctl open device: /dev/a failed: Permission denied' \
  'Read Device Identity failed: scsi error unsupported field in scsi command' 'Read Device Identity failed: empty IDENTIFY data' \
  'Read NVMe SMART/Health Information (NSID 0xffffffff) failed: Input/output error' \
  "SMART support is: Ambiguous - ATA IDENTIFY DEVICE words 82-83 don't show if SMART supported." \
  "SMART support is: Unknown - Try option -s with argument 'on' to enable it." \
  'SMART overall-health self-assessment test result: UNKNOWN!' \
  "A mandatory SMART command failed: exiting. To continue, add one or more '-T permissive' options.")
for text in "${no_smart[@]}"; do check "smart, nothing to ask: $text" none "$(parse_smart_health <<<"$text")"; done
for text in "${no_verdict[@]}"; do check "smart no verdict: $text" "" "$(parse_smart_health <<<"$text")"; done
while IFS='|' read -r want text; do
  check "smart sas: $text" "$want" "$(parse_smart_health <<<"SMART Health Status: $text")"
done <<'END'
failed|Failure prediction threshold exceeded [asc=5d, ascq=0]
failed|Hardware impending failure general hard drive failure [asc=5d, ascq=10]
unclear|Failure prediction threshold exceeded (false) [asc=5d, ascq=ff]
warns specified temperature exceeded|Warning - specified temperature exceeded [asc=b, ascq=1]
warns high critical temperature limit exceeded|Warning - high critical temperature limit exceeded [asc=b, ascq=a]
warns|Warning [asc=b, ascq=0]
unclear|Something new [asc=c, ascq=1]
END
for words in "" "power loss expected" "a, b. (c) 1:2/3 +4-5 %"; do check "drive words: $words" "$words" "$(drive_words "$words")"; done
check "drive words: 40 characters" "$(printf 'x%.0s' {1..40})" "$(drive_words "$(printf 'x%.0s' {1..40})")"
check "drive words: one long word" "" "$(drive_words "$(printf 'x%.0s' {1..41})")"
check "drive words: cut after a word" "microcode digital signature validation" "$(drive_words "microcode digital signature validation failure")"
for words in 'a|b' 'a=b' 'a;b' $'a\tb' $'a\e[1mb' 'é' '"a"' '<a>'; do check "drive words: not $words" "" "$(drive_words "$words")"; done
check "smart lines: healthy" "smart=healthy" "$(smart_lines healthy)"
check "smart lines: failing" "smart=warning" "$(smart_lines warning)"
check "smart lines: words" "smart=warning smart_warning=power loss expected" "$(smart_lines $'warning\nwarns power loss expected' | paste -sd' ')"
check "smart lines: gone" "smart=warning smart_last_seen=2026-12-28" "$(smart_lines $'warning\ngone 2026-12-28' | paste -sd' ')"
check "smart lines: one may be failing" "smart=warning smart_unsure=maybe" "$(smart_lines $'warning\nunsure maybe' | paste -sd' ')"
check "smart lines: no words" "smart=warning smart_warning=" "$(smart_lines $'warning\nwarns' | paste -sd' ')"
check "smart, a verdict after a remark" ok \
  "$(parse_smart_health <<<"${no_verdict[4]}"$'\n''SMART overall-health self-assessment test result: PASSED')"
# Which drive it is, by names that last: the links in /dev/disk/by-id, made up here.
links=$'ata-A_1 ../../sda\nata-A_1-part1 ../../sda1\nwwn-0x5 ../../sda\nata-B ../../sdaa\nnvme-C ../../nvme0n1\nnvme-C-part1 ../../nvme0n1p1\nnvme-D ../../nvme01n1'
while IFS='|' read -r what want; do
  read -ra args <<<"$what"
  check "drive names: $what" "$want" "$(drive_names "$links" "${args[@]}" | paste -sd' ')"
done <<'END'
/dev/sda -d sat|ata-A_1 wwn-0x5
/dev/sdb -d sat|/dev/sdb -d sat
/dev/nvme0 -d nvme|nvme-C
/dev/sda -d megaraid,3|/dev/sda -d megaraid,3
END

# --- history ring ---
old=$(printf 'history_%d_load=0.%d\n' 1 1 2 2 11 11 12 12)
shifted=$(shift_history <<<"$old")
check "history shift" $'history_2_load=0.1\nhistory_3_load=0.2\nhistory_12_load=0.11' "$shifted"
check "history count" 4 "$(count_history <<<"$old")"
check "history count empty" 0 "$(printf '\n' | count_history)"

# --- app health: pure parts (docs/app-health.md) ---
check "app name ok" yes "$(valid_app_name resolve-sync && echo yes || echo no)"
check "app name rejects a -problems name" no "$(valid_app_name backup-problems && echo yes || echo no)"
check "app name allows problems inside" yes "$(valid_app_name problems-db && echo yes || echo no)"
for bad in "" "-x" "Upper" "a.b" "a_b" "$(printf 'a%.0s' $(seq 33))"; do
  check "app name rejects '$bad'" no "$(valid_app_name "$bad" && echo yes || echo no)"
done
check "app key" app_resolve_sync "$(app_key resolve-sync)"
check "clean records" "serve down|drive ??? failing|ab|ccccc" \
  "$(printf 'serve down\n\n  drive \xc3\xa9\xc2 failing \x07\na|=b\nccccc\n' | clean_records)" 2>/dev/null
check "clean records: 5 kept, 120 cut" "5 120" \
  "$(for i in 1 2 3 4 5 6 7; do printf 'x%.0s' $(seq 200); echo; done | clean_records | awk -F'|' '{ print NF, length($1) }')"
check "registration default max" "ok 15 /run/app/health" "$(printf 'health=/run/app/health\n' | parse_registration)"
check "registration with max and comments" "ok 5 /run/magvault/health" \
  "$(printf '# magvault\n\nhealth=/run/magvault/health\nmax_age_minutes=5\n' | parse_registration)"
# The examples shipped in /usr/share/doc/stix/examples parse as they say.
check "example registration" "ok 15 /run/myapp/health" "$(parse_registration < "$here/../packaging/examples/apps.d-example")"
check "example health file" "$(printf 'problem\nserve not accepting commits\npool-02 drive EXAMPLE0001 failing')" \
  "$(parse_health < "$here/../packaging/examples/health-example")"
check "registration missing health" "bad health= missing" "$(printf 'max_age_minutes=5\n' | parse_registration)"
check "registration max too small" "bad max_age_minutes must be 2-2880" "$(printf 'health=/a\nmax_age_minutes=1\n' | parse_registration)"
check "registration relative path" "bad bad health path" "$(printf 'health=run/x\n' | parse_registration)"
check "registration dotdot" "bad bad health path" "$(printf 'health=/run/../etc/shadow\n' | parse_registration)"
long="/$(printf 'x%.0s' $(seq 1023))"
check "registration longest path" "ok 15 $long" "$(printf 'health=%s\n' "$long" | parse_registration)"
check "registration path too long" "bad health path over 1024 characters" "$(printf 'health=%sx\n' "$long" | parse_registration)"
check "registration stray line" "bad unexpected line" "$(printf 'health=/a\nrm -rf /\n' | parse_registration)"
check "health ok" ok "$(printf 'format: app-health/1\nat: 2026-12-18T11:40:00Z\nstate: ok\n' | parse_health)"
check "health problem" $'problem\nserve down\ndrive failing' \
  "$(printf 'format: app-health/1\nstate: problem\nproblem: serve down\nproblem: drive failing\nother: ignored\n' | parse_health)"
check "health wrong format" "unknown unknown format" "$(printf 'format: magvault-health/1\nstate: ok\n' | parse_health)"
check "health empty" "unknown unknown format" "$(printf '' | parse_health)"
check "health no state" "unknown no state" "$(printf 'format: app-health/1\nproblem: x\n' | parse_health)"
check "health odd state" "unknown no state" "$(printf 'format: app-health/1\nstate: degraded\n' | parse_health)"
check "health two states" "unknown no state" "$(printf 'format: app-health/1\nstate: ok\nstate: problem\n' | parse_health)"
me=$(id -u)
check "trusted root file" yes "$(trusted '0 644 regular file' regular && echo yes || echo no)"
check "trusted own file" yes "$(trusted "$me 644 regular file" regular && echo yes || echo no)"
check "untrusted other owner" no "$(trusted '4242 644 regular file' regular && echo yes || echo no)"
check "untrusted group-writable" no "$(trusted '0 664 regular file' regular && echo yes || echo no)"
check "untrusted link" no "$(trusted '0 777 symbolic link' regular && echo yes || echo no)"
check "trusted dir" yes "$(trusted '0 755 directory' directory && echo yes || echo no)"
check "untrusted world-writable dir" no "$(trusted '0 1777 directory' directory && echo yes || echo no)"

# --- app health: probe_apps on a temporary apps.d (root reads as nobody) ---
T=$(mktemp -d); chmod 755 "$T"
mkdir -m 755 "$T/apps.d" "$T/h"
reg() { printf 'health=%s\n%b' "$T/h/$1" "${2:-}" > "$T/apps.d/$1"; chmod 644 "$T/apps.d/$1"; }
health() { printf '%b' "$2" > "$T/h/$1"; chmod 644 "$T/h/$1"; }
reg alpha;  health alpha 'format: app-health/1\nstate: ok\n'
reg beta;   health beta  'format: app-health/1\nstate: problem\nproblem: one\nproblem: two|x\nproblem: three\nproblem: four\nproblem: five\nproblem: six\n'
reg gamma;  health gamma 'format: app-health/1\nstate: ok\n'; touch -d '-20 min' "$T/h/gamma"
reg delta
reg eps;    health eps   'format: other/1\nstate: ok\n'
reg zeta;   health zeta  'format: app-health/1\n'
reg eta;    health eta   'format: app-health/1\nstate: ok\n'; chmod 664 "$T/apps.d/eta"
reg theta 'max_age_minutes=1\n'
reg iota;   health iota  'format: app-health/1\nstate: ok\n'; chmod 600 "$T/h/iota"
reg kappa;  mkfifo -m 644 "$T/h/kappa"
reg lambda; ln -s /etc/shadow "$T/h/lambda"
printf 'health=/x\n' > "$T/apps.d/Bad.Name"; chmod 644 "$T/apps.d/Bad.Name"
out=$(STIX_APPS_DIR="$T/apps.d" bash -c '. "$1"; set +e; APPS_DIR="$STIX_APPS_DIR"; probe_apps' _ "$here/../scripts/collect_vitals.sh")
val() { grep "^$1=" <<<"$out" | cut -d= -f2-; }
check "app ok" "ok none" "$(val app_alpha) $(val app_alpha_problems)"
check "app problem keeps 5, strips |" "problem one|twox|three|four|five" "$(val app_beta) $(val app_beta_problems)"
check "app stale" "problem not updating" "$(val app_gamma) $(val app_gamma_problems)"
check "app missing file" "problem not updating" "$(val app_delta) $(val app_delta_problems)"
check "app wrong format" "unknown unknown format" "$(val app_eps) $(val app_eps_problems)"
check "app no state" "unknown no state" "$(val app_zeta) $(val app_zeta_problems)"
check "app group-writable registration" "unknown skipped: registration writable by group or others" "$(val app_eta) $(val app_eta_problems)"
check "app bad registration" "unknown bad registration: max_age_minutes must be 2-2880" "$(val app_theta) $(val app_theta_problems)"
if [ "$(id -u)" -eq 0 ]; then
  check "app 0600 health file (root reads as nobody)" "unknown health file not readable by others" "$(val app_iota) $(val app_iota_problems)"
else
  check "app 0600 health file (owner reads it)" "ok none" "$(val app_iota) $(val app_iota_problems)"
fi
check "app FIFO is not a regular file" "unknown health file is not a regular file" "$(val app_kappa) $(val app_kappa_problems)"
check "app link to /etc/shadow" "unknown health file not readable by others" "$(val app_lambda) $(val app_lambda_problems)"
check "nothing of /etc/shadow leaks" 0 "$(grep -c 'root:' <<<"$out")"
check "bad name ignored" "" "$(grep -i 'bad' <<<"$out" | grep -v 'bad registration' || true)"
check "keys in name order" "alpha beta delta eps eta gamma iota kappa lambda theta zeta" \
  "$(grep -E '^app_[a-z]+=' <<<"$out" | sed 's/^app_//; s/=.*//' | paste -sd' ')"

for i in $(seq -w 1 17); do printf 'health=%s\n' "$T/h/alpha" > "$T/apps.d/n$i"; chmod 644 "$T/apps.d/n$i"; done
rm -f "$T/apps.d/"[a-z][a-z]*[a-z] 2>/dev/null; rm -f "$T/apps.d/Bad.Name"
out=$(STIX_APPS_DIR="$T/apps.d" bash -c '. "$1"; set +e; APPS_DIR="$STIX_APPS_DIR"; probe_apps' _ "$here/../scripts/collect_vitals.sh")
check "16 apps read" 16 "$(grep -c '^app_n[0-9]*=ok$' <<<"$out")"
check "17th skipped" "unknown skipped: more than 16 apps" "$(val app_n17) $(val app_n17_problems)"
chmod 777 "$T/apps.d"
out=$(STIX_APPS_DIR="$T/apps.d" bash -c '. "$1"; set +e; APPS_DIR="$STIX_APPS_DIR"; probe_apps' _ "$here/../scripts/collect_vitals.sh")
check "unsafe apps.d" "apps_dir=unsafe" "$out"
rm -rf "$T"

# --- probe time limit ---
# A tool that prints something believable and then hangs: the answer is `unknown`, never
# the half it printed, and the run goes on. Stub tools on the PATH, so nothing is read
# from this machine.
# Open to others: as root, a health file and the tools that read it are opened as nobody.
hang=$(mktemp -d); chmod 755 "$hang"
stub() { printf '#!/bin/sh\n%s\n' "$2" > "$hang/$1"; chmod 755 "$hang/$1"; }
# A stand-in for `stat -f` alone, which asks about a file system. No reading may use df, so that never answers.
stub_statfs() { stub stat "[ \"\$1\" = -f ] || exec '$(type -P stat)' \"\$@\"; $1"; stub df 'sleep 60'; }
# probe NAME: its value with the stubs, as root. The limit is long, so that a busy machine
# never cuts off an answer. LIMIT is 1 where nothing is to answer, and 4 where one tool hangs
# and another answers, or leaves a trace first.
# shellcheck disable=SC2030,SC2317,SC2329  # is_root is called by the probes
probe() (
  set -euo pipefail
  DRIVE_LINKS="$hang/links"
  PATH="$hang:$PATH" PROBE_SECONDS="${LIMIT:-20}" PROBE_GRACE=1 STATE_DIR="$hang" HUNG_FILE="$hang/hung" APT_CHECK="$hang/apt-check"
  APT_HISTORY="$hang/history.log"
  is_root() { true; }
  # The run's lock, as in main.
  exec 9>"$hang/lock"; flock -n 9
  [ -z "${UNKILLABLE:-}" ] || kill() { case "$*" in *"-- -"*) ;; *) builtin kill "$@" ;; esac; }
  "probe_$1"
)
# Stubs that hang do so for a minute, so that a busy machine can be slow without looking hung.
# quick COMMAND...: its output, and whether it took under 30 s.
quick() { local t out; uptime_now; t=$NOW; out=$("$@"); uptime_now; [ $((NOW - t)) -lt 30 ] || out="$out, slow"; echo "$out"; }
calls() { cat "$hang/calls" 2>/dev/null | wc -l; }
stuck_files() { (cd "$hang" && ls -d stuck.* 2>/dev/null) | paste -sd' '; }
started() { read_process "$1"; echo "$PROC_START"; }
lock_free() { flock -n "$hang/lock" true && echo free || echo held; }
running() { local p; p=$(cat "$hang/$1.pid") && kill -0 "$p" 2>/dev/null && echo running || echo gone; }
# app_hangs TOOL: judge_app for a health file while TOOL (`test` looks for it, `head` reads
# it) hangs, with a child that hangs too.
# shellcheck disable=SC2030,SC2031
app_hangs() (
  PATH="$hang/slow:$PATH" APP_READ_SECONDS=1 PROBE_GRACE=1 STATE_DIR="$hang"
  rm -rf "$hang/slow"
  mkdir -m 755 "$hang/slow"
  printf '#!/bin/bash\ntrap "" TERM\nsleep 60\n' > "$hang/slow/$1"; chmod 755 "$hang/slow/$1"
  printf 'format: app-health/1\nstate: ok\n' > "$hang/health"; echo "health=$hang/health" > "$hang/reg"; chmod 644 "$hang/reg" "$hang/health"
  judge_app "$hang/reg"
)
stub systemctl 'echo a.service failed; sleep 60'
stub journalctl 'echo "2026-12-17T22:19:58+02:00 h sudo[1]: a : COMMAND=/bin/x"; sleep 60'
stub last 'sleep 60'
stub zpool 'echo "all pools are healthy"; sleep 60'
stub nvidia-smi 'echo "00000000:01:00.0, 12"; sleep 60'
stub ip 'echo "2: e    inet 10.0.0.1/24"; sleep 60'
stub fail2ban-client 'echo "Jail list: sshd"; sleep 60'
stub apt-check 'echo "0;0" >&2; sleep 60'
stub zcat 'echo "Start-Date: 2026-12-01  08:00:00"; echo "Upgrade: a"; sleep 60'
touch "$hang/history.log.1.gz"
stub smartctl 'sleep 60'
uptime_now; began=$NOW
check "hung tool: last_login of a desktop" unknown "$(STIX_ROLE=desktop LIMIT=1 probe last_login)"
for name in failed_units failed_logins sudo last_login zfs gpu ips fail2ban updates last_upgrade smart; do
  check "hung tool: $name" unknown "$(LIMIT=1 probe "$name")"
done
uptime_now; check "hung tools are stopped at the limit" yes "$([ $((NOW - began)) -lt 55 ] && echo yes || echo no)"
rm "$hang/apt-check"
stub apt-get 'sleep 60'
check "hung tool: updates from apt-get" unknown "$(LIMIT=1 probe updates)"
stub zpool 'trap "" TERM; while :; do sleep 0.1; done'
check "tool that ignores TERM" unknown "$(LIMIT=1 probe zfs)"
# Many quick answers with the trap main sets: none may be called hung, wrong or slow. Bash's
# `wait -n` missed one in some thousands, so the rule against it is checked by itself.
check "quick answers, over and over" "300 calls: hung 0, wrong 0, slow 0" "$("$here/probe_loop.sh" 300 | tail -n 1 | cut -d, -f1-3)"
check "no wait -n" "" "$(grep -n '^[^#]*wait -n' "$here/../scripts/collect_vitals.sh")"
# told: what the supervisor said, or didn't. Hung needs a process that is seen to run.
tell() (
  local note
  # shellcheck disable=SC2034  # told reads it
  PROBE_GRACE=1
  exec {note}< <(eval "$1")
  if told "${4:-1}" "$2" "$3"; then echo "ended $TOLD"; else echo hung; fi
)
sleep 60 & alive=$!
bash -c 'sleep 2 & echo $! > "$1"; exec sleep 60' sh "$hang/zombie.pid" & holder=$!
sleep 4  # it ends only once bash, which would collect it, has become `sleep`
check "told: the tool's status" "ended 3" "$(tell 'echo 3; sleep 3' "$alive" "$(started "$alive")")"
check "told: silence, and the tool runs" hung "$(tell 'sleep 3' "$alive" "$(started "$alive")")"
check "told: silence, and the tool is gone" "ended 137" "$(tell 'sleep 3' 4194304 1)"
check "told: silence, and another process has its id" "ended 137" "$(tell 'sleep 3' "$alive" 1)"
check "told: silence, and the tool is a zombie" "ended 137" "$(tell 'sleep 3' "$(cat "$hang/zombie.pid")" "$(awk '{ print $22 }' "/proc/$(cat "$hang/zombie.pid")/stat")")"
check "told: silence, and it had ended before we looked" "ended 137" "$(tell 'sleep 3' "$alive" "")"
check "told: late, but the tool is gone" "ended 124" "$(tell 'printf 1; sleep 1.5; echo 24; sleep 1' 4194304 1)"
check "told: no supervisor any more" "ended 137" "$(tell : "$alive" "$(started "$alive")" 30)"
kill "$alive" "$holder"
# A tool that writes without end: no value from the part that was read, and no hang.
stub zpool 'echo "all pools are healthy"; exec yes'
check "endless output: zfs" "unknown" "$(quick probe zfs)"
stub systemctl 'exec yes'
check "endless output: failed_units" "unknown" "$(quick probe failed_units)"
stub systemctl 'echo a.service failed; sleep 60'
# smartctl's exit status is a sum of flags: 124 is a failing drive, not a time-out.
stub smartctl 'case "$*" in --scan) echo "/dev/a -d sat"; exit ;; esac; echo "result: FAILED!"; exit 124'
check "a failing drive's exit status is no time-out" "warning" "$(probe smart)"
rm -f "$hang/smart"; stub smartctl 'sleep 60'
# The process that hands the answer on is killed: an empty answer isn't "none".
: > "$hang/hung"
# The stand-in signals nothing but that process. Signal 0 only asks, so these two are harmless.
bash "$here/signal_reader.sh" 0 $$ "$hang/signalled" > /dev/null
check "signals nobody when the output is no pipe" "refused: the output is /dev/null, not a pipe" "$(cat "$hang/signalled")"
bash "$here/signal_reader.sh" 0 4194304 "$hang/signalled" | cat
check "signals nobody outside the test" "refused: the reader is not the test's own" "$(cat "$hang/signalled")"
for sig in TERM KILL HUP; do
  stub systemctl "exec bash '$here/signal_reader.sh' $sig $$ '$hang/signalled'"
  check "the copier gets $sig" "unknown, named , sent to 1" \
    "$(quick probe failed_units), named $(HUNG_FILE="$hang/hung" probes_hung), $(cat "$hang/signalled")"
done
rm "$hang/hung"; stub systemctl 'echo a.service failed; sleep 60'
# A write that fails while the disk gives no answer: the reason is less exact, but the run ends.
stub_statfs 'sleep 60'
# shellcheck disable=SC2031
check "a reason for a failed write without an answer" "write error" "$(PATH="$hang:$PATH" PROBE_SECONDS=1 PROBE_GRACE=1 STATE_DIR="$hang" quick write_reason /tmp)"
# shellcheck disable=SC2016  # quick runs it
check "the last words of a run without an answer" "collect_vitals: can't write /tmp/x: write error" "$(quick eval '(
  PATH="$hang:$PATH" PROBE_SECONDS=1 PROBE_GRACE=1 STATE_DIR="$hang/none" HUNG_FILE="" WRITING=/tmp/x
  exec 3>&1; trap on_exit EXIT; exit 1)')"
rm "$hang/stat"
# The shell that waits is killed while the tool can't be: what is left holds none of its
# caller's files, such as cron's pipe.
check "nobody keeps the caller's stderr" "closed" "$(
  exec 4> >(cat >/dev/null; echo closed); reader=$!
  ( exec 2>&4 4>&-; { STATE_DIR="$hang" HUNG_FILE="$hang/hung"; run sh -c 'echo $$ > "$1"; exec sleep 60' sh "$hang/left.pid"; } >/dev/null & sleep 0.5; kill -KILL "$!" )
  exec 4>&-
  for _ in $(seq 50); do kill -0 "$reader" 2>/dev/null || break; sleep 0.1; done
  kill "$reader" 2>/dev/null; kill -KILL "$(cat "$hang/left.pid")"
)"
# The tool's own children outlive it, ignore TERM and hold its output.
stub zpool "trap '' TERM; echo 'all pools are healthy'; sleep 60 & echo \$! > '$hang/child.pid'; wait; sleep 60"
check "children that ignore TERM" "unknown, lock free, child gone" \
  "$(LIMIT=4 quick probe zfs), lock $(lock_free), child $(running child)"
# It ends in time, but leaves a child that holds its output.
stub zpool "echo 'all pools are healthy'; sleep 60 & echo \$! > '$hang/child.pid'"
check "a child left behind" "healthy, lock free, child gone" \
  "$(LIMIT=4 quick probe zfs), lock $(lock_free), child $(running child)"
# Stopped before it has a process group of its own.
stub setsid "echo \$\$ > '$hang/early.pid'; trap '' TERM; while :; do sleep 0.2; done"
check "a tool that never came to start" "unknown, lock free, early gone" \
  "$(LIMIT=1 quick probe zfs), lock $(lock_free), early $(running early)"
rm "$hang/setsid"
# A tool stuck in the kernel can't be killed at all: here, kill does nothing to it.
stub zpool "echo 'all pools are healthy'; echo \$\$ > '$hang/tool.pid'; exec sleep 60"
check "a tool that can't be killed" "unknown, lock free, tool running" \
  "$(UNKILLABLE=1 LIMIT=4 quick probe zfs), lock $(lock_free), tool $(running tool)"
check "stuck: only what survived is noted" "stuck.zpool" "$(stuck_files)"
# It isn't started again while that process is there: one stuck process, not one per run.
stub zpool "echo x >> '$hang/calls'; echo 'all pools are healthy'"
check "stuck: not started again" "unknown, calls 0" "$(quick probe zfs), calls $(calls)"
kill "$(cat "$hang/tool.pid")"; until [ "$(running tool)" = gone ]; do sleep 0.1; done
check "stuck: runs again once it is gone" "healthy, calls 1, files " "$(quick probe zfs), calls $(calls), files $(stuck_files)"
# What the file may hold. The process here is this shell, alive all along.
boot=$(cat /proc/sys/kernel/random/boot_id); start=$(started $$)
stuck_zpool() { rm -f "$hang/calls"; printf '%s\n' "$1" > "$hang/stuck.zpool"; echo "$(probe zfs), calls $(calls), files $(stuck_files)"; }
check "stuck: the same process" "unknown, calls 0, files stuck.zpool" "$(stuck_zpool "$boot $$ $start ")"
check "stuck: the id went to another process" "healthy, calls 1, files " "$(stuck_zpool "$boot $$ $((start + 1)) ")"
check "stuck: from before a reboot" "healthy, calls 1, files " "$(stuck_zpool "0-0 $$ $start ")"
for damaged in "" "x" "$boot" "$boot $$" "$boot $$ " "$boot ../self $start" "$boot 999999999 " $'\001\377 \n\n'; do
  check "stuck: damaged file $(printf %q "$damaged")" "healthy, calls 1, files " "$(stuck_zpool "$damaged")"
done
# Never more than a little is read, and never through a link: what is no plain file is replaced.
line="$boot $$ $start "
check "stuck: a huge file is read in part" "healthy, calls 1, files , quick" "$(
  uptime_now; t=$NOW; stuck_zpool "$(yes "$boot $$ 1 " | head -c 5000000)" | tr -d '\n'; uptime_now; [ $((NOW - t)) -lt 15 ] && echo ', quick')"
check "stuck: a line cut by the limit is dropped" "healthy, calls 1, files " \
  "$(stuck_zpool "$(printf 'x%.0s' $(seq $((4097 - ${#line}))))"$'\n'"${line}b")"
stuck_link() { echo "$line" > "$hang/target"; rm -f "$hang/calls"; ln -sf "$hang/target" "$hang/$1"; }
stuck_link stuck.zpool
check "stuck: a link is damaged" "healthy, calls 1, files , target kept" \
  "$(probe zfs), calls $(calls), files $(stuck_files), target $([ "$(cat "$hang/target")" = "$line" ] && echo kept)"
stuck_link stuck.zpool; stuck_link stuck.zpool.tmp
stub zpool "echo \$\$ > '$hang/tool.pid'; exec sleep 60"
check "stuck: a new line replaces the link" "unknown, a file, target kept" \
  "$(UNKILLABLE=1 LIMIT=4 probe zfs), $([ ! -L "$hang/stuck.zpool" ] && [ -f "$hang/stuck.zpool" ] && echo a file), target $([ "$(cat "$hang/target")" = "$line" ] && echo kept)"
check "stuck: the new line counts" "unknown, calls 0" "$(quick probe zfs), calls $(calls)"
kill "$(cat "$hang/tool.pid")"; rm -f "$hang/stuck.zpool" "$hang/stuck.zpool.tmp"
stub zpool "echo x >> '$hang/calls'; echo 'all pools are healthy'"
rm -f "$hang/calls"; mkfifo "$hang/stuck.zpool"
check "stuck: a pipe doesn't hang the run" "healthy, calls 1, files " "$(quick probe zfs), calls $(calls), files $(stuck_files)"
mkdir "$hang/stuck.zpool"; rm -f "$hang/calls"
check "stuck: a folder is in the way" "healthy, calls 1" "$(probe zfs), calls $(calls)"
rmdir "$hang/stuck.zpool"
# read_process: field 22 of /proc/PID/stat, whatever the command's name; nothing for a zombie.
cp "$(command -v gnusleep || command -v sleep)" "$hang/a) S 1 (b"
if "$hang/a) S 1 (b" 0 2>/dev/null; then
  "$hang/a) S 1 (b" 6 & odd=$!
  sleep 0.2
  check "start time: brackets in the name" "$(awk '{ print $(NF - 30) }' "/proc/$odd/stat")" "$(started "$odd")"
  kill "$odd"
fi
bash -c 'sleep 2 & echo $! > "$1"; exec sleep 60' sh "$hang/zombie.pid" & holder=$!
sleep 4  # it ends only once bash, which would collect it, has become `sleep`
check "start time: a zombie is gone" "Z, " "$(awk '{ print $3 }' "/proc/$(cat "$hang/zombie.pid")/stat"), $(started "$(cat "$hang/zombie.pid")")"
kill "$holder"
stub_statfs 'echo "100 58 58"; sleep 60'
check "hung tool: root_pct" unknown "$(LIMIT=1 quick probe root_pct)"
stub_statfs 'echo "100 58 58"'
check "root_pct" 42 "$(probe root_pct)"
stub_statfs 'echo "100 58 58"; exit 1'; check "root_pct: an error after an answer" 42 "$(probe root_pct)"
rm "$hang/stat"
# With the machine's own stat, and a df that hangs. Of the disks that df can name, the number is df's. Something else
# may write there meanwhile, so df is asked before and after.
real_df=$(type -P df)
as_df() { "$real_df" -P "$1" 2>/dev/null | awk 'NR == 2 { sub(/%/, "", $5); print $5 }'; }
check "root_pct: a df that hangs doesn't matter" "a number" "$(quick probe root_pct | sed -E 's/^[0-9]+$/a number/')"
while read -r place; do
  before=$(as_df "$place")
  # shellcheck disable=SC2031  # PATH is for this call only
  found=$(PATH="$hang:$PATH" PROBE_SECONDS=20 STATE_DIR="$hang" used_pct "$place" root_pct)
  after=$(as_df "$place")
  case "$before" in ''|-) before=unknown after=unknown ;; esac
  case "$found" in "$before"|"$after") found="as df" ;; esac
  check "used_pct $place" "as df" "$found"
done < <(printf '%s\n' / /dev/shm "$hang"; awk '$1 ~ /^\/dev\// && $2 !~ /\\/ && $3 !~ /^fuse/ { print $2 }' /proc/mounts | head -n 20)
# /home: a value only when it is a local file system of its own. Mount lists as the kernel
# writes them, with optional fields before the dash.
root_mount='26 1 8:2 / / rw,relatime shared:1 - ext4 /dev/sda2 rw'
# home_is MOUNT_LINES [FSTAB_LINES]: the value, and what was asked.
home_is() (
  printf '%s\n' "$1" > "$hang/mountinfo"; printf '%s\n' "${2:-}" > "$hang/fstab"; rm -f "$hang/calls"
  echo "$(MOUNTINFO="$hang/mountinfo" FSTAB="$hang/fstab" probe home_pct), $(cat "$hang/calls" 2>/dev/null)"
)
stub_statfs "echo \"\$4\" >> '$hang/calls'; echo 100 7 7"
own="$root_mount"$'\n''30 26 8:3 / /home rw shared:2 master:1 - ext4 /dev/sda3 rw'
check "home: on the root file system" ", " "$(home_is "$root_mount")"
check "home: of its own" "93, /home" "$(home_is "$own")"
check "home: another folder of the root disk" ", " "$(home_is "$root_mount"$'\n''30 26 8:2 /data/home /home rw - ext4 /dev/sda2 rw')"
check "home: a folder of another disk" "93, /home" "$(home_is "$root_mount"$'\n''30 26 8:17 /home /home rw - ext4 /dev/sdb1 rw')"
check "home: a btrfs subvolume beside the root" ", " \
  "$(home_is '26 1 0:25 /@ / rw - btrfs /dev/sda2 rw'$'\n''30 26 0:25 /@home /home rw - btrfs /dev/sda2 rw')"
check "home: a ZFS dataset" "93, /home" \
  "$(home_is '26 1 0:25 / / rw - zfs rpool/ROOT rw'$'\n''30 26 0:30 / /home rw - zfs rpool/home rw')"
for remote in "nfs4 nas:/home" "cifs //nas/home" "fuse.sshfs nas:/home" "fuse.x /dev/fuse" "autofs systemd-1" "tmpfs tmpfs"; do
  check "home: ${remote%% *} is not asked" ", " "$(home_is "$root_mount"$'\n'"30 26 0:50 / /home rw - $remote rw")"
done
check "home: a FUSE file system on a disk (ntfs)" "93, /home" "$(home_is "$root_mount"$'\n''30 26 8:3 / /home rw - fuseblk /dev/sda3 rw')"
check "home: automounted, and mounted now" "93, /home" \
  "$(home_is "$root_mount"$'\n''29 26 0:50 / /home rw - autofs systemd-1 rw'$'\n''30 29 8:3 / /home rw - ext4 /dev/sda3 rw')"
check "home: covered by a later network mount" ", " "$(home_is "$own"$'\n''31 30 0:51 / /home rw - nfs4 nas:/home rw')"
check "home: only a folder in it is mounted" ", " "$(home_is "$root_mount"$'\n''30 26 8:3 / /home/work rw - ext4 /dev/sda3 rw')"
# In fstab, but not there: it should have a value.
for source in "UUID=1-2 /home ext4 defaults 0 2" "/dev/sda3 /home/ xfs nofail" "tank/home /home zfs defaults"; do
  check "home: not mounted: $source" "unknown, " "$(home_is "$root_mount" "$source")"
done
for source in "# UUID=1-2 /home ext4 defaults" "UUID=1-2 /home ext4 noauto,user" "UUID=1-2 /home ext4 nofail,x-systemd.automount" \
  "nas:/home /home nfs defaults" "/data/home /home none bind"; do
  check "home: none expected: $source" ", " "$(home_is "$root_mount" "$source")"
done
stub_statfs 'echo "0 0 0"'
check "home: no number" "unknown, " "$(home_is "$own")"
stub_statfs "echo \"\$4\" >> '$hang/calls'; case \"\$4\" in /home) sleep 60 ;; *) echo 100 58 58 ;; esac"
check "home: hung, beside the root" "unknown, /home; 42" "$(LIMIT=4 home_is "$own"); $(probe root_pct)"
# A stuck answer for /home leaves the root's value alone, and isn't started again.
echo "$boot $$ $start home" > "$hang/stuck.df"
check "home: stuck, beside the root" "unknown, ; 42" "$(home_is "$own"); $(probe root_pct)"
rm "$hang/stuck.df" "$hang/stat" "$hang/df"
# More than a pipe holds, read to the end.
# shellcheck disable=SC2016  # the stub's own variables
stub journalctl 'i=0; while [ $i -lt 4000 ]; do echo "2026-12-27T03:46:22+02:00 h sshd-session[$i]: Failed password for root from 10.0.0.1 port $i"; i=$((i+1)); done'
check "a long answer is read whole" 4000 "$(probe failed_logins)"
# Any user can log as sshd (`logger -t sshd`): only a process of root's counts.
stub journalctl "n=0; case \"\$*\" in *' _UID=0') ;; *) n=5 ;; esac
  while [ \$n -gt 0 ]; do echo \"2026-12-27T03:46:22+02:00 h sshd[\$n]: Failed password for root from 10.0.0.1 port 1\"; n=\$((n-1)); done"
check "failed logins: lines another user wrote don't count" 0 "$(probe failed_logins)"
# An app's health file on a file system that hangs.
check "hung health file" "unknown	health file read timed out" "$(quick app_hangs head)"
check "hung look for a health file" "unknown	health file read timed out" "$(quick app_hangs test)"
echo "$(boot_id) $$ $(started $$) $hang/health" > "$hang/stuck.health"
check "stuck health file: left alone" "unknown	health file read timed out, kept" \
  "$(quick app_hangs none), $([ -f "$hang/stuck.health" ] && echo kept)"
echo "$(boot_id) $$ $(started $$) $hang/other" > "$hang/stuck.health"
check "another app's stuck file doesn't matter" "ok	none" "$(quick app_hangs none)"
rm "$hang/stuck.health"
# last_login: `last` first, then the journal. Only two whole, empty answers mean `none`.
session "$t1" admin user tty > "$hang/accepted"
stub last 'sleep 60'; stub journalctl "cat '$hang/accepted'"
check "last_login: last hangs, the journal doesn't settle it" unknown "$(LIMIT=4 probe last_login)"
stub last 'exit 0'; stub journalctl 'sleep 60'
check "last_login: the journal hangs" unknown "$(LIMIT=4 probe last_login)"
# A journal with something in it, but no login: only then nobody ever logged in.
stub journalctl 'case "$*" in *"-n 1"*) echo booted ;; esac'
check "last_login: nobody ever logged in" none "$(probe last_login)"
stub journalctl 'echo "No journal files were found." >&2'
check "last_login: there is no journal" unknown "$(probe last_login)"
# It fails, but `-n 1` works: silence is no answer then.
stub journalctl 'case "$*" in *"-n 1"*) echo booted ;; *) exit 1 ;; esac'
check "last_login: the journal fails half-way" unknown "$(probe last_login)"
stub journalctl 'exit 1'
check "last_login: the journal can't be read" unknown "$(probe last_login)"
# Much more follows: mawk looks at its input only when it has a large block of it, or all.
{ yes "$(older)" || true; } 2>/dev/null | head -n 3000 > "$hang/rest"
stub journalctl "cat '$hang/accepted' '$hang/rest'; sleep 60"
check "last_login: found before the time ran out" "admin 2026-12-17T20:19:58Z" "$(LIMIT=4 probe last_login)"
check "last_login: doesn't wait for the rest" "admin 2026-12-17T20:19:58Z, quick" "$(
  t=$(date +%s%N); LIMIT=30 probe last_login | tr '\n' ','
  [ $(( ($(date +%s%N) - t) / 1000000 )) -lt 15000 ] && echo ' quick' || echo ' slow')"
# One jail or drive that hangs after the others answered.
# shellcheck disable=SC2016  # the stub's own arguments
stub fail2ban-client '[ $# -eq 1 ] && { echo "Jail list: a, b"; exit; }; [ "$2" = b ] && sleep 60; echo "Currently banned: 3"'
check "one hung jail: no half count" unknown "$(LIMIT=4 probe fail2ban)"
# drives NAME=VERDICT...: a smartctl with these drives; `hang` never answers. Every drive
# asked is noted in $hang/asked; `stuck` hangs without children, for UNKILLABLE. A last word
# `keep` leaves what is noted about stuck drives.
drives() {
  local d scan="" answers=""
  for d in "$@"; do
    [ "$d" != keep ] || continue
    scan+="echo '/dev/${d%=*} -d sat';"
    case "$d" in
      *=hang) answers+="*/dev/${d%=*}*) sleep 60 ;; " ;;
      *=stuck) answers+="*/dev/${d%=*}*) echo \$\$ > '$hang/tool.pid'; exec sleep 60 ;; " ;;
      *) answers+="*/dev/${d%=*}*) echo ${d#*=} ;; " ;;
    esac
  done
  stub smartctl "case \"\$*\" in --scan) $scan exit ;; esac
echo \"\$2\" >> '$hang/asked'
case \"\$*\" in $answers esac"
  rm -f "$hang/asked" "$hang/smart"
  [ "${*: -1}" = keep ] || rm -f "$hang"/stuck.* "$hang/answered.smart"
}
asked() { sed 's|/dev/||' "$hang/asked" | paste -sd' '; }
kept() { cat "$hang/smart" 2>/dev/null || echo no; }
drives a=PASSED b=hang c=PASSED
check "one hung drive: not healthy" "unknown, asked a b c, kept no" "$(LIMIT=4 probe smart), asked $(asked), kept $(kept)"
drives a=hang b=FAILED c=PASSED
check "a failed drive after the hung one" "warning, asked a b c, kept no" "$(LIMIT=4 probe smart), asked $(asked), kept $(kept)"
drives a=hang b=hang c=FAILED
check "gives up at the second hang" "unknown, asked a b, kept no" "$(LIMIT=4 probe smart), asked $(asked), kept $(kept)"
drives a=FAILED b=hang c=hang d=PASSED
check "a failed drive before two hung ones" "warning, asked a b c, kept no" "$(LIMIT=4 probe smart), asked $(asked), kept $(kept)"
drives a=PASSED b=PASSED
check "every drive answers" "healthy, asked a b, kept healthy" "$(probe smart), asked $(asked), kept $(kept)"
# A drive whose smartctl can't be killed is not asked again; the others are.
drives a=stuck b=PASSED
check "a stuck drive" "unknown, asked a b, files stuck.smartctl" "$(UNKILLABLE=1 LIMIT=4 quick probe smart), asked $(asked), files $(stuck_files)"
drives a=stuck b=FAILED keep
check "a stuck drive beside a failing one" "warning, asked b, kept no" "$(LIMIT=4 quick probe smart), asked $(asked), kept $(kept)"
rm "$hang/answered.smart"; drives a=stuck b=hang c=PASSED keep
check "a stuck drive counts as the first hang" "unknown, asked b" "$(LIMIT=4 quick probe smart), asked $(asked)"
kill "$(cat "$hang/tool.pid")"; until [ "$(running tool)" = gone ]; do sleep 0.1; done
drives a=PASSED b=PASSED keep
check "asked again once it is gone" "healthy, asked a b, files " "$(probe smart), asked $(asked), files $(stuck_files)"
# What a drive's error means depends on whether it has ever given a verdict here. The errors are those above,
# from the source of smartctl and not from a real machine.
good="SMART Health Status: OK" fails="SMART overall-health self-assessment test result: FAILED!" lost="${no_verdict[0]}"
# odd_drives OF_A OF_B [ROUND]: what smartctl says of each. A new day, and with `first` a new machine.
odd_drives() {
  rm -f "$hang"/stuck.*
  [ "${3:-}" != first ] || rm -f "$hang/smart" "$hang/answered.smart"
  [ ! -e "$hang/smart" ] || touch -d '2 days ago' "$hang/smart"
  printf '%s\n' "$1" > "$hang/of_a"; printf '%s\n' "$2" > "$hang/of_b"
  stub smartctl "case \"\$*\" in --scan) printf '/dev/sda -d scsi # x\n/dev/sdb -d scsi # x\n' ;; *dev/sda*) cat '$hang/of_a'; exit 4 ;; *) cat '$hang/of_b'; exit 2 ;; esac"
}
noted() { HUNG_FILE="$hang/hung" probes_failed; }
one_smart() { : > "$hang/hung"; echo "$(probe smart), kept $(kept), noted $(noted)"; }
for text in "${no_verdict[@]}"; do
  odd_drives "$good" "$text" first
  check "smart: one never gave a verdict: $text" "healthy, kept healthy, noted " "$(one_smart)"
  odd_drives "$good" "$good"; probe smart > /dev/null
  odd_drives "$good" "$text"
  check "smart: one gives no verdict any more: $text" "unknown, kept no, noted smart:smartctl" "$(one_smart)"
  odd_drives "$fails" "$text"
  check "smart: and the other one fails: $text" "warning, kept no, noted " "$(one_smart)"
done
for text in "${no_smart[@]}"; do
  odd_drives "$good" "$text" first
  check "smart: one has none: $text" "healthy, kept healthy, noted " "$(one_smart)"
  odd_drives "$good" "$good"; probe smart > /dev/null
  odd_drives "$good" "$text"
  check "smart: one has none any more: $text" "healthy, kept healthy, noted " "$(one_smart)"
done
odd_drives "$lost" "${no_smart[0]}" first
check "smart: no drive has ever told" "not_present, kept not_present, noted " "$(one_smart)"
odd_drives "$good" "$fails" first
check "smart: a drive fails" "warning, kept warning, noted " "$(one_smart)"
odd_drives "$good" "$lost"
check "smart: a day later it only gives errors" $'warning, kept warning\nask, noted ' "$(one_smart)"
odd_drives "$good" "SMART Health Status: Something new [asc=c, ascq=1]" first
check "smart: a word that nobody knows" "unknown, kept no, noted smart:smartctl" "$(one_smart)"
hot="SMART Health Status: Warning - specified temperature exceeded [asc=b, ascq=1]"
bare="SMART Health Status: Warning [asc=b, ascq=0]" power="SMART Health Status: Warning - power loss expected [asc=b, ascq=8]"
kept_words() { echo "$(probe smart | paste -sd,), kept $(kept | paste -sd,), noted $(noted)"; }
warned() { : > "$hang/hung"; kept_words; }
odd_drives "$good" "$hot" first; one="warning,warns specified temperature exceeded"
check "smart: a drive warns" "$one, kept $one, noted " "$(warned)"
stub smartctl 'exit 1'
check "smart: it is kept for the day, words and all" "$one, kept $one, noted " "$(warned)"
odd_drives "$good" "$bare" first
check "smart: a drive warns without a word" "warning,warns, kept warning,warns, noted " "$(warned)"
odd_drives "$bare" "$power" first
check "smart: two warn, and the first has no words" "warning,warns power loss expected, kept warning,warns power loss expected, noted " "$(warned)"
odd_drives "$hot" "$power" first
check "smart: two warn, and the first one's words count" "$one, kept $one, noted " "$(warned)"
odd_drives "$hot" "$fails" first
check "smart: one warns and one fails" "warning, kept warning, noted " "$(warned)"
odd_drives "$good" "$hot"
check "smart: it only warns now" "$one, kept $one, noted " "$(warned)"
odd_drives "$lost" "$hot"
check "smart: one warns and one is lost" "unknown, kept no, noted smart:smartctl" "$(warned)"
odd_drives "$good" "$good"
check "smart: all is well again" "healthy, kept healthy, noted " "$(warned)"
# The result of an older stix, which didn't note the drives, doesn't keep them from being asked.
odd_drives "$good" "$good" first; echo healthy > "$hang/smart"; stub smartctl 'exit 1'
check "smart: after an upgrade the drives are asked at once" "unknown" "$(probe smart)"
# After a reboot sda is the drive that never told, and sdb the one that did.
mkdir "$hang/links"
odd_drives "$good" "$lost" first; ln -s ../../sda "$hang/links/ata-ONE"; ln -s ../../sdb "$hang/links/ata-TWO"
probe smart > /dev/null
# drives_noted: how each drive is noted, without the rounds and the days.
drives_noted() {
  sed -E '/^round/d; s/^[0-9]+\t(-|[0-9]+)\t[0-9]+\t/\1\t/; s/^[0-9]+/gone/; s/(failed|out) [0-9]+ [0-9-]+/\1/; s/\t/ /g' \
    "$hang/answered.smart" | sort | paste -sd,
}
check "smart: noted by its lasting name" "- ok ata-ONE,- seen ata-TWO" "$(drives_noted)"
ln -sfn ../../sdb "$hang/links/ata-ONE"; ln -sfn ../../sda "$hang/links/ata-TWO"
odd_drives "$lost" "$good"
check "smart: they have changed names" "healthy, kept healthy, noted " "$(one_smart)"
odd_drives "$good" "$lost"
check "smart: and the one that told is lost" "unknown, kept no, noted smart:smartctl" "$(one_smart)"
# Gone: its error is no matter any more, but it is remembered for 30 days, in case it comes back.
stub smartctl "case \"\$*\" in --scan) echo '/dev/sda -d scsi' ;; *) echo '$good' ;; esac"
gone_for() { printf 'round\t9\t2026-01-01\n1\t5\t%s\tok\tata-ONE\n1\t-\t0\tok\tata-TWO\n' "$1" > "$hang/answered.smart"; }
days_gone() { awk -F'\t' '$5 == "ata-ONE" { print $3 }' "$hang/answered.smart"; }
again() { touch -d '2 days ago' "$hang/smart"; one_smart; }
cp -P "$hang/links/ata-ONE" "$hang/link"; rm "$hang/links/ata-ONE"
check "smart: the lost one is gone" "healthy, kept healthy, noted " "$(again)"
check "smart: one is noted as gone, and the other is there" "- ok ata-TWO,gone ok ata-ONE" "$(drives_noted)"
again > /dev/null
check "smart: gone since today, however often it is missed" 0 "$(days_gone)"
gone_for 28
check "smart: gone for 29 days" "healthy, kept healthy, noted " "$(again)"
check "smart: counted" 29 "$(days_gone)"
cp "$hang/smartctl" "$hang/one_drive"; mv "$hang/link" "$hang/links/ata-ONE"
odd_drives "$good" "$lost"
check "smart: it comes back unreadable" "unknown, kept no, noted smart:smartctl" "$(one_smart)"
check "smart: and is there again" "- ok ata-ONE,- ok ata-TWO" "$(drives_noted)"
check "smart: it still counts the next time" "unknown, kept no, noted smart:smartctl" "$(again)"
mv "$hang/links/ata-ONE" "$hang/link"; cp "$hang/one_drive" "$hang/smartctl"
gone_for 30
check "smart: gone for 31 days" "healthy, kept healthy, noted " "$(again)"
check "smart: is forgotten" "- ok ata-TWO" "$(drives_noted)"
mv "$hang/link" "$hang/links/ata-ONE"; odd_drives "$good" "$lost"
check "smart: and then it is a drive that never told" "healthy, kept healthy, noted " "$(one_smart)"
rm -r "$hang/links"
# Two that hang end the round; what is known of the one after them stays.
drives a=PASSED b=PASSED c=FAILED; probe smart > /dev/null
drives a=hang b=hang c=PASSED keep
check "smart: two hang before the one that was failing" "warning, asked a b" "$(LIMIT=1 probe smart), asked $(asked)"
check "smart: a round that ended early forgets no drive" "- failed /dev/c -d sat,- ok /dev/a -d sat,- ok /dev/b -d sat" "$(drives_noted)"
# --- a failing drive that gets worse, or goes ---
# disks NAME=WHAT...: a server with these drives, sda first. NAME is what /dev/disk/by-id has; `-` for a drive without
# a name there, and `+` in a name for one with two. WHAT is ok, fails, lost, none, hot or odd.
disks() {
  local d letters=abcdef n=0 scan="" answers="" says name
  rm -rf "$hang/links" "$hang"/stuck.*; mkdir "$hang/links"; : > "$hang/hung"
  for d in "$@"; do
    case "${d#*=}" in ok) says="$good" ;; fails) says="$fails" ;; lost) says="$lost" ;; hung) says=hung ;; none) says="${no_smart[0]}" ;;
      type) says="${no_smart[1]}" ;; hot) says="$hot" ;; odd) says="SMART Health Status: Something new [asc=c, ascq=1]" ;; esac
    name="${d%%=*}"
    [ "$name" = - ] || for name in ${name//+/ }; do ln -s "../../sd${letters:n:1}" "$hang/links/$name"; done
    printf '%s\n' "$says" > "$hang/says.${letters:n:1}"
    scan+="echo '/dev/sd${letters:n:1} -d scsi # x';"; n=$((n + 1))
  done
  answers="d=\"\$2\"; ! grep -qx hung '$hang'/says.\"\${d#/dev/sd}\" || sleep 60; cat '$hang'/says.\"\${d#/dev/sd}\""
  stub smartctl "case \"\$*\" in --scan) $scan exit ;; esac; echo x >> '$hang/asked'; $answers"
}
today=$(date -u +%F)
now_smart() { rm -f "$hang/asked"; probe smart | paste -sd,; }
next_day() { [ ! -e "$hang/smart" ] || touch -d '2 days ago' "$hang/smart"; now_smart; }
new_server() { rm -f "$hang/smart" "$hang/answered.smart"; disks "$@"; now_smart > /dev/null; }
for worse in lost none type odd; do
  case "$worse" in lost) as=seen ;; odd) as=odd ;; *) as=none ;; esac
  new_server ONE=ok TWO=fails; disks ONE=ok TWO=$worse
  check "failing drive, then $worse: it stays" "warning" "$(next_day)"
  check "failing drive, then $worse: asked again in the next run" "warning, asked 2" "$(now_smart), asked $(wc -l < "$hang/asked")"
  check "failing drive, then $worse: no CHECK" "" "$(noted)"
  disks ONE=ok -=$worse
  check "failing drive, then $worse without its links: it stays" "warning" "$(now_smart)"
  check "failing drive, then $worse without its links: the next time too" "warning" "$(now_smart)"
  check "failing drive, then $worse without its links: noted beside the new name" "- $as /dev/sdb -d scsi,- ok ONE,gone failed TWO" "$(drives_noted | sed 's/^\(- ok ONE\),\([^,]*\)/\2,\1/')"
  disks ONE=ok TWO=ok
  check "failing drive, then $worse: a repaired cable ends it at once" "healthy" "$(now_smart)"
done
new_server ONE=ok TWO=fails; disks ONE=ok
gone="warning,gone $today"
check "failing drive is removed, with nothing in its place" "$gone" "$(next_day)"
check "failing drive is gone: kept, and nothing is asked" "$gone, asked no" "$(now_smart), asked $(cat "$hang/asked" 2>/dev/null || echo no)"
sed -i -E "s/(failed [0-9]+) $today/\1 2026-11-30/" "$hang/answered.smart"
check "failing drive is gone: the last day it was there" "warning,gone 2026-11-30" "$(next_day)"
check "failing drive is gone: noted" "- ok ONE,gone failed TWO" "$(drives_noted)"
disks ONE=ok TWO=ok
check "failing drive comes back well: that ends it at once" "healthy" "$(now_smart)"
disks ONE=ok TWO=fails; next_day > /dev/null; disks ONE=ok; next_day > /dev/null; disks ONE=ok TWO=lost
check "failing drive comes back without an answer" "warning" "$(now_smart)"
disks ONE=ok; next_day > /dev/null; disks ONE=ok -=lost
check "failing drive comes back without an answer or its links" "warning" "$(now_smart)"
disks ONE=ok; next_day > /dev/null; disks ONE=ok THREE=ok
check "failing drive is gone, and a new one is there" "healthy" "$(now_smart)"
check "failing drive is replaced: noted as such" "- ok ONE,- ok THREE,gone out TWO,gone seen /dev/sdb -d scsi" "$(drives_noted)"
new_server ONE=ok TWO=fails; disks ONE=ok THREE=ok
check "failing drive is replaced between two rounds" "healthy" "$(next_day)"
new_server ONE=ok TWO=fails; disks TWO=fails ONE=ok
check "failing drive has another name after a reboot" "warning" "$(next_day)"
disks TWO=lost ONE=ok
check "failing drive has another name, and no answer" "warning" "$(next_day)"
disks TWO=ok ONE=ok
check "failing drive has another name, and is well" "healthy" "$(next_day)"
new_server ONE=ok TWO+wwn-2=fails; disks ONE=ok wwn-2=ok
check "failing drive has lost one of two names, and is well" "healthy" "$(next_day)"
check "failing drive has lost one of two names: noted as one drive" 3 "$(wc -l < "$hang/answered.smart")"
new_server ONE=ok TWO=fails THREE=fails; disks ONE=ok THREE=fails
check "two failing drives, and one goes" "warning" "$(next_day)"
disks ONE=ok THREE=ok
check "two failing drives: one is gone, the other is well" "$gone" "$(next_day)"
disks ONE=ok
check "two failing drives: the well one goes too" "$gone" "$(next_day)"
new_server ONE=ok TWO=fails; disks ONE=lost
check "failing drive is gone, and another one is lost" "unknown, noted smart:smartctl" "$(next_day), noted $(noted)"
disks ONE=hot
check "failing drive is gone, and another one warns" "$gone" "$(next_day)"
# gone_days N: the marks as if TWO had been missed on so many days before today.
gone_days() { printf 'round\t9\t2026-01-01\n1\t5\t%s\tfailed 3 %s\tTWO\n1\t-\t0\tok\tONE\n' "$1" "$today" > "$hang/answered.smart"; }
disks ONE=ok
gone_days 29
check "failing drive is gone for 30 days" "$gone" "$(next_day)"
gone_days 30
check "failing drive is gone for 31 days" "healthy" "$(next_day)"
new_server ONE=ok TWO=fails; disks ONE=ok TWO=hot
check "failing drive only warns now" "warning,warns specified temperature exceeded" "$(next_day)"
# Another drive is another one, and a name that changed is not.
new_server ONE=ok TWO=fails; disks ONE=ok STICK=none
check "failing drive is out, and a stick is in" "$gone" "$(next_day)"
new_server ONE=ok TWO=fails; disks ONE=ok STICK=lost
check "failing drive is out, and another one gives no answer" "$gone" "$(next_day)"
disks ONE=ok STICK=lost THREE=ok
check "failing drive is out, one gives no answer, and one is well" "$gone" "$(now_smart)"
disks ONE=ok STICK=ok
check "failing drive is out, and the other one has answered" "healthy" "$(next_day)"
new_server ONE=ok TWO=fails; disks OTHER=ok
check "failing drive is out, and the good one has another name" "$gone" "$(next_day)"
disks OTHER=ok THREE=ok
check "failing drive is out, the good one has another name, and a new one is there" "healthy" "$(now_smart)"
new_server ONE=ok TWO=fails; disks ONE=ok TWO=fails SPARE=ok; next_day > /dev/null; disks ONE=ok SPARE=ok
check "failing drive is out, and the spare was in before that" "healthy" "$(next_day)"
new_server ONE=ok TWO=ok SPARE=ok; disks ONE=ok TWO=fails SPARE=ok; next_day > /dev/null; disks ONE=ok SPARE=ok
check "failing drive is out, and the spare was in before it failed" "$gone" "$(next_day)"
new_server ONE=ok TWO=fails THREE=fails; disks ONE=ok FOUR=ok
check "two failing drives are out, and one new one is there" "$gone" "$(next_day)"
disks ONE=ok FOUR=ok FIVE=ok
check "two failing drives are out, and two new ones are there" "healthy" "$(now_smart)"
disks ONE=ok FOUR=ok FIVE=ok TWO=lost
check "a failing drive that was replaced is back without an answer" "warning" "$(next_day)"
for back in fails lost; do
  new_server ONE=ok TWO=fails; disks ONE=ok THREE=ok FOUR=ok
  check "a failing drive is gone, and two came: $back" "healthy" "$(next_day)"
  disks ONE=ok THREE=ok FOUR=ok TWO=$back; next_day > /dev/null; disks ONE=ok THREE=ok FOUR=ok
  check "a failing drive that was replaced is back, then gone: those that came before don't count: $back" "$gone" "$(next_day)"
  disks ONE=ok THREE=ok FOUR=ok FIVE=ok
  check "a failing drive that was replaced is back, then gone: a new one counts: $back" "healthy" "$(next_day)"
done
new_server ONE=ok TWO=fails; disks ONE=ok; next_day > /dev/null
for worse in lost none; do
  disks ONE=ok TWO=$worse
  check "a failing drive that was gone is back without a verdict: $worse" "warning" "$(now_smart)"
  check "a failing drive that was gone is back without a verdict: the next time too: $worse" "warning" "$(now_smart)"
done
rm "$hang/answered.smart"
check "a failing drive is back without a verdict, and the marks are lost" "warning,unsure failing" "$(now_smart)"
# The clock says 1970 until the network has set it.
new_server ONE=ok TWO=fails; disks ONE=ok
# shellcheck disable=SC2329  # judge_drives asks it
(date() { if [ "$*" = "-u +%F" ]; then echo 1970-01-01; else command date "$@"; fi; }; next_day > /dev/null)
check "failing drive is first missed in 1970" "$gone" "$(next_day)"
# The first run after 0.1.5, which kept a word and no drive.
upgraded() { rm -f "$hang"/answered.* "$hang/history"; echo "$1" > "$hang/smart"; shift; disks "$@"; STATE_DIR="$hang" answered_before; now_smart; }
check "upgrade: it was failing, and all are well" "$gone" "$(upgraded warning ONE=ok TWO=ok)"
check "upgrade: it is gone, and nothing is asked" "$gone, asked no" "$(now_smart), asked $(cat "$hang/asked" 2>/dev/null || echo no)"
disks ONE=ok TWO=ok THREE=ok
check "upgrade: it is gone, and a new one is there" "healthy" "$(now_smart)"
check "upgrade: it was failing, and is" "warning" "$(upgraded warning ONE=ok TWO=fails)"
check "upgrade: now it is known which" "- failed TWO,- ok ONE" "$(drives_noted)"
red="warning,unsure failing" open="warning,unsure maybe"
# unsure_days N: the marks as if a listed drive without a verdict could have been the one on so many days before today.
unsure_days() { sed -i -E "s/^[0-9]+(\t0\t0\tfailed .*\t\?)$/$1\1/; s/^(round\t[0-9]+\t).*/\12026-01-01/" "$hang/answered.smart"; }
for worse in lost none odd; do
  check "upgrade: it was failing, and is $worse" "$red" "$(upgraded warning ONE=ok TWO=$worse)"
  check "upgrade: the next time too: $worse" "$red" "$(now_smart)"
  check "upgrade: and the next day: $worse" "$red" "$(next_day)"
  disks ONE=ok TWO=$worse SPARE=ok
  check "upgrade: with a spare too: $worse" "$red" "$(now_smart)"
  disks ONE=ok TWO=ok
  check "upgrade: then the old ones are well: $worse" "$gone" "$(now_smart)"
  upgraded warning ONE=ok TWO=$worse > /dev/null; disks ONE=ok
  check "upgrade: then it is taken out: $worse" "$gone" "$(now_smart)"
  upgraded warning ONE=ok TWO=$worse > /dev/null; disks ONE=ok THREE=ok
  check "upgrade: then it is replaced: $worse" "healthy" "$(now_smart)"
  upgraded warning ONE=ok TWO=$worse > /dev/null; unsure_days 29
  check "upgrade: the 30th day: $worse" "$red" "$(now_smart)"
  unsure_days 30
  check "upgrade: the 31st day: $worse" "$open" "$(now_smart)"
  unsure_days 400
  check "upgrade: more than a year later: $worse" "$open" "$(next_day)"
  disks ONE=ok
  check "upgrade: then it is taken out after all: $worse" "$gone" "$(next_day)"
done
upgraded warning ONE=ok STICK=none > /dev/null; unsure_days 30; now_smart > /dev/null
check "upgrade: a stick, after 30 days: asked once a day" "$open, asked no" "$(now_smart), asked $(cat "$hang/asked" 2>/dev/null || echo no)"
disks ONE=ok STICK=none TWO=fails
check "upgrade: a stick, after 30 days, and a drive begins to fail" "warning" "$(now_smart)"
LIMIT=4 upgraded warning ONE=ok TWO=hung > /dev/null; unsure_days 30
check "upgrade: a drive hangs, after 30 days" "$open" "$(LIMIT=4 now_smart)"
check "upgrade: it was failing, and no drive is left" "$gone" "$(upgraded warning)"
upgraded warning ONE=ok TWO=ok > /dev/null
sed -i -E "s/^(0\t0\t)[0-9]+/\130/; s/^(round\t[0-9]+\t).*/\12026-01-01/" "$hang/answered.smart"
check "upgrade: it is gone for 31 days" "healthy" "$(next_day)"
check "upgrade: all was well" "healthy" "$(upgraded healthy ONE=ok TWO=none)"
check "upgrade: a drive warned" "healthy" "$(upgraded $'warning\nwarns' ONE=ok TWO=none)"
# The marks are lost: the kept result still says that one was failing.
for how in emptied damaged deleted; do
  for worse in ok lost; do
    new_server ONE=ok TWO=fails; disks ONE=ok TWO=$worse
    case "$how" in emptied) : > "$hang/answered.smart" ;; damaged) echo x > "$hang/answered.smart" ;; *) rm "$hang/answered.smart" ;; esac
    check "the marks are $how while a drive was failing, and it is $worse" "$([ "$worse" = ok ] && echo "$gone" || echo "$red")" "$(now_smart)"
  done
  new_server ONE=ok TWO=fails; disks ONE=ok; next_day > /dev/null; sed -i 's/^gone .*/gone 2026-11-30/' "$hang/smart"
  case "$how" in emptied) : > "$hang/answered.smart" ;; damaged) echo x > "$hang/answered.smart" ;; *) rm "$hang/answered.smart" ;; esac
  check "the marks are $how while a failing drive is gone" "warning,gone 2026-11-30" "$(now_smart)"
done

# --- --forget-drives ---
# shellcheck disable=SC2030,SC2031,SC2329  # it has its own PATH; forget_drives calls is_root
forget_here() (
  is_root() { true; }
  PATH="$hang:$PATH" PROBE_SECONDS=20 DRIVE_LINKS="$hang/links" STATE_DIR="$hang" LOCK_FILE="$hang/lock" FORGET_WAIT_SECONDS=1
  forget_drives
)
asking="Asking the drives. That can take a minute or more."
forget() { forget_here 2>&1 | grep -vxF "$asking" | paste -sd'|'; }
next="The next report says so."
forgot_one="Forgot 1 failing drive that this machine doesn't see any more.|$next"
forgot_it="Forgot that a drive was failing of which no name was noted.|$next"
nothing="Nothing to forget: no failing drive is gone."
no_verdict_of() { echo "$hang/links/$1 gives no verdict. If it was the failing one, look at it: sudo smartctl -H $hang/links/$1"; }
ended() { # WHAT [SAID [THEN]]: it is forgotten, for good
  local rest="${2:-}"
  check "forget: $1" "${2:-$forgot_one}" "$(forget)"
  check "forget: $1: all is well at once" "${3:-healthy}" "$(now_smart)"
  check "forget: $1: and the next day" "${3:-healthy}" "$(next_day)"
  check "forget: $1: there is nothing more to forget" "$nothing${rest#"${rest%%|/*}"}" "$(forget)"
}
new_server ONE=ok TWO=fails; disks ONE=ok; next_day > /dev/null; ended "one that is gone"
new_server ONE=ok TWO=fails; disks OTHER=ok; next_day > /dev/null; ended "one that is gone, and another name"
new_server ONE=ok TWO=fails; disks ONE=ok STICK=none; next_day > /dev/null; ended "one that is gone, and a stick" "$forgot_one|$(no_verdict_of STICK)"
new_server ONE=ok TWO=fails; disks ONE=ok; ended "one that was taken out a minute ago"
new_server ONE=ok TWO=fails; disks ONE=ok NEW=lost; next_day > /dev/null; ended "one that is gone, and one without an answer" "$forgot_one|$(no_verdict_of NEW)"
upgraded warning ONE=ok TWO=ok > /dev/null; ended "after an upgrade" "$forgot_it"
upgraded warning ONE=ok TWO=ok > /dev/null; rm "$hang/answered.smart"; ended "after an upgrade, and the marks are deleted" "$forgot_it"
new_server ONE=ok TWO=fails; disks ONE=ok; next_day > /dev/null; : > "$hang/answered.smart"; ended "the marks were emptied" "$forgot_it"
new_server ONE=ok TWO=fails THREE=fails; disks ONE=ok; next_day > /dev/null
check "forget: two" "Forgot 2 failing drives that this machine doesn't see any more.|$next" "$(forget)"
check "forget: two: all is well" "healthy" "$(now_smart)"
new_server ONE=ok TWO=fails THREE=fails; disks ONE=ok TWO=fails; next_day > /dev/null
here_too="A drive that is here is failing. That stays a problem."
check "forget: one is gone, and one is failing here" "$forgot_one|$here_too" "$(forget)"
check "forget: the one that is here stays" "warning" "$(now_smart)"
for worse in lost none; do
  new_server ONE=ok TWO=fails; disks ONE=ok TWO=$worse; next_day > /dev/null
  check "forget: a failing one that is $worse" "$nothing|$here_too" "$(forget)"
  check "forget: a failing one that is $worse stays" "warning" "$(now_smart)"
  disks ONE=ok -=$worse; now_smart > /dev/null
  check "forget: a failing one that is $worse, without its name" "$nothing|/dev/sdb -d scsi gives no verdict and may be the drive that was failing, so that stays a problem: sudo smartctl -H /dev/sdb -d scsi" "$(forget)"
  check "forget: a failing one that is $worse, without its name, stays" "warning" "$(now_smart)"
done
for worse in lost none odd; do
  # A word that nobody knows is a CHECK of its own.
  then=healthy; [ "$worse" != odd ] || then=unknown
  upgraded warning ONE=ok TWO=$worse > /dev/null; ended "after an upgrade, and one is $worse" "$forgot_it|$(no_verdict_of TWO)" "$then"
  disks ONE=ok TWO=fails
  check "forget: and then that one says that it is failing: $worse" "warning" "$(next_day)"
  check "forget: and that is not forgotten: $worse" "$nothing|$here_too" "$(forget)"
  rm -f "$hang"/answered.*; echo warning > "$hang/smart"; disks ONE=ok TWO=$worse
  ended "after an upgrade, before the first report, and one is $worse" "$forgot_it|$(no_verdict_of TWO)" "$then"
  new_server ONE=ok TWO=$worse; echo warning > "$hang/smart"; : > "$hang/answered.smart"
  ended "the marks were emptied, and one is $worse" "$forgot_it|$(no_verdict_of TWO)" "$then"
done
upgraded warning ONE=ok TWO=fails > /dev/null
check "forget: after an upgrade, and it is failing" "$nothing|$here_too" "$(forget)"
check "forget: it says first that it asks the drives" "$asking" "$(forget_here 2>&1 | head -n 1)"
# The daily check was a moment ago, and what the command finds is worse.
for before in ok hot; do
  new_server ONE=ok TWO=$before; disks ONE=lost TWO=fails
  check "forget: a drive begins to fail, and one is silent: it was $before" "$nothing|$here_too" "$(forget)"
  check "forget: and the next report says so: it was $before" "warning" "$(now_smart)"
done
stub smartctl 'exit 2'
check "forget: no list of the drives" "collect_vitals: smartctl gives no list of the drives; nothing was forgotten" "$(forget)"
new_server ONE=ok; check "forget: nothing" "$nothing" "$(forget)"
check "forget: only as root" "collect_vitals: run it as root: sudo $0 --forget-drives" "$( (is_root() { false; }; forget_drives) 2>&1)"
new_server ONE=ok TWO=fails; disks ONE=ok; next_day > /dev/null
exec 8>"$hang/lock"; flock -n 8
check "forget: a run is busy" "collect_vitals: another run is busy; try again in a minute" "$(forget)"
exec 8>&-
check "forget: a run was busy: nothing was forgotten" "$gone" "$(now_smart)"

# --- a full state folder ---
# A limit on the size of files stands in for it, because a really full one needs root: a file can be made there
# and removed, and nothing can be written to it.
# full COMMAND...: what it prints and says with that limit.
full() { (trap '' XFSZ; ulimit -f 0; "$@") 2>&1; }
two_silent() { HUNG_FILE="$hang/hung" no_answer zfs zpool; HUNG_FILE="$hang/hung" no_answer smart smartctl; }
echo old > "$hang/hung"
check "full: notes" ", notes gone" "$(full two_silent), notes $([ -e "$hang/hung" ] && echo there || echo gone)"
check "full: no notes" "" "$(HUNG_FILE="$hang/hung" full no_answer zfs zpool; ls "$hang/hung" 2>/dev/null)"
stub smartctl 'sleep 60'; : > "$hang/hung"
check "full: a probe that hangs" "unknown, notes gone" "$(LIMIT=1 full probe smart), notes $([ -e "$hang/hung" ] && echo there || echo gone)"
rm -f "$hang"/stuck.*
echo x > "$hang/list"
check "full: a list with a fault" "" "$(STATE_DIR="$hang" full note_list "$hang/list" some_list cat 'bad|1|x')"
check "full: a list with a fault: nothing is left" "" "$(cd "$hang" && ls -d out.* some_list 2>/dev/null)"
rm "$hang/list"
# Marks that fit in part: those that were there stay, whole.
before=$'round\t1\t2026-01-01\n1\t-\t0\tok\tONE'
printf '%s\n' "$before" > "$hang/answered.smart"
check "full after 1 KB: the marks are as before" "failed, $before" "$(
  (trap '' XFSZ; ulimit -f 1; STATE_DIR="$hang"; those_answered smart "$(seq 1000)" && echo written || echo failed) 2>&1), $(cat "$hang/answered.smart")"
check "full after 1 KB: nothing else is left" "" "$(ls "$hang/answered.smart.tmp" 2>/dev/null)"
state() { (cd "$hang" && head -n 99 smart answered.smart 2>&1); }
new_server ONE=ok TWO=ok; disks ONE=ok TWO=fails; touch -d '2 days ago' "$hang/smart"; before=$(state)
check "full: a drive begins to fail" "warning" "$(full now_smart)"
check "full: a drive begins to fail: all is as before" "$before" "$(state)"
check "full: it still fails when there is room" "warning" "$(now_smart)"
disks ONE=ok
check "full: and then it is gone" "$gone" "$(next_day)"
new_server ONE=ok TWO=fails; disks ONE=ok; touch -d '2 days ago' "$hang/smart"
check "full: a failing drive is gone" "$gone" "$(full now_smart)"
check "full: a failing drive is gone, and there is room" "$gone" "$(now_smart)"
before=$(state)
stub_statfs 'echo 0 4096 9 9'
no_room="collect_vitals: can't write $hang/answered.smart: disk full; nothing was forgotten"
check "full: forget" "$no_room" "$(full forget)"
check "full: forget: all is as before" "$before" "$(state)"
rm "$hang/stat" "$hang/df"
# There is room for the marks and not for the result: a folder in the way of its new file.
new_server ONE=ok TWO=fails; disks ONE=ok; next_day > /dev/null; disks ONE=ok TWO=fails; mkdir "$hang/smart.tmp"
check "the result can't be kept" "warning" "$(now_smart 2>&1)"
check "the result can't be kept: an older one is no answer in the next run" "warning" "$(now_smart 2>&1)"
rmdir "$hang/smart.tmp"
# And the other way round: room for the result, and not for the marks. Then neither changes.
new_server ONE=ok TWO=ok; disks ONE=ok TWO=fails; touch -d '2 days ago' "$hang/smart"; before=$(state); mkdir "$hang/answered.smart.tmp"
check "the marks can't be kept" "warning" "$(now_smart 2>&1)"
check "the marks can't be kept: nor is the result" "$before" "$(state)"
check "the marks can't be kept: the next run asks again" "warning" "$(now_smart 2>&1)"
rmdir "$hang/answered.smart.tmp"

# --- random histories (tests/drive_histories.awk) ---
check "drive histories: never well while a failing one is unaccounted for" 0 "$(histories 1 "${STIX_HISTORIES:-120}")"
check "drive histories after an upgrade" 0 "$(histories 2 "${STIX_HISTORIES:-120}" upgraded)"
# Something else in the place of the marks, or of the kept result, is neither read nor waited for.
for odd in link pipe large folder; do
  new_server ONE=ok TWO=ok; rm "$hang/answered.smart"
  case "$odd" in
    link) printf -- '-\tfailed 2026-12-01\tONE\n' > "$hang/marks"; ln -s marks "$hang/answered.smart" ;;
    pipe) mkfifo "$hang/answered.smart" ;;
    large) head -c 1000001 /dev/zero > "$hang/answered.smart" ;;
    folder) mkdir "$hang/answered.smart" ;;
  esac
  disks ONE=lost TWO=ok; touch -d '2 days ago' "$hang/smart"
  # shellcheck disable=SC2016  # the inner bash's own arguments
  check "the marks are a $odd" "healthy" "$(export hang; export -f probe; timeout 60 bash -c '. "$1"; eval "$(declare -f probe)"; probe smart' x "$here/../scripts/collect_vitals.sh")"
  [ "$odd" = folder ] || check "the marks are a $odd: replaced" "- ok TWO,- seen ONE" "$(drives_noted)"
  rm -rf "$hang/answered.smart"
done
rm -rf "$hang/links" "$hang"/says.* "$hang/marks" "$hang"/answered.*
# Tools that answer, or fail, are read as before.
stub zpool 'echo "all pools are healthy"'
check "tool in time" healthy "$(probe zfs)"
# A tool that fails found nothing out: `unknown`, whatever it printed, and never `none`, 0 or `no`.
for how in 'exit 1' 'echo "Failed to connect to bus: No such file or directory" >&2; exit 1' \
  'echo "a.service loaded failed failed A"; exit 1' 'echo "Running in chroot, ignoring request." >&2' 'echo "The list failed again"'; do
  stub systemctl "$how"
  check "failed units: $how" unknown "$(probe failed_units)"
done
stub systemctl 'exit 0'
check "failed units: an empty list" none "$(probe failed_units)"
stub systemctl 'echo "a.service loaded failed failed A thing"; echo "b.mount not-found failed failed b.mount"'
check "failed units: a list" "a.service b.mount" "$(probe failed_units)"
stub systemctl 'echo "A warning" >&2; echo "a.service loaded failed failed A thing"'
check "failed units: a list beside a warning" "a.service" "$(probe failed_units)"
stub journalctl 'exit 1'
check "failed logins: the journal can't be read" unknown "$(probe failed_logins)"
check "sudo: the journal can't be read" unknown "$(probe sudo)"
stub journalctl 'echo "No journal files were found." >&2'
check "failed logins: there is no journal" unknown "$(probe failed_logins)"
check "sudo: there is no journal" unknown "$(probe sudo)"
stub journalctl 'case "$*" in *"-n 1"*) echo booted ;; esac'
check "failed logins: none in the journal" 0 "$(probe failed_logins)"
check "sudo: none in the journal" none "$(probe sudo)"
# The newest entry can be one without a text, which any user can write: the journal is there all the same.
stub journalctl 'case "$*" in *"-n 1"*"-o cat"*) echo ;; *"-n 1"*"-o json"*) echo "{\"MESSAGE\":\"\"}" ;; *"-n 1"*) exit 1 ;; esac'
check "failed logins: the newest entry has no text" 0 "$(probe failed_logins)"
check "sudo: the newest entry has no text" none "$(probe sudo)"
check "last login: the newest entry has no text" none "$(rm -f "$hang/last"; probe last_login)"
stub apt-get 'echo "E: The package lists could not be parsed" >&2; exit 100'
check "updates: apt-get fails" unknown "$(probe updates)"
stub apt-get 'echo done'
check "no updates from apt-get" no "$(probe updates)"
stub nvidia-smi 'echo "Failed to initialize NVML: error 15"; exit 15'
check "gpu: nvidia-smi fails" unknown "$(probe gpu)"
stub nvidia-smi 'echo "Failed to initialize NVML: error 15"'
check "gpu: nvidia-smi fails and ends well" unknown "$(probe gpu)"
stub nvidia-smi 'echo "00000000:01:00.0, 12"; echo "00000000:02:00.0, 34"; echo "a warning" >&2; exit 14'
check "gpu: nvidia-smi answers and ends with an error" 34 "$(probe gpu)"
stub nvidia-smi 'echo "00000000:01:00.0, 12"'
check "gpu: nvidia-smi answers" 12 "$(probe gpu)"
stub fail2ban-client 'echo "Failed to access socket path"; exit 255'
check "fail2ban: the server doesn't answer" unknown "$(probe fail2ban)"
# shellcheck disable=SC2016  # the stub's own arguments
stub fail2ban-client '[ $# -eq 1 ] && { echo "Jail list: a, b"; exit; }; [ "$2" = b ] && { echo "no such jail"; exit 255; }; echo "Currently banned: 3"'
check "fail2ban: a jail can't be asked" unknown "$(probe fail2ban)"
stub fail2ban-client 'echo "Status"'
check "fail2ban: an answer without the jails" unknown "$(probe fail2ban)"
# shellcheck disable=SC2016  # the stub's own arguments
stub fail2ban-client '[ $# -eq 1 ] && { echo "Jail list: a, b"; exit; }; [ "$2" = b ] && { echo "Status for the jail: b"; exit; }; echo "Currently banned: 3"'
check "fail2ban: a jail without its count" unknown "$(probe fail2ban)"
stub fail2ban-client 'printf "Status\n|- Number of jail:\t0\n\`- Jail list:\t\n"'
check "fail2ban: no jails" "banned 0" "$(probe fail2ban)"
# Two cards, as the driver has them, and a made-up nvidia-smi that can ask only one of them. The other one
# counts when it has told before; one that never did can be left out on purpose.
mkdir -p "$hang/cards/0000:01:00.0" "$hang/cards/0000:0a:00.0"
two() { NVIDIA_CARDS="$hang/cards" probe gpu; }
one_of_two='echo "00000000:01:00.0, 34"; echo "Unable to determine the device handle for GPU0000:0A:00.0: Unknown Error" >&2; exit 15'
rm -f "$hang/answered.gpu_util"; stub nvidia-smi "$one_of_two"
check "gpu: one of two cards has never told" 34 "$(two)"
check "gpu: nor the next time" 34 "$(two)"
stub nvidia-smi 'echo "00000000:01:00.0, 34"; echo "00000000:0A:00.0, 56"; echo "WARNING: infoROM is corrupted at gpu 0000:0A:00.0" >&2; exit 14'
check "gpu: both answer, and it ends with an error" 56 "$(two)"
stub nvidia-smi "$one_of_two"
check "gpu: one of two cards gives no answer any more" unknown "$(two)"
check "gpu: nor the next time, and it still counts" unknown "$(two)"
stub nvidia-smi 'echo "00000000:01:00.0, 34"; echo "00000000:0A:00.0, [GPU requires reset]"'
check "gpu: one of two cards has an error for its use" unknown "$(two)"
stub nvidia-smi 'echo "00000000:01:00.0, 34"; echo "00000000:0A:00.0, [N/A]"'
check "gpu: one of two cards has no use to tell" 34 "$(two)"
stub nvidia-smi "$one_of_two"; rm -r "$hang/cards/0000:0a:00.0"
check "gpu: the driver doesn't have the lost one any more" 34 "$(two)"
check "gpu: its mark is gone" "0000:01:00.0" "$(cat "$hang/answered.gpu_util")"
rm -f "$hang/answered.gpu_util"
stub nvidia-smi 'echo "00000000:01:00.0, 12"'
# journalctl leaves out a file that is cut off or damaged (real texts) and ends well. That matters only
# when the file is newer than what was found, or than the hour that is asked about.
damaged() { # WRITTEN TEXT READING: with such a file, last written then
  : > "$hang/hung"; : > "$hang/a b.journal"; touch -d "$1" "$hang/a b.journal"
  stub last 'exit 0'
  stub journalctl "echo \"${2//FILE/$hang/a b.journal}\" >&2
case \"\$*\" in *'-t sudo'*) echo '2026-12-17T22:19:58+02:00 h sudo[1]: a : COMMAND=/bin/x' ;;
  *'-t sshd-session _UID'*) echo '2026-12-17T22:19:58+02:00 h sshd[1]: x' ;; *MESSAGE*) cat '$hang/accepted' ;; esac
case \"\$*\" in *'-n 1 '*) echo booted ;; esac"
  probe "$3"
}
# The last two texts come from the source of systemd 259 and not from a real machine.
for how in "Journal file FILE is truncated, ignoring file." "Journal file FILE corrupted, ignoring file." \
  "Journal file FILE uses an unsupported feature, ignoring file." \
  "An error was encountered while opening journal file or directory FILE, ignoring file: Input/output error"; do
  check "newer, $how: logins" unknown "$(damaged '10 minutes ago' "$how" failed_logins)"
  check "it is noted" "failed_logins:journalctl" "$(HUNG_FILE="$hang/hung" probes_failed)"
  check "newer, $how: sudo" unknown "$(damaged 2026-12-17T20:30:00Z "$how" sudo)"
  check "newer, $how: last login" unknown "$(damaged 2026-12-17T20:30:00Z "$how" last_login)"
  check "older, $how: logins" 0 "$(damaged '2 hours ago' "$how" failed_logins)"
  check "older, $how: sudo" "a 2026-12-17T20:19:58Z" "$(damaged 2026-12-17T20:00:00Z "$how" sudo)"
  check "older, $how: last login" "admin 2026-12-17T20:19:58Z" \
    "$(damaged 2026-12-17T20:00:00Z "$how" last_login)"
  check "and is not noted" "" "$(HUNG_FILE="$hang/hung" probes_failed)"
done
: > "$hang/accepted"
check "no login found, and an old damaged file" unknown "$(damaged 2020-01-01T00:00:00Z "Journal file FILE corrupted, ignoring file." last_login)"
mkdir "$hang/folder"; touch -d 2020-01-01 "$hang/folder"
check "a folder of the journal can't be opened, however old" unknown \
  "$(damaged '2 hours ago' "An error was encountered while opening journal file or directory $hang/folder, ignoring file: Permission denied" failed_logins)"
rm "$hang/hung"
stub ip 'exit 1'
check "ips: ip fails" unknown "$(probe ips)"
stub ip 'exit 0'
check "ips: there are none" "" "$(probe ips)"
stub smartctl 'exit 1'
rm -f "$hang/smart"
check "smart: the drives can't be listed" "unknown, kept no" "$(probe smart), kept $(kept)"
printf 'Start-Date: 2026-12-14  08:00:00\nUpgrade: b\n' > "$hang/history.log"
check "the newer log is enough" "$(utc_iso '2026-12-14 08:00:00')" "$(probe last_upgrade)"

# --- probes_hung: which tools ran out of time in this run ---
# hung PROBE...: what the key holds after these probes, or nothing.
hung() (
  : > "$hang/hung"
  for name in "$@"; do probe "$name" > /dev/null; done
  HUNG_FILE="$hang/hung" probes_hung
)
stub zpool 'echo "all pools are healthy"'
stub systemctl 'exit 1'
check "nothing hung: no names" "" "$(hung zfs failed_units)"
stub zpool 'sleep 60'
stub journalctl 'sleep 60'
check "names in a fixed order, each once" "zpool journalctl" "$(LIMIT=4 hung zfs failed_logins sudo)"
drives a=hang b=FAILED
check "smartctl is named beside a warning" "smartctl" "$(LIMIT=4 hung smart)"
rm "$hang/apt-get"; stub apt-check 'sleep 60'
check "a tool with a path goes by its name" "apt-check" "$(LIMIT=4 hung updates)"
stub zpool 'exec yes'
check "a tool that wrote too much didn't hang" "" "$(hung zfs)"
stub zpool 'trap "" TERM; while :; do sleep 0.1; done'
check "a tool that had to be killed is named" "zpool" "$(LIMIT=4 hung zfs)"
# A stuck tool stays named while it is passed over, so its problem stays open; the process here
# is this shell.
stub zpool 'echo "all pools are healthy"'
echo "$(boot_id) $$ $(started $$) " > "$hang/stuck.zpool"
check "a stuck tool stays named" "zpool" "$(LIMIT=4 hung zfs)"
rm "$hang/hung"; probe zfs > /dev/null
check "a note after the run leaves no file" no "$([ -e "$hang/hung" ] && echo yes || echo no)"
rm "$hang/stuck.zpool"
check "and no longer once it is gone" "" "$(LIMIT=4 hung zfs)"
drives a=PASSED
echo "$(boot_id) $$ $(started $$) /dev/a -d sat" > "$hang/stuck.smartctl"
check "a stuck drive stays named" "smartctl" "$(LIMIT=4 hung smart)"
rm "$hang/stuck.smartctl"
stub_statfs 'sleep 60'
check "a disk without an answer is named" "df" "$(LIMIT=4 hung root_pct)"
rm "$hang/stat" "$hang/df"
# Killed by something else (out of memory) long before the limit: no value, but no hang.
# shellcheck disable=SC2016  # the stub's own process id
stub zpool 'kill -KILL $$'
: > "$hang/hung"
# shellcheck disable=SC2031  # PATH is for this probe only
check "a tool killed early gives unknown" unknown \
  "$(PATH="$hang:$PATH" PROBE_SECONDS=20 HUNG_FILE="$hang/hung"; probe_zfs)"
check "and is not named" "" "$(HUNG_FILE="$hang/hung" probes_hung)"

# --- probes_failed: which readings were asked for and got no answer ---
# silent PROBE...: what the key holds after these probes, or nothing.
silent() (
  : > "$hang/hung"
  for name in "$@"; do probe "$name" > /dev/null; done
  HUNG_FILE="$hang/hung" probes_failed
)
rm -f "$hang"/stuck.* "$hang/last" "$hang"/answered.*
mkdir -p "$hang/there" "$hang/pci/a" "$hang/pci/b"; : > "$hang/pci/empty"
here_is="$hang/there" gone="$hang/not_there"
stub zpool 'echo "all pools are healthy"'; stub systemctl 'exit 0'; stub ip 'exit 0'; stub nvidia-smi 'echo "00000000:01:00.0, 12"'
check "all answered: nothing is noted" "" "$(silent zfs failed_units ips gpu root_pct)"
for tool in zpool systemctl ip; do stub "$tool" 'exit 1'; done
stub_statfs 'exit 1'
check "each reading with its tool, once" "zfs:zpool failed_units:systemctl root_pct:df ips:ip" \
  "$(ZFS_MODULE=$here_is ZFS_NODE=$here_is SYSTEMD_RUN=$here_is silent zfs failed_units root_pct ips zfs)"
rm "$hang/stat" "$hang/df"
# never PROBE...: as silent, on a machine where no tool has answered before.
never() { rm -f "$hang"/answered.*; silent "$@"; }
# A tool without what it is for has nothing to say, unless it hangs, or it has answered here before.
check "zpool without ZFS in use, pools before" "zfs:zpool" "$(ZFS_MODULE=$gone silent zfs)"
check "zpool without ZFS in use" "" "$(ZFS_MODULE=$gone ZFS_NODE=$here_is never zfs)"
check "zpool in a container: no device" "" "$(ZFS_MODULE=$here_is ZFS_NODE=$gone never zfs)"
stub zpool 'echo "no pools available"'; : > "$hang/answered.zfs"; silent zfs
stub zpool 'exit 1'
check "zpool without ZFS in use, and the last pool went" "" "$(ZFS_MODULE=$gone silent zfs)"
check "systemctl where systemd doesn't run" "" "$(SYSTEMD_RUN=$gone silent failed_units)"
stub zpool 'sleep 60'
check "zpool without ZFS in use hangs" "zfs:zpool" "$(LIMIT=1 ZFS_MODULE=$gone silent zfs)"
check "and is a hung tool as well" "zpool" "$(HUNG_FILE="$hang/hung" probes_hung)"
stub nvidia-smi 'exit 9'
echo 0x8086 > "$hang/pci/a/vendor"; echo 0x030000 > "$hang/pci/a/class"
echo 0x10de > "$hang/pci/b/vendor"; echo 0x040300 > "$hang/pci/b/class"
check "nvidia-smi without a card" "" "$(PCI_DEVICES="$hang/pci" silent gpu)"
check "nvidia-smi without any PCI" "" "$(PCI_DEVICES=$gone silent gpu)"
echo 0x030200 > "$hang/pci/b/class"
# card NODE [never]: what is noted with a card in the machine, and this for the driver's device.
card() { PCI_DEVICES="$hang/pci" NVIDIA_NODE="$1" AMD_NODE="$1" "${2:-silent}" gpu; }
check "nvidia-smi with a card" "gpu_util:nvidia-smi" "$(card "$here_is" never)"
check "nvidia-smi, the driver isn't loaded" "" "$(card "$gone" never)"
# Without any tool for it: the cards that are there, and none for a virtual machine's or a console's picture.
# cards VENDOR[:DEVICE]...: the name for a machine with these, which is a container with this SIGN.
# shellcheck disable=SC2030,SC2031  # for this machine only
cards() {
  local n=0 card dir
  dir=$(mktemp -d "$hang/cards.XXXXXX")
  for card in "$@"; do
    mkdir "$dir/$((++n))"; echo "${card%:*}" > "$dir/$n/vendor"; echo 0x030000 > "$dir/$n/class"
    [ "$card" = "${card%:*}" ] || echo "${card#*:}" > "$dir/$n/device"
  done
  CONTAINER_SIGNS=("${SIGN:-$gone}") INIT_ENV="${INIT:-$gone}"
  PCI_DEVICES="$dir" NVIDIA_CARDS="${MODELS:-$hang/models}" probe gpu_card
}
check "card: Intel" Intel "$(cards 0x8086)"
check "card: one of each, and two alike" "NVIDIA, AMD, Intel" "$(cards 0x8086 0x1002 0x10de 0x1002)"
check "card: none" "" "$(cards)"
check "card: no PCI" "" "$(CONTAINER_SIGNS=("$gone") INIT_ENV=$gone; PCI_DEVICES=$gone probe gpu_card)"
for model in 0x515e 0x5969 0x5159 0x4752; do
  check "card: an old server's console, $model" "" "$(cards "0x1002:$model")"
done
check "card: a console and a real one of the same maker" AMD "$(cards 0x1002:0x515e 0x1002:0x73bf)"
check "card: the host's, in a container" "" "$(SIGN=$here_is cards 0x8086 0x10de)"
printf 'HOME=/\0container=lxc\0' > "$hang/environ"
check "card: the host's, by the first process" "" "$(INIT=$hang/environ cards 0x8086)"
for vendor in 0x1af4 0x1b36 0x1234 0x1013 0x15ad 0x1a03 0x102b; do
  check "card: only a picture, $vendor" "" "$(cards "$vendor")"
done
check "card: a real one in a virtual machine" AMD "$(cards 0x1af4 0x1002)"
mkdir -p "$hang/models/0000:01:00.0" "$hang/models/0000:02:00.0" "$hang/models/0000:03:00.0"
printf 'Model: \t\t NVIDIA RTX A2000\nIRQ:   \t\t 42\n' | tee "$hang/models/0000:01:00.0/information" > "$hang/models/0000:02:00.0/information"
check "card: the driver names it" "NVIDIA RTX A2000, Intel" "$(cards 0x8086 0x10de)"
printf 'Model: \t %0100d\n' 0 > "$hang/models/0000:03:00.0/information"
check "card: a long name" 80 "$(cards 0x10de | tr -d '\n' | wc -c)"
# A driver that never answers: a pipe that nobody writes to.
mkdir -p "$hang/silent_models/a"; mkfifo "$hang/silent_models/a/information"
: > "$hang/hung"
check "card: the driver doesn't answer" "NVIDIA, Intel" "$(LIMIT=1 MODELS=$hang/silent_models quick cards 0x8086 0x10de)"
check "card: and nothing is noted" "" "$(HUNG_FILE="$hang/hung" probes_hung)"
stub nvidia-smi 'echo "No devices were found"; exit 6'
check "nvidia-smi finds no device" "" "$(card "$here_is" never)"
for text in '[N/A]' '[Not Supported]'; do
  stub nvidia-smi "echo '00000000:01:00.0, $text'"
  check "a card that doesn't tell its use: $text" "" "$(card "$here_is" never)"
done
stub nvidia-smi 'echo "00000000:01:00.0, 12"'
check "a card that does" "" "$(card "$here_is" never)"
for text in '[N/A]' '[Not Supported]'; do
  stub nvidia-smi "echo '00000000:01:00.0, $text'"
  check "and then no more: $text" "" "$(card "$here_is")"
done
for text in 'No devices were found' 'NVIDIA-SMI has failed'; do
  stub nvidia-smi "echo '$text'; exit 9"
  check "an error after a number: $text" "gpu_util:nvidia-smi" "$(card "$gone")"
done
check "the same, and the card is gone" "" "$(PCI_DEVICES=$gone silent gpu)"
mv "$hang/nvidia-smi" "$hang/no-nvidia-smi"; echo 0x1002 > "$hang/pci/b/vendor"
stub rocm-smi 'echo "a header"'
check "rocm-smi ends well without a number" "" "$(card "$here_is" never)"
stub rocm-smi 'exit 2'
check "rocm-smi fails" "gpu_util:rocm-smi" "$(card "$here_is" never)"
check "rocm-smi, the driver isn't loaded" "" "$(card "$gone" never)"
stub rocm-smi 'echo "GPU[0] : GPU use (%): 5"; exit 2'
check "rocm-smi tells and ends with an error" "" "$(card "$here_is" never)"
check "its number counts" 5 "$(probe gpu)"
stub rocm-smi 'printf "GPU[0] : GPU use (%%): 7"'
check "rocm-smi, a last line without its end" 7 "$(probe gpu)"
stub rocm-smi 'sleep 60'
check "rocm-smi hangs: named, in one limit" "gpu_util:rocm-smi" "$(LIMIT=1 card "$gone" never)"
check "and by its own name" "rocm-smi" "$(HUNG_FILE="$hang/hung" probes_hung)"
stub rocm-smi 'exit 2'; : > "$hang/answered.gpu_util"
check "rocm-smi fails after a number" "gpu_util:rocm-smi" "$(card "$gone")"
rm "$hang/rocm-smi"; mv "$hang/no-nvidia-smi" "$hang/nvidia-smi"; rm -f "$hang"/answered.*
# After an upgrade the samples tell what has answered, and only once.
marks() { find "$hang" -name 'answered.*' -printf '%f ' | tr ' ' '\n' | sort | paste -sd' ' | sed 's/^ //; s/answered\.//g'; }
while IFS='|' read -r what lines want; do
  rm -f "$hang"/answered.*
  printf '%b' "$lines" > "$hang/history"
  STATE_DIR="$hang" answered_before
  check "after an upgrade: $what" "$want" "$(marks)"
done <<'EOF'
values|history_1_gpu_util=12\nhistory_1_zfs=not_healthy\n|gpu_util history zfs
the newest known one counts|history_10_zfs=healthy\nhistory_2_zfs=not_present\nhistory_1_zfs=unknown\n|history
broken when it came|history_1_gpu_util=unknown\nhistory_2_gpu_util=\nhistory_3_gpu_util=0\n|gpu_util history
not in use|history_1_gpu_util=not_present\nhistory_1_zfs=unknown\n|history
fail2ban|history_1_fail2ban=banned 0\n|fail2ban history
no samples||history
EOF
printf 'history_1_zfs=healthy\n' > "$hang/history"; STATE_DIR="$hang" answered_before
check "a mark that was removed stays away" "history" "$(marks)"
# Something else in the place of the samples is left alone.
for odd in link pipe large folder; do
  rm -rf "$hang"/answered.* "$hang/history"
  printf 'history_1_zfs=healthy\n' > "$hang/samples"
  case "$odd" in
    link) ln -s samples "$hang/history" ;;
    pipe) mkfifo "$hang/history" ;;
    large) { cat "$hang/samples"; head -c 1000000 /dev/zero; } > "$hang/history" ;;
    folder) mkdir "$hang/history" ;;
  esac
  # shellcheck disable=SC2016  # the inner bash's own arguments
  timeout 20 bash -c '. "$1"; STATE_DIR="$2"; answered_before' x "$here/../scripts/collect_vitals.sh" "$hang"
  check "after an upgrade: the samples are a $odd" "history" "$(marks)"
done
rm -rf "$hang/history" "$hang/samples"
rm -f "$hang"/answered.* "$hang/history"
# The journal: one that isn't there is no failure; one that can't be asked is.
stub last 'exit 0'
stub journalctl 'echo "No journal files were found." >&2'
check "there is no journal" "" "$(silent failed_logins sudo last_login)"
stub journalctl 'exit 1'
check "the journal can't be read" "failed_logins:journalctl sudo_recent:journalctl last_login:journalctl" \
  "$(silent failed_logins sudo last_login)"
# shellcheck disable=SC2016  # the stub's own arguments
stub journalctl 'case "$*" in *"-n 1"*) exit 1 ;; esac'
check "nor asked whether it has anything" "failed_logins:journalctl sudo_recent:journalctl last_login:journalctl" \
  "$(silent failed_logins sudo last_login)"
stub last 'sleep 60'
check "last hangs" "last_login:last" "$(LIMIT=1 silent last_login)"
stub smartctl 'exit 1'; rm -f "$hang/smart"
check "the drives can't be listed" "smart:smartctl" "$(silent smart)"
drives a=PASSED b=hang
check "a hung drive" "smart:smartctl" "$(LIMIT=4 silent smart)"
drives a=FAILED b=hang
check "a failed drive is an answer" "" "$(LIMIT=4 silent smart)"
stub apt-check 'exit 1'
check "apt-check fails" "updates_available:apt-check" "$(silent updates)"
rm "$hang/apt-check"; stub apt-get 'exit 100'
check "apt-get fails" "updates_available:apt-get" "$(silent updates)"
# fail2ban without an answer: its service says why.
stub fail2ban-client 'exit 255'
while IFS='|' read -r what want says; do
  stub systemctl "printf '$says'"
  check "fail2ban: $what" "$want" "$(SYSTEMD_RUN=$here_is silent fail2ban)"
done <<'EOF'
the service runs|fail2ban:fail2ban-client|ActiveState=active\nUnitFileState=enabled\n
it is starting|fail2ban:fail2ban-client|ActiveState=activating\nUnitFileState=enabled\n
it stopped|fail2ban:fail2ban-client:stopped|ActiveState=inactive\nUnitFileState=enabled\n
it failed|fail2ban:fail2ban-client:stopped|ActiveState=failed\nUnitFileState=enabled\n
it is disabled||ActiveState=inactive\nUnitFileState=disabled\n
it is masked||ActiveState=inactive\nUnitFileState=masked\n
there is no service||ActiveState=inactive\nUnitFileState=\n
nothing about it|fail2ban:fail2ban-client|
EOF
stub systemctl 'exit 1'
check "fail2ban: systemctl fails too" "fail2ban:fail2ban-client" "$(SYSTEMD_RUN=$here_is silent fail2ban)"
stub fail2ban-client 'sleep 60'; stub systemctl 'printf "ActiveState=inactive\nUnitFileState=disabled\n"'
check "fail2ban: a hang is one, whatever the service" "fail2ban:fail2ban-client" "$(LIMIT=1 SYSTEMD_RUN=$here_is silent fail2ban)"
# Without systemd: in use when it has answered before, or its server went without a clean stop.
bare() { SYSTEMD_RUN=$gone FAIL2BAN_SOCKET="$1" "${2:-silent}" fail2ban; }
stub fail2ban-client 'exit 255'
check "fail2ban without systemd, not in use" "" "$(bare "$gone" never)"
check "fail2ban without systemd, its socket is there" "fail2ban:fail2ban-client" "$(bare "$here_is" never)"
# shellcheck disable=SC2016  # the stub's own arguments
stub fail2ban-client '[ $# -eq 1 ] && { echo "Jail list: a"; exit; }; echo "Currently banned: 3"'
check "fail2ban without systemd answers" "" "$(bare "$gone" never)"
stub fail2ban-client 'exit 255'
check "and then no more" "fail2ban:fail2ban-client" "$(bare "$gone")"
stub fail2ban-client 'sleep 60'
check "fail2ban without systemd hangs" "fail2ban:fail2ban-client" "$(LIMIT=1 bare "$gone" never)"
rm -f "$hang"/answered.*
# Apps by their keys alone, and the folder. `nobody` is this user here.
mkdir -m 755 "$hang/apps.d"
app() { printf 'format: app-health/1\nstate: %s\n%b' "$2" "${3:-}" > "$hang/h_$1"; echo "health=$hang/h_$1" > "$hang/apps.d/$1"; chmod 644 "$hang/h_$1" "$hang/apps.d/$1"; }
stub runuser 'shift 3; exec "$@"'
app good ok; app odd maybe; app ill problem 'problem: x\n'
check "an app without an answer" "app_odd" "$(APPS_DIR="$hang/apps.d" silent apps)"
chmod 777 "$hang/apps.d"
check "an unsafe folder of apps" "apps_dir" "$(APPS_DIR="$hang/apps.d" silent apps)"
rm "$hang/hung"
stub zpool 'exit 1'; ZFS_MODULE=$here_is ZFS_NODE=$here_is probe zfs > /dev/null
check "nothing is noted before there is a file" no "$([ -e "$hang/hung" ] && echo yes || echo no)"
check "a sample has only what is judged" "zfs:zpool fail2ban:fail2ban-client:stopped app_odd apps_dir" \
  "$(judged_failed "ips:ip zfs:zpool last_login:last fail2ban:fail2ban-client:stopped updates_available:apt-get app_odd apps_dir")"
check "a sample without any" "" "$(judged_failed "ips:ip last_login:last")"
rm -rf "$hang"

printf '%d passed, %d failed\n' "$pass" "$fail"
[ "$fail" -eq 0 ]
