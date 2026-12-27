#!/bin/bash
# probe_loop.sh CALLS [COLLECTOR]: runs a probe's tool that answers at once, over and over, the
# way a run does, and counts the calls that were called hung, gave a wrong answer or took over
# SLOW_US microseconds (1 s). A fault in the waiting shows once in some thousands of calls, and
# more on one busy core: `taskset -c 0 tests/probe_loop.sh 50000`, with and without a second
# `taskset -c 0 bash -c 'while :; do :; done'` beside it.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
exec 3>&2
# shellcheck source-path=SCRIPTDIR source=../scripts/collect_vitals.sh
. "${2:-$here/../scripts/collect_vitals.sh}"
work=$(mktemp -d)
STATE_DIR=$work HUNG_FILE=$work/hung
: > "$HUNG_FILE"
trap on_exit EXIT
printf '#!/bin/sh\necho "Use%%"\necho " 42%%"\n' > "$work/df"; chmod +x "$work/df"
want=$'Use%\n 42%' calls=$1 hung=0 wrong=0 slow=0 longest=0
for ((i = 1; i <= calls; i++)); do
  began=${EPOCHREALTIME/[.,]/} rc=0
  out=$(run "$work/df") || rc=$?
  took=$((${EPOCHREALTIME/[.,]/} - began)) fault=""
  if [ -s "$HUNG_FILE" ]; then hung=$((hung + 1)) fault+=" hung"; : > "$HUNG_FILE"; fi
  if [ "$rc" -ne 0 ] || [ "$out" != "$want" ]; then wrong=$((wrong + 1)) fault+=" wrong(status $rc)"; fi
  if [ "$took" -gt "${SLOW_US:-1000000}" ]; then slow=$((slow + 1)) fault+=" slow"; fi
  [ "$took" -le "$longest" ] || longest=$took
  [ -z "$fault" ] || echo "call $i, $took us:$fault"
done
echo "$calls calls: hung $hung, wrong $wrong, slow $slow, longest $longest us, bash $BASH_VERSION"
rm -rf "$work"
