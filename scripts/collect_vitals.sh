#!/usr/bin/env bash
# collect_vitals.sh — write a plain key=value .vitals file and scp it to the hub.
# Quiet on success (for cron). Errors go to stderr.
# Uses only ordinary OS tools. See docs/PLAN.md.
#
# Vitals file format (see docs/PLAN.md for the full contract):
#   plain key=value, one field per line, no quoting, no raw newlines or = in values.
#   File name: {hostname}.vitals
#   Keys: hostname, timestamp, load, nproc, cpu_pct, mem_used_pct, root_pct,
#         uptime, ips, zfs, failed_units, last_login, failed_logins, sudo_recent,
#         last_upgrade, updates_available, gpu_util, fail2ban, smart

set -euo pipefail
LC_ALL=C

# --- config (override with env) ---
HUB_HOST="${STIX_HUB_HOST:-}"          # e.g. 10.8.0.1
HUB_USER="${STIX_HUB_USER:-vitals}"
HUB_DIR="${STIX_HUB_DIR:-/var/server-status}"
HOSTNAME_OVERRIDE="${STIX_HOSTNAME:-}"
SMART_FORCE="${STIX_SMART_FORCE:-0}"    # 1 = force daily check

# --- helpers ---
die() { echo "collect_vitals: $*" >&2; exit 1; }

# Write key=value, quoting values that contain spaces or special chars simply.
kv() {
  local key="$1" val="$2"
  # collapse newlines in value
  val="${val//$'\n'/ }"
  printf '%s=%s\n' "$key" "$val"
}

# --- gather ---
ts=$(date -u +%Y-%m-%dT%H:%M:%SZ)
host="${HOSTNAME_OVERRIDE:-$(hostname -s)}"

# load
read -r load1 _ _ < /proc/loadavg
nproc=$(nproc)
cpu_pct=$(awk -v l="$load1" -v n="$nproc" 'BEGIN{printf "%.0f", (l/n)*100}')

# memory
mem_total=$(awk '/MemTotal/{print $2}' /proc/meminfo)
mem_avail=$(awk '/MemAvailable/{print $2}' /proc/meminfo)
mem_used_pct=$(awk -v t="$mem_total" -v a="$mem_avail" 'BEGIN{printf "%.0f", ((t-a)/t)*100}')

# root disk
root_pct=$(df -P / | awk 'NR==2{gsub(/%/,"",$5); print $5}')

# uptime (human)
uptime_human=$(uptime -p | sed 's/^up //')

# IPs (IPv4, non-loopback)
ips=$(ip -4 -o addr show | awk '!/ lo /{print $4}' | cut -d/ -f1 | tr '\n' ' ' | sed 's/ *$//')

# ZFS
if command -v zpool >/dev/null 2>&1; then
  if zpool status -x >/dev/null 2>&1; then
    zfs="healthy"
  else
    zfs="not_healthy"
  fi
else
  zfs="not_present"
fi

# failed systemd units
failed_units=$(systemctl --failed --no-legend --plain 2>/dev/null | awk '{print $1}' | tr '\n' ' ' | sed 's/ *$//')
[ -z "$failed_units" ] && failed_units="none"

# last login (filter stix/vitals)
last_login=$(last -n 20 -w 2>/dev/null | awk '!/stix|vitals|reboot|wtmp/{print; exit}' | awk '{print $1" "$5" "$6" "$7}')
[ -z "$last_login" ] && last_login="none"

# failed logins in last 60 min (approx)
failed_logins=$(journalctl -u ssh -S "-60min" --no-pager 2>/dev/null | grep -c "Failed password" || true)
[ -z "$failed_logins" ] && failed_logins=0

# recent sudo (last 5)
sudo_recent=$(journalctl -t sudo -n 5 --no-pager -o short-iso 2>/dev/null | sed 's/^/  /' | tr '\n' '|' | sed 's/|$//')
[ -z "$sudo_recent" ] && sudo_recent="none"

# apt updates
last_upgrade=$(stat -c %Y /var/lib/apt/periodic/update-success-stamp 2>/dev/null || echo 0)
last_upgrade_iso=$(date -u -d "@$last_upgrade" +%Y-%m-%dT%H:%M:%SZ 2>/dev/null || echo "unknown")
updates_available="no"
if command -v apt >/dev/null 2>&1; then
  if apt list --upgradable 2>/dev/null | grep -q upgradable; then
    updates_available="yes"
  fi
fi

# GPU (optional)
gpu_util="not_present"
if command -v rocm-smi >/dev/null 2>&1; then
  gpu_util=$(rocm-smi --showuse 2>/dev/null | awk '/GPU use/{print $NF; exit}' || echo "unknown")
elif command -v nvidia-smi >/dev/null 2>&1; then
  gpu_util=$(nvidia-smi --query-gpu=utilization.gpu --format=csv,noheader,nounits 2>/dev/null | head -1 || echo "unknown")
fi

# fail2ban (optional)
fail2ban="not_present"
if command -v fail2ban-client >/dev/null 2>&1; then
  banned=$(fail2ban-client status 2>/dev/null | awk -F: '/Number of jail/{print $2}' | tr -d ' ')
  fail2ban="present banned_jails=$banned"
fi

# SMART (daily, or forced)
smart="unknown"
smart_stamp="/var/tmp/stix-smart-stamp"
do_smart=0
if [ "$SMART_FORCE" = "1" ] || [ ! -f "$smart_stamp" ] || [ "$(find "$smart_stamp" -mtime +1 2>/dev/null)" ]; then
  do_smart=1
fi
if [ "$do_smart" = "1" ] && command -v smartctl >/dev/null 2>&1; then
  # simple: any drive with failed overall-health
  if smartctl --scan 2>/dev/null | head -5 | while read -r dev _; do
       smartctl -H "$dev" 2>/dev/null | grep -q "FAILED"; 
     done; then
    smart="warning"
  else
    smart="healthy"
  fi
  touch "$smart_stamp" 2>/dev/null || true
elif [ -f "$smart_stamp" ]; then
  smart="healthy"   # assume previous was ok if we skip
fi

# --- write temp then rename ---
tmp=$(mktemp /tmp/vitals.XXXXXX)
{
  kv hostname "$host"
  kv timestamp "$ts"
  kv load "$load1"
  kv nproc "$nproc"
  kv cpu_pct "$cpu_pct"
  kv mem_used_pct "$mem_used_pct"
  kv root_pct "$root_pct"
  kv uptime "$uptime_human"
  kv ips "$ips"
  kv zfs "$zfs"
  kv failed_units "$failed_units"
  kv last_login "$last_login"
  kv failed_logins "$failed_logins"
  kv sudo_recent "$sudo_recent"
  kv last_upgrade "$last_upgrade_iso"
  kv updates_available "$updates_available"
  kv gpu_util "$gpu_util"
  kv fail2ban "$fail2ban"
  kv smart "$smart"
} > "$tmp"

final="/tmp/${host}.vitals"
mv -f "$tmp" "$final"

# --- deliver ---
if [ -z "$HUB_HOST" ]; then
  # local only (hub itself or test)
  echo "wrote $final (no HUB_HOST set)" >&2
  exit 0
fi

# scp as the shared vitals user
scp -q -o StrictHostKeyChecking=accept-new -o BatchMode=yes \
  "$final" "${HUB_USER}@${HUB_HOST}:${HUB_DIR}/${host}.vitals" \
  || die "scp to ${HUB_USER}@${HUB_HOST}:${HUB_DIR} failed"

rm -f "$final"
exit 0
