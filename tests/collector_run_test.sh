#!/usr/bin/env bash
# Test for a full collector run, with one registered app: it ends well, its EXIT trap too, and
# leaves no temp files.
# Runs the collector twice as a normal user in hub mode, entirely inside a temp
# directory. It reads the system like any run but writes nothing outside $T.
# Usage: bash tests/collector_run_test.sh   (not as root)

set -uo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
[ "$(id -u)" -ne 0 ] || { echo "run as a normal user"; exit 2; }
# What starts with SIGINT ignored can't be stopped with Ctrl-C, and neither can its children.
if [ -n "$(trap -p INT)" ]; then
  echo "SIGINT is ignored here, as for a command started in the background with &: the Ctrl-C tests can't work. Run this in the foreground."
  exit 2
fi

T=$(mktemp -d)
# What a failed test left running goes too: it has this folder in its command line.
trap 'pkill -KILL -f "$T/"; rm -rf "$T"' EXIT
mkdir "$T/out"
printf 'STIX_ROLE=hub\n' > "$T/stix"
# One registered app, owned by this user (accepted because the run is not root).
mkdir -m 755 "$T/apps.d"
printf 'format: app-health/1\nstate: problem\nproblem: demo is broken\n' > "$T/demo.health"
printf 'health=%s\nmax_age_minutes=5\n' "$T/demo.health" > "$T/apps.d/demo"
chmod 644 "$T/demo.health" "$T/apps.d/demo"
# Programs with a web page: their settings are made up, and stand-ins answer for this machine's
# own services, accounts and snaps, so that nothing of them is read here. A marker stands for the
# secrets in those files.
mkdir -p "$T/root/etc/forgejo" "$T/root/etc/stix" "$T/root/home/ann/.config/syncthing" "$T/web"
printf 'SECRET_KEY = MARKER-SECRET\n[server]\nHTTP_ADDR = 10.0.0.5\nLFS_JWT_SECRET = MARKER-SECRET\n' > "$T/root/etc/forgejo/app.ini"
printf '<configuration><gui enabled="true" tls="true">\n<address>127.0.0.1:8384</address>\n<apikey>MARKER-SECRET</apikey></gui></configuration>\n' \
  > "$T/root/home/ann/.config/syncthing/config.xml"
printf 'Photo box = http://10.0.0.9/photos\nBad = http://ann:MARKER-SECRET@10.0.0.9\n' > "$T/root/etc/stix/web_addresses"
echo 'ann:x:1000:1000::/home/ann:/bin/sh' > "$T/root/etc/passwd"
chmod 755 "$T/root" "$T/root/etc" "$T/root/etc/stix"; chmod 644 "$T/root/etc/stix/web_addresses"
stand_in() { printf '#!/bin/bash\n%s\n' "$2" > "$T/web/$1"; chmod +x "$T/web/$1"; }
stand_in systemctl "[ \"\$1\" = show ] || exec $(type -P systemctl) \"\$@\"
printf 'Id=forgejo.service\nLoadState=loaded\nUser=$(id -un)\nGroup=\n\n'"
# shellcheck disable=SC2016  # expanded by the stand-in
known='case "$3" in ann) echo "ann:x:1000:1000::/home/ann:/bin/sh" ;; *) echo "$3:x:990:990::/:/bin/sh" ;; esac'
stand_in getent "$known"
stand_in ip "case \"\$*\" in '-o addr') echo '2: eth0    inet 10.0.0.5/24 scope global eth0' ;; *) exec $(type -P ip) \"\$@\" ;; esac"
stand_in snap 'exit 1'
stand_in syncthing ''
stand_in systemd-cat "printf '%s\n' \"\$*\" >> '$T/journal'"
export PATH="$T/web:$PATH" STIX_WEB_ROOT="$T/root" STIX_WEB_LIST="$T/root/etc/stix/web_addresses"
export STIX_CONFIG="$T/stix" STIX_STATE_DIR="$T/state" STIX_HUB_DIR="$T/out" STIX_LOCK="$T/lock" STIX_APPS_DIR="$T/apps.d"

# said COMMAND...: runs it for two minutes at most, then gives what it said. Through a file: a process that
# is left behind and holds a pipe would keep this test waiting.
said() {
  local rc=0
  timeout -k 5 120 "$@" > "$T/said" 2>&1 || rc=$?
  cat "$T/said"
  return "$rc"
}

fail=0
check() { if [ "$2" = "$3" ]; then :; else fail=1; printf 'FAIL %s\n  want: %q\n  got:  %q\n' "$1" "$2" "$3"; fi; }

for i in 1 2; do
  output=$(said bash "$here/../scripts/collect_vitals.sh" 2>&1); rc=$?
  check "run $i exit code" 0 "$rc"
  check "run $i prints nothing" "" "$output"
  [ "$i" -eq 1 ] && sleep 1.1
done

file="$T/out/$(hostname -s).vitals"
check "file written" yes "$([ -f "$file" ] && echo yes || echo no)"
check "file passes check_vitals" "OK $file" "$(bash "$here/check_vitals.sh" "$file")"
check "history_count after two runs" "history_count=1" "$(grep '^history_count=' "$file")"
check "app health keys" $'app_demo=problem\napp_demo_problems=demo is broken' "$(grep '^app_demo' "$file")"
check "web pages" "web_1_name=Forgejo
web_1_addr=http://10.0.0.5:3000
web_2_name=Syncthing (ann)
web_2_addr=https://127.0.0.1:8384
web_2_note=local
web_3_name=Photo box
web_3_addr=http://10.0.0.9/photos
web_3_note=hand" "$(grep '^web_' "$file")"
check "a bad line of the own list: in the journal, once in two runs" \
  "-t stix -p warning printf %s\\n $STIX_WEB_LIST: line 2: address with a user name or password" "$(cat "$T/journal")"
check "no secret in the file, the state or the journal" "" "$(grep -rl MARKER-SECRET "$T/out" "$T/state" "$T/journal")"
check "no temp files left" "" "$(find "$T/state" -name 'out.*' -o -name 'history.tmp')"
check "no hidden temp in hub dir" "" "$(find "$T/out" -name '.*.tmp')"
check "no temp left beside the hub dir" "" "$(find "$T" -maxdepth 1 -name '.*.tmp')"
# The temp file is written in the folder above the hub dir, never inside it.
# shellcheck disable=SC2016  # the pattern is the script's own text, not to be expanded
check "temp written above the hub dir" yes "$(grep -q 'tmp="${HUB_DIR%/\*}/' "$here/../scripts/collect_vitals.sh" && echo yes || echo no)"

# Things in the state folder that no run made, with names it clears: never a reason to stop.
mkdir "$T/state/out.abcdef"; : > "$T/state/out.ghijkl"
output=$(said bash "$here/../scripts/collect_vitals.sh" 2>&1); rc=$?
check "a folder named like a temp file" "0, " "$rc, $output"
check "a temp file beside it is still cleared" no "$([ -e "$T/state/out.ghijkl" ] && echo yes || echo no)"
rmdir "$T/state/out.abcdef"

# A tool that hangs is named in the file, only in that run. The limit is cut to 2 seconds.
check "no probes_hung key when all answered" "" "$(grep '^probes_hung=' "$file")"
mkdir "$T/bin"; printf '#!/bin/sh\nsleep 30\n' > "$T/bin/zpool"; chmod +x "$T/bin/zpool"
# shellcheck disable=SC2016  # expanded by the inner shell
PATH="$T/bin:$PATH" said bash -c '. "$1"; PROBE_SECONDS=2 PROBE_GRACE=1; main' _ "$here/../scripts/collect_vitals.sh"
check "hung tool: the run ends well" "OK $file" "$(bash "$here/check_vitals.sh" "$file")"
check "hung tool: the value" "zfs=unknown" "$(grep '^zfs=' "$file")"
check "hung tool: named" yes "$(grep -qE '^probes_hung=([a-z0-9-]+ )*zpool( |$)' "$file" && echo yes || echo no)"
check "no list left behind" "" "$(find "$T/state" -name 'out.*' -o -name 'hung*')"
# A search for web pages that hangs: no CHECK, the run ends well and prints nothing.
stand_in getent 'sleep 30'
# shellcheck disable=SC2016  # expanded by the inner shell
output=$(said bash -c '. "$1"; PROBE_GRACE=1; main' _ "$here/../scripts/collect_vitals.sh" 2>&1)
check "hung web search: prints nothing" "" "$output"
check "hung web search: the run ends well" "OK $file" "$(bash "$here/check_vitals.sh" "$file")"
check "hung web search: what hung is unknown, the rest stays" "Forgejo Syncthing (ann) unknown Photo box" \
  "$(sed -n 's/^web_[0-9]*_name=//p; s/^web_2_note=//p' "$file" | paste -sd ' ')"
check "hung web search: not named" "" "$(grep '^probes_hung=' "$file")"
# A helper in that search that gets no turn: the report goes out all the same, without what it was for.
stand_in tr "case \"\$*\" in *000) kill -STOP \$\$ ;; esac; exec $(type -P tr) \"\$@\""
# shellcheck disable=SC2016  # expanded by the inner shell
output=$(said bash -c '. "$1"; WEB_SECONDS=4 WEB_HOMES_SECONDS=1 WEB_ENDING_SECONDS=1; main' _ "$here/../scripts/collect_vitals.sh" 2>&1)
check "stalled web search: prints nothing" "" "$output"
check "stalled web search: the run ends well" "OK $file" "$(bash "$here/check_vitals.sh" "$file")"
check "stalled web search: what wasn't reached is unknown" "Syncthing unknown" "$(sed -n 's/^web_[0-9]*_name=//p; s/^web_1_note=//p' "$file" | paste -sd ' ')"
check "stalled web search: nothing is left" "" "$(find "$T/state" -name 'out.*'; pgrep -f "$T/web/tr")"
rm "$T/web/tr"
stand_in getent 'exit 0'
# Ctrl-C while a tool hangs: the tool goes too, and the lock is free. `sudo` hangs in the
# second journalctl.
# there PID: that process or one in its group. What the search for web pages starts beside its tools
# has no group of its own.
there() { pgrep -g "$1" >/dev/null || kill -0 "$1" 2>/dev/null; }
# hung_in SIGNAL TOOL [ARGUMENTS]: INT goes to the whole group, as from a terminal, TERM to the run alone.
hung_in() {
  local signal="$1" tool="$2" when="${3:-*}" pid run to
  rm -f "$T/bin"/* "$T/pid"
  printf '#!/bin/bash\ncase "$*" in %s) echo $$ > "%s"; trap "" TERM; sleep 60 & wait; sleep 60 ;; esac\n' "$when" "$T/pid" > "$T/bin/$tool"
  chmod +x "$T/bin/$tool"
  # Job control, so that the run is a group of its own that heeds INT, as in a terminal.
  set -m
  PATH="$T/bin:$PATH" bash "$here/../scripts/collect_vitals.sh" >/dev/null 2>&1 & run=$!
  set +m
  for _ in $(seq 100); do [ -s "$T/pid" ] && break; sleep 0.1; done
  pid=$(cat "$T/pid") || { echo "never ran"; kill -KILL -- "-$run"; return; }
  sleep 0.3
  to="$run"; [ "$signal" != INT ] || to="-$run"
  kill -s "$signal" -- "$to"
  for _ in $(seq 50); do there "$pid" || break; sleep 0.1; done
  if there "$pid"; then echo "tool left"; kill -KILL -- "-$pid"; else echo "tool gone"; fi
  for _ in $(seq 50); do flock -n "$T/lock" true && break; sleep 0.1; done
  flock -n "$T/lock" true && echo "lock free" || echo "lock held"
  for _ in $(seq 50); do kill -0 "$run" 2>/dev/null || break; sleep 0.1; done
  kill -0 "$run" 2>/dev/null && { echo "run goes on"; kill -KILL -- "-$run"; }
  wait "$run" 2>/dev/null
}
for place in "df" "zpool" "systemctl" "journalctl *sudo*" "last" "tr *000"; do
  read -r tool when <<<"$place"
  check "Ctrl-C in $place" $'tool gone\nlock free' "$(hung_in INT "$tool" "$when" 2>/dev/null)"
done
# Tools and helpers of the search for web pages, which has a process group of its own.
# shellcheck disable=SC1003  # a pattern with a space
for place in 'dd' 'ip -o\ addr' 'tr *000'; do
  read -r tool when <<<"$place"
  for signal in INT TERM; do
    check "$signal in the web search, in $place" $'tool gone\nlock free' "$(hung_in "$signal" "$tool" "$when" 2>/dev/null)"
  done
done
# A run killed while it writes leaves its file; the next one clears it.
touch "$T/state/out.abc123"
bash "$here/../scripts/collect_vitals.sh" >/dev/null 2>&1
check "an old temp file is cleared" "" "$(find "$T/state" -name 'out.*')"

# A server and a desktop report alike, each to its own account on the hub.
stand_in scp "printf '%s\n' \"\${@: -1}\" >> '$T/sent'"
touch "$T/node_key"
for role in node desktop 'desktop STIX_HUB_USER=other' 'desktop STIX_HUB_USER='; do
  printf 'STIX_ROLE=%s\n' "$role" | tr ' ' '\n' > "$T/stix"; echo 'STIX_HUB_HOST=10.0.0.1' >> "$T/stix"
  STIX_NODE_KEY="$T/node_key" bash "$here/../scripts/collect_vitals.sh" 2>> "$T/refused"
done
host=$(hostname -s)
check "where a server and a desktop report" "vitals@10.0.0.1:/files/$host.vitals vitals-desktops@10.0.0.1:/files/$host.vitals other@10.0.0.1:/files/$host.vitals" \
  "$(paste -sd ' ' "$T/sent")"
check "an empty account is refused" "collect_vitals: bad STIX_HUB_USER in $T/stix" "$(cat "$T/refused")"
rm "$T/node_key"

# What the machine is, by its settings file. Every form that `stix setup` ever wrote, from 0.1.1 on, reads
# as before; one that can be read in two ways is refused, in one line, and nothing is sent.
settings() { printf '%b' "$1" > "$T/stix"; timeout 60 bash "$here/../scripts/collect_vitals.sh" --settings 2>&1; }
for role in node hub desktop; do
  hub=10.77.0.1; [ "$role" != hub ] || hub=""
  text="STIX_ROLE=$role\n${hub:+STIX_HUB_HOST=$hub\n}"
  check "settings: $role" "role=$role"$'\n'"hub=$hub" "$(settings "$text")"
  check "settings: $role, with more by hand" "role=$role"$'\n'"hub=$hub" "$(settings "# mine\n\n  # STIX_ROLE=other\nSTIX_HUB_USER=vitals\nLANG=C\n$text")"
  check "settings: $role, in quotes and twice the same" "role=$role"$'\n'"hub=" "$(settings "STIX_ROLE=\"$role\"\nSTIX_ROLE=$role")"
done
check "settings: nothing in the file" $'role=\nhub=' "$(settings '\n# STIX_ROLE=node\n')"
rm "$T/stix"; check "settings: no file" $'role=\nhub=' "$(timeout 60 bash "$here/../scripts/collect_vitals.sh" --settings 2>&1)"
check "settings: not from the environment" $'role=\nhub=' "$(STIX_ROLE=node STIX_HUB_HOST=a timeout 60 bash "$here/../scripts/collect_vitals.sh" --settings 2>&1)"
rm -f "$T/sent"
# refused WHAT: a run and `--settings` say one and the same line, and nothing goes out.
refused() {
  local run asked
  asked=$(timeout 60 bash "$here/../scripts/collect_vitals.sh" --settings 2>&1) && echo "settings took it"
  run=$(STIX_NODE_KEY="$T/node_key" timeout 60 bash "$here/../scripts/collect_vitals.sh" 2>&1) && echo "the run took it"
  [ "$run" = "$asked" ] || echo "differ: $run / $asked"
  [ "$(wc -l <<<"$run")" -eq 1 ] || echo "more than a line"
  [ ! -e "$T/sent" ] || echo sent
  case "$run" in *"$1"*) ;; *) echo "said: $run" ;; esac
}
while IFS='|' read -r text says; do
  printf '%b' "$text" > "$T/stix"
  check "settings: refused: $text" "" "$(refused "$says")"
done <<'EOF'
STIX_ROLE=node\nSTIX_ROLE=hub\n|two roles, node and hub
STIX_ROLE=Desktop\nSTIX_HUB_HOST=10.0.0.1\n|no role in the line 'STIX_ROLE=Desktop'
export STIX_ROLE=node\n|no role in the line 'export STIX_ROLE=node'
 STIX_ROLE=node\n|no role in the line
STIX_ROLE = node\n|no role in the line
STIX_ROLE=node \n|no role in the line
STIX_ROLE=node\r\n|no role in the line 'STIX_ROLE=node'
STIX_ROLE='node'\n|no role in the line
STIX_ROLE="node\n|no role in the line
STIX_ROLE=\n|no role in the line
stix_role=node\n|no role in the line
STIX_ROLE=node\nexport STIX_ROLE=node\n|no role in the line 'export
STIX_HUB_HOST=10.0.0.1\n|settings but no STIX_ROLE
EOF
rm "$T/stix"; mkfifo "$T/stix"; check "settings: a pipe is refused, not waited for" "" "$(refused "no file that can be read")"
rm "$T/stix"; ln -s "$T/nowhere" "$T/stix"; check "settings: a link to nothing" "" "$(refused "no file that can be read")"
rm "$T/stix"; mkdir "$T/stix"; check "settings: a folder" "" "$(refused "no file that can be read")"
rmdir "$T/stix"

# No role: quiet, unless a node key is still there (settings purged, package installed
# again), which says how to fix it.
printf '' > "$T/stix"
output=$(STIX_NODE_KEY="$T/nokey" said bash "$here/../scripts/collect_vitals.sh" 2>&1); rc=$?
check "no role, no key: quiet" "0 " "$rc $output"
touch "$T/node_key"
output=$(STIX_NODE_KEY="$T/node_key" said bash "$here/../scripts/collect_vitals.sh" 2>&1); rc=$?
check "no role but a node key: exit 1" 1 "$rc"
check "no role but a node key: says to run setup" yes "$(grep -q "run 'sudo stix setup node --hub ADDR' again" <<<"$output" && echo yes || echo no)"

[ "$fail" -eq 0 ] && echo "collector_run_test: passed"
exit "$fail"
