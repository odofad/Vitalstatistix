#!/bin/bash
# signal_reader.sh SIGNAL TEST REPORT: a stand-in tool that sends SIGNAL to the process reading its
# output, and writes to REPORT what it did. It must never reach anything else on the machine, as
# root least of all, so it signals only when its output is a pipe (/dev/null is the input of many
# processes) and the reader descends from the process TEST.
set -u
signal="$1" test_pid="$2" report="$3" sent=0
pipe=$(readlink "/proc/$$/fd/1")
case "$pipe" in
  pipe:*) ;;
  *) echo "refused: the output is $pipe, not a pipe" > "$report"; exit 1 ;;
esac

# descends PID: whether TEST is among its parents.
descends() {
  local pid="$1"
  while pid=$(awk '/^PPid:/ { print $2 }' "/proc/$pid/status" 2>/dev/null) && [ "${pid:-0}" -gt 1 ]; do
    [ "$pid" != "$test_pid" ] || return 0
  done
  return 1
}

for dir in /proc/[0-9]*; do
  [ "$(readlink "$dir/fd/0" 2>/dev/null)" = "$pipe" ] || continue
  if ! descends "${dir#/proc/}"; then echo "refused: the reader is not the test's own" > "$report"; exit 1; fi
  kill -s "$signal" "${dir#/proc/}" && sent=$((sent + 1))
done
echo "sent to $sent" > "$report"
sleep 0.3
