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
export LC_ALL=C

# --- config (override with env) ---
HUB_HOST="${STIX_HUB_HOST:-}"          # e.g. 10.8.0.1; empty = local write
HUB_USER="${STIX_HUB_USER:-vitals}"
HUB_DIR="${STIX_HUB_DIR:-/var/server-status}"
HOSTNAME_OVERRIDE="${STIX_HOSTNAME:-}"
SMART_FORCE="${STIX_SMART_FORCE:-0}"    # 1 = force daily check

# --- helpers ---
die() { echo "collect_vitals: $*" >&2; exit 1; }

# Sanitise a value: collapse newlines, strip = and control chars.
kv() {
  local key="$1" val="$2"
  val="${val//$'\n'/ }"
  val="${val//=/ }"
  val=$(printf '%s' "$val" | tr -d '[:cntrl:]')
  printf '%s=%s\n' "$key" "$val"
}

# Safe command runner that never aborts under set -e.
run() {
  local out
  out=$( "$@" 2>/dev/null || true )
  printf '%s' "$out"
}

# --- gather ---
ts=$(date -u +%Y-%m-%dT%H:%M:%SZ)
host="${HOSTNAME_OVERRIDE:-$(hostname -s)}"

# load / cpu
load1=$(awk '{print $1; exit}' /proc/loadavg)
nproc=$(nproc)
cpu_pct=$(awk -v l="$load1" -v n="$nproc" 'BEGIN{printf "%.0f", (l/n)*100}')

# memory
mem_total=$(awk '/MemTotal/{print $2}' /proc/meminfo)
mem_avail=$(awk '/MemAvailable/{print $2}' /proc/meminfo)
mem_used_pct=$(awk -v t="$mem_total" -v a="$mem_avail" 'BEGIN{printf "%.0f", ((t-a)/t)*100}')

# root disk
root_pct=$(df -P / | awk 'NR==2{gsub(/%/,"",$5); print $5}')

# uptime (simple days/hours from /proc/uptime)
uptime_secs=$(awk '{print int($1)}' /proc/uptime)
uptime_d=$((uptime_secs / 86400))
uptime_h=$(((uptime_secs % 86400) / 3600))
uptime_human="${uptime_d}d ${uptime_h}h"

# IPs (IPv4, non-loopback, non-docker; prefer wg if present)
ips=$(ip -4 -o addr show | awk '!/ lo / && !/docker/ && !/br-/ {print $4}' | cut -d/ -f1 | tr '\n' ' ' | sed 's/ *$//')

# ZFS — check output text, not exit code
zfs="not_present"
if command -v zpool >/dev/null 2>&1; then
  zfs_out=$(run zpool status -x)
  if echo "$zfs_out" | grep -q "all pools are healthy"; then
    zfs="healthy"
  else
    zfs="not_healthy"
  fi
fi

# failed systemd units
failed_units=$(run systemctl --failed --no-legend --plain | awk '{print $1}' | tr '\n' ' ' | sed 's/ *$//')
[ -z "$failed_units" ] && failed_units="none"

# last login (filter stix/vitals exactly on user field)
last_login=$(run last -n 30 -w --time-format iso | awk '$1 != "stix" && $1 != "vitals" && $1 != "reboot" && $1 != "wtmp" {print $1, $3; exit}')
[ -z "$last_login" ] && last_login="none"

# failed logins in last 60 min
failed_logins=$(run journalctl -u ssh -S "-60min" --no-pager | grep -cE "Failed password|Invalid user|authentication failure" || true)
[ -z "$failed_logins" ] && failed_logins=0

# recent sudo (last 5, sanitised)
sudo_recent=$(run journalctl -t sudo -n 5 --no-pager -o short-iso | sed 's/^/  /' | tr '\n' '|' | sed 's/|$//')
[ -z "$sudo_recent" ] && sudo_recent="none"

# apt updates
last_upgrade_iso="unknown"
if [ -f /var/log/apt/history.log ]; then
  last_upgrade_iso=$(run awk '/Start-Date:/{d=$2" "$3} END{print d}' /var/log/apt/history.log | date -u -f - +%Y-%m-%dT%H:%M:%SZ 2>/dev/null || echo "unknown")
fi
updates_available="no"
if command -v apt >/dev/null 2>&1; then
  if run apt list --upgradable | grep -q upgradable; then
    updates_available="yes"
  fi
fi

# GPU (optional)
gpu_util="not_present"
if command -v rocm-smi >/dev/null 2>&1; then
  gpu_util=$(run rocm-smi --showuse | awk '/GPU use/{print $NF; exit}')
  [ -z "$gpu_util" ] && gpu_util="unknown"
elif command -v nvidia-smi >/dev/null 2>&1; then
  gpu_util=$(run nvidia-smi --query-gpu=utilization.gpu --format=csv,noheader,nounits | head -1)
  [ -z "$gpu_util" ] && gpu_util="unknown"
fi

# fail2ban (optional, sum banned IPs)
fail2ban="not_present"
if command -v fail2ban-client >/dev/null 2>&1; then
  banned=0
  while read -r jail; do
    [ -z "$jail" ] && continue
    n=$(run fail2ban-client status "$jail" | awk -F: '/Currently banned/{print $2}' | tr -d ' ')
    banned=$((banned + ${n:-0}))
  done < <(run fail2ban-client status | awk -F: '/Jail list/{print $2}' | tr ',' '\n')
  fail2ban="present banned=$banned"
fi

# SMART (daily or forced). Track flag; unknown without root.
smart="unknown"
smart_stamp="/var/tmp/stix-smart-stamp"
smart_result="/var/tmp/stix-smart-result"
do_smart=0
if [ "$SMART_FORCE" = "1" ] || [ ! -f "$smart_stamp" ] || [ "$(find "$smart_stamp" -mmin +1440 2>/dev/null)" ]; then
  do_smart=1
fi
if [ "$do_smart" = "1" ] && command -v smartctl >/dev/null 2>&1; then
  if [ "$(id -u)" -eq 0 ]; then
    smart="healthy"
    while read -r dev _; do
      [ -z "$dev" ] && continue
      if run smartctl -H "$dev" | grep -q "FAILED"; then
        smart="warning"
        break
      fi
    done < <(run smartctl --scan)
    echo "$smart" > "$smart_result" 2>/dev/null || true
    touch "$smart_stamp" 2>/dev/null || true
  else
    smart="unknown"
  fi
elif [ -f "$smart_result" ]; then
  smart=$(cat "$smart_result" 2>/dev/null || echo "unknown")
fi

# --- write temp then rename ---
tmp=$(mktemp /tmp/vitals.XXXXXX)
trap 'rm -f "$tmp"' EXIT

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
trap - EXIT

# --- deliver ---
if [ -z "$HUB_HOST" ]; then
  # local mode: write into HUB_DIR (hub itself or test)
  mkdir -p "$HUB_DIR" 2>/dev/null || true
  mv -f "$final" "${HUB_DIR}/${host}.vitals" 2>/dev/null || cp -f "$final" "${HUB_DIR}/${host}.vitals"
  exit 0
fi

# scp as the shared vitals user
scp -q -o StrictHostKeyChecking=accept-new -o BatchMode=yes -o ConnectTimeout=10 \
  "$final" "${HUB_USER}@${HUB_HOST}:${HUB_DIR}/${host}.vitals" \
  || die "scp to ${HUB_USER}@${HUB_HOST}:${HUB_DIR} failed"

rm -f "$final"
exit 0
