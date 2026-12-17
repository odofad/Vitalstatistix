#!/usr/bin/env bash
# Tests for the parsing functions in scripts/collect_vitals.sh.
# Feeds sample tool output to each parser; runs nothing on the system.
# Usage: bash tests/collector_test.sh

set -uo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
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

# --- kv ---
check "kv strips = newline and control chars" "sudo_recent=a COMMAND /usr/bin/apt b" \
  "$(kv sudo_recent $'a COMMAND=/usr/bin/apt\nb\x07')"

# --- one_line (phase 2 report, P2-08: scp's own error made a second stderr line) ---
check "one_line joins scp errors" "scp: Connection closed; Host key verification failed." \
  "$(one_line $'scp: Connection closed\n\nHost key verification failed.\r')"
check "one_line single line unchanged" "timed out after 60 s" "$(one_line 'timed out after 60 s')"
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
odofad   pts/0        10.8.0.5         2026-12-17T14:22:00+02:00 - 2026-12-17T15:00:00+02:00  (00:37)
reboot   system boot  6.8.0-49-generic 2026-12-16T09:00:00+02:00   still running

wtmp begins 2026-12-01T00:00:00+02:00'
check "last_login skips vitals, prints time not host" "odofad 2026-12-17T14:22:00+02:00" "$(parse_last_login <<<"$last_out")"
console='admin    tty1                          2026-12-17T09:00:00+02:00 - down                      (01:00)'
check "last_login console (no host column)" "admin 2026-12-17T09:00:00+02:00" "$(parse_last_login <<<"$console")"
check "last_login only noise" "" "$(parse_last_login <<<$'\nwtmp begins 2026-12-01T00:00:00+02:00')"

# --- parse_ssh_login (journal fallback; `last` is missing on stock 26.04) ---
ssh_journal='2026-12-17T22:20:08+02:00 sillyhub sshd-session[2100]: Accepted publickey for vitals from 10.77.0.2 port 50100 ssh2: ED25519 SHA256:abc
2026-12-17T22:19:58+02:00 sillyhub sshd-session[2090]: Accepted publickey for ubuntu from 192.168.122.1 port 50000 ssh2: ED25519 SHA256:def
2026-12-17T22:10:00+02:00 sillyhub sshd-session[2000]: Accepted password for admin from 192.168.122.1 port 49000 ssh2'
check "ssh login skips vitals, newest real user" "ubuntu 2026-12-17T22:19:58+02:00" "$(parse_ssh_login <<<"$ssh_journal")"
check "ssh login none accepted" "" "$(parse_ssh_login <<<'2026-12-17T22:00:00+02:00 h sshd-session[1]: Invalid user x from 1.2.3.4 port 1')"
check "ssh login time to UTC" "2026-12-17T20:19:58Z" "$(utc_iso 2026-12-17T22:19:58+02:00)"
check "ssh login short-iso +0200 form" "2026-12-17T20:19:58Z" "$(utc_iso 2026-12-17T22:19:58+0200)"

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
ssh_log='Invalid user admin from 198.51.100.88 port 51122
Failed password for invalid user admin from 198.51.100.88 port 51122 ssh2
Failed password for root from 198.51.100.23 port 40022 ssh2
Failed publickey for odofad from 10.8.0.5 port 52000 ssh2
Accepted publickey for odofad from 10.8.0.5 port 52001 ssh2'
check "failed logins: invalid user counted once" 3 "$(parse_failed_logins <<<"$ssh_log")"
check "failed logins: none" 0 "$(parse_failed_logins </dev/null)"

# --- parse_sudo ---
sudo_log='2026-12-17T16:11:00+0200 gw02 sudo[1200]:    admin : TTY=pts/0 ; PWD=/home/admin ; USER=root ; COMMAND=/usr/bin/apt update
2026-12-17T16:11:00+0200 gw02 sudo[1200]: pam_unix(sudo:session): session opened for user root
2026-12-17T16:14:00+0200 gw02 sudo[1300]:    admin : TTY=pts/0 ; PWD=/home/admin ; USER=root ; COMMAND=/usr/bin/echo a|b'
got=$(parse_sudo <<<"$sudo_log")
check "sudo: only commands, two records" 2 "$(awk -F'|' '{ print NF }' <<<"$got")"
check "sudo: none" "" "$(parse_sudo <<<'pam_unix(sudo:session): session opened')"

# --- parse_gpu ---
check "gpu nvidia max of all" 91 "$(parse_gpu <<<$'12\n91\n40')"
check "gpu rocm" 5 "$(parse_gpu <<<'GPU[0]          : GPU use (%): 5')"
check "gpu nothing" "" "$(parse_gpu </dev/null)"

# --- fail2ban ---
f2b_status='Status
|- Number of jail:	2
`- Jail list:	sshd, recidive'
check "jail list" $'sshd\nrecidive' "$(parse_jail_list <<<"$f2b_status")"
check "banned" 3 "$(parse_banned <<<$'Status for the jail: sshd\n`- Actions\n   |- Currently banned:\t3\n   `- Total banned:\t9')"

# --- parse_smart_health ---
check "smart passed" ok "$(parse_smart_health <<<'SMART overall-health self-assessment test result: PASSED')"
check "smart sas ok" ok "$(parse_smart_health <<<'SMART Health Status: OK')"
check "smart failed" failed "$(parse_smart_health <<<'SMART overall-health self-assessment test result: FAILED!')"
check "smart no verdict" "" "$(parse_smart_health <<<'Smartctl open device: /dev/sda failed: Permission denied')"

# --- history ring ---
old=$(printf 'history_%d_load=0.%d\n' 1 1 2 2 11 11 12 12)
shifted=$(shift_history <<<"$old")
check "history shift" $'history_2_load=0.1\nhistory_3_load=0.2\nhistory_12_load=0.11' "$shifted"
check "history count" 4 "$(count_history <<<"$old")"
check "history count empty" 0 "$(printf '\n' | count_history)"

printf '%d passed, %d failed\n' "$pass" "$fail"
[ "$fail" -eq 0 ]
