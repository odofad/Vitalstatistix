#!/usr/bin/env bash
# Regression test for a full collector run (phase 1 report, P1-03: the EXIT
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
export STIX_CONFIG="$T/stix" STIX_STATE_DIR="$T/state" STIX_HUB_DIR="$T/out" STIX_LOCK="$T/lock"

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
check "no temp files left" "" "$(find "$T/state" -name 'out.*' -o -name 'history.tmp')"
check "no hidden temp in hub dir" "" "$(find "$T/out" -name '.*.tmp')"

[ "$fail" -eq 0 ] && echo "collector_run_test: passed"
exit "$fail"
