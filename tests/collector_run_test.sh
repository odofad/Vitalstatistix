#!/usr/bin/env bash
# Regression test for a full collector run, with one registered app (phase 1 report, P1-03: the EXIT
# trap failed with "out: unbound variable", runs ended rc=1 and left temp files).
# Runs the collector twice as a normal user in hub mode, entirely inside a temp
# directory. It reads the system like any run but writes nothing outside $T.
# Usage: bash tests/collector_run_test.sh   (not as root)

set -uo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
[ "$(id -u)" -ne 0 ] || { echo "run as a normal user"; exit 2; }

T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
mkdir "$T/out"
printf 'STIX_ROLE=hub\n' > "$T/stix"
# One registered app, owned by this user (accepted because the run is not root).
mkdir -m 755 "$T/apps.d"
printf 'format: app-health/1\nstate: problem\nproblem: demo is broken\n' > "$T/demo.health"
printf 'health=%s\nmax_age_minutes=5\n' "$T/demo.health" > "$T/apps.d/demo"
chmod 644 "$T/demo.health" "$T/apps.d/demo"
export STIX_CONFIG="$T/stix" STIX_STATE_DIR="$T/state" STIX_HUB_DIR="$T/out" STIX_LOCK="$T/lock" STIX_APPS_DIR="$T/apps.d"

fail=0
check() { if [ "$2" = "$3" ]; then :; else fail=1; printf 'FAIL %s\n  want: %q\n  got:  %q\n' "$1" "$2" "$3"; fi; }

for i in 1 2; do
  output=$(bash "$here/../scripts/collect_vitals.sh" 2>&1); rc=$?
  check "run $i exit code" 0 "$rc"
  check "run $i prints nothing" "" "$output"
  [ "$i" -eq 1 ] && sleep 1.1
done

file="$T/out/$(hostname -s).vitals"
check "file written" yes "$([ -f "$file" ] && echo yes || echo no)"
check "file passes check_vitals" "OK $file" "$(bash "$here/check_vitals.sh" "$file")"
check "history_count after two runs" "history_count=1" "$(grep '^history_count=' "$file")"
check "app health keys" $'app_demo=problem\napp_demo_problems=demo is broken' "$(grep '^app_demo' "$file")"
check "no temp files left" "" "$(find "$T/state" -name 'out.*' -o -name 'history.tmp')"
check "no hidden temp in hub dir" "" "$(find "$T/out" -name '.*.tmp')"
check "no temp left beside the hub dir" "" "$(find "$T" -maxdepth 1 -name '.*.tmp')"
# A-S1: the temp file is written in the folder above the hub dir, never inside it.
# shellcheck disable=SC2016  # the pattern is the script's own text, not to be expanded
check "temp written above the hub dir" yes "$(grep -q 'tmp="${HUB_DIR%/\*}/' "$here/../scripts/collect_vitals.sh" && echo yes || echo no)"

# A tool that hangs is named in the file, only in that run. The limit is cut to 2 seconds.
check "no probes_hung key when all answered" "" "$(grep '^probes_hung=' "$file")"
mkdir "$T/bin"; printf '#!/bin/sh\nsleep 30\n' > "$T/bin/zpool"; chmod +x "$T/bin/zpool"
# shellcheck disable=SC2016  # expanded by the inner shell
PATH="$T/bin:$PATH" bash -c '. "$1"; PROBE_SECONDS=2 PROBE_LIMIT=(-k 1 2); main' _ "$here/../scripts/collect_vitals.sh"
check "hung tool: the run ends well" "OK $file" "$(bash "$here/check_vitals.sh" "$file")"
check "hung tool: the value" "zfs=unknown" "$(grep '^zfs=' "$file")"
check "hung tool: named" yes "$(grep -qE '^probes_hung=([a-z0-9-]+ )*zpool( |$)' "$file" && echo yes || echo no)"
check "no list left behind" "" "$(find "$T/state" -name 'hung*')"

# No role: quiet, unless a node key is still there (settings purged, package installed
# again), which says how to fix it.
printf '' > "$T/stix"
output=$(STIX_NODE_KEY="$T/nokey" bash "$here/../scripts/collect_vitals.sh" 2>&1); rc=$?
check "no role, no key: quiet" "0 " "$rc $output"
touch "$T/node_key"
output=$(STIX_NODE_KEY="$T/node_key" bash "$here/../scripts/collect_vitals.sh" 2>&1); rc=$?
check "no role but a node key: exit 1" 1 "$rc"
check "no role but a node key: says to run setup" yes "$(grep -q "run 'sudo stix setup node --hub ADDR' again" <<<"$output" && echo yes || echo no)"

[ "$fail" -eq 0 ] && echo "collector_run_test: passed"
exit "$fail"
