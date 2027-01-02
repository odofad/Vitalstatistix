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
# shellcheck source-path=SCRIPTDIR source=stand_ins.sh
. "$here/stand_ins.sh"
# What a failed test left running goes too.
trap 'end_tools; rm -rf "$T"' EXIT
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
stand_in() { make_tool "$T/web/$1" "$2"; }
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
  # `timeout` is noted as a stand-in is: it leads a group of its own, with the run in it.
  bash -c "$STAND_IN_NOTES\"\$0\"; exec timeout -k 5 120 \"\$@\"" "$T/stand_ins" "$@" > "$T/said" 2>&1 || rc=$?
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
check "probes_failed is there" 1 "$(grep -c '^probes_failed=' "$file")"
check "fail2ban is in the samples" "$(grep '^fail2ban=' "$file")" "$(grep '^history_1_fail2ban=' "$file" | cut -d_ -f3-)"
mkdir "$T/bin"; make_tool "$T/bin/zpool" 'sleep 30'
# shellcheck disable=SC2016  # expanded by the inner shell
PATH="$T/bin:$PATH" said bash -c '. "$1"; PROBE_SECONDS=2 PROBE_GRACE=1; main' _ "$here/../scripts/collect_vitals.sh"
check "hung tool: the run ends well" "OK $file" "$(bash "$here/check_vitals.sh" "$file")"
check "hung tool: the value" "zfs=unknown" "$(grep '^zfs=' "$file")"
check "hung tool: named" yes "$(grep -qE '^probes_hung=([a-z0-9-]+ )*zpool( |$)' "$file" && echo yes || echo no)"
check "hung tool: its reading got no answer" yes "$(grep -qE '^probes_failed=(.* )?zfs:zpool( |$)' "$file" && echo yes || echo no)"
check "hung tool: kept in the sample" yes "$(grep -qE '^history_1_probes_failed=(.* )?zfs:zpool( |$)' "$T/state/history" && echo yes || echo no)"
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
# A time since boot that is no number: the report goes out, and doesn't make one up.
for up in 99999999999999999999.00 text ''; do
  printf '%s 1.00\n' "$up" > "$T/uptime"
  # shellcheck disable=SC2016  # expanded by the inner shell
  output=$(said bash -c '. "$1"; UPTIME="$2"; main' _ "$here/../scripts/collect_vitals.sh" "$T/uptime")
  check "uptime '$up': a report, and nothing said" "OK $file, uptime=unknown, " "$(bash "$here/check_vitals.sh" "$file"), $(grep '^uptime=' "$file"), $output"
done
# A graphics card and no tool that reads it: the report names it, and is as good as any.
if [ -z "$(type -P nvidia-smi rocm-smi)" ]; then
  mkdir -p "$T/pci/a"; echo 0x8086 > "$T/pci/a/vendor"; echo 0x030000 > "$T/pci/a/class"
  for pci in "$T/pci" "$T/no_pci"; do
    # shellcheck disable=SC2016  # expanded by the inner shell
    output=$(said bash -c '. "$1"; PCI_DEVICES="$2" CONTAINER_SIGNS=() INIT_ENV=/dev/null; main' _ "$here/../scripts/collect_vitals.sh" "$pci")
    want=$'gpu_util=not_present\ngpu_card=Intel'; [ "$pci" = "$T/pci" ] || want="gpu_util=not_present"
    check "graphics card, ${pci##*/}" "OK $file, $want, " "$(bash "$here/check_vitals.sh" "$file"), $(grep '^gpu_' "$file"), $output"
  done
fi
# Ctrl-C while a tool hangs: the tool goes too, and the lock is free. `sudo` hangs in the
# second journalctl.
# there PID: that process or one in its group. What the search for web pages starts beside its tools
# has no group of its own.
there() { pgrep -g "$1" >/dev/null || kill -0 "$1" 2>/dev/null; }
# hung_in SIGNAL TOOL [ARGUMENTS]: INT goes to the whole group, as from a terminal, TERM to the run alone.
hung_in() {
  local signal="$1" tool="$2" when="${3:-*}" pid run to
  rm -f "$T/bin"/* "$T/pid"
  make_tool "$T/bin/$tool" "case \"\$*\" in $when) echo \$\$ > '$T/pid'; trap '' TERM; sleep 60 & wait; sleep 60 ;; esac"
  # Job control, so that the run is a group of its own that heeds INT, as in a terminal.
  # The search for web pages gets more than its ten seconds: on a busy machine they can be over before the tool.
  set -m
  # shellcheck disable=SC2016  # expanded by the inner shell
  PATH="$T/bin:$PATH" bash -c '. "$1"; WEB_SECONDS=100; main' _ "$here/../scripts/collect_vitals.sh" >/dev/null 2>&1 & run=$!
  set +m
  # It gets there or ends. How soon says nothing: 5 seconds at rest, and 25 on a busy machine.
  for _ in $(seq 1200); do if [ -s "$T/pid" ] || ! kill -0 "$run" 2>/dev/null; then break; fi; sleep 0.1; done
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
for place in "stat -f*" "zpool" "systemctl" "journalctl *sudo*" "last" "tr *000"; do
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

# The state folder is full, and a probe gives no answer: one line, and all is as it was. A limit on the size of
# files stands in for that, because a really full folder needs root: nothing can be written to any file. So
# what the run says comes through a pipe, and a stand-in for `stat -f` tells that there is no room.
stand_in journalctl 'exit 1'
stand_in stat "case \"\$1\" in -f) echo 0 4096 9 9 ;; *) exec $(type -P stat) \"\$@\" ;; esac"
before=$(cat "$T/state/history" "$file")
output=$( (trap '' XFSZ; ulimit -f 0; exec timeout -k 5 120 bash "$here/../scripts/collect_vitals.sh") 2>&1); rc=$?
check "a full disk and a silent probe: one line" "1 collect_vitals: can't write $T/state/out.X: disk full" "$rc $(sed -E 's/out\.[A-Za-z0-9]{6}/out.X/' <<<"$output")"
check "a full disk: all is as before" "$before" "$(cat "$T/state/history" "$file")"
check "a full disk: no file is left" "" "$(find "$T/state" -name 'out.*' -o -name '*.tmp')"
rm "$T/web/journalctl" "$T/web/stat"
said bash "$here/../scripts/collect_vitals.sh"
check "there is room again" "OK $file" "$(bash "$here/check_vitals.sh" "$file")"

# The state folder can't be written to at all: one line of ours, and not one of a tool. A stand-in for chmod says it.
stand_in chmod "case \"\$*\" in '700 $T/state') echo \"chmod: changing permissions of '$T/state': Read-only file system\" >&2; exit 1 ;; *) exec $(type -P chmod) \"\$@\" ;; esac"
output=$(said bash "$here/../scripts/collect_vitals.sh"); rc=$?
check "a read-only state folder: one line" "1 collect_vitals: can't write in $T/state: Read-only file system" "$rc $output"
rm "$T/web/chmod"

# A folder with the name of the hub's own report: an error, not a report that lies in it unseen.
mv "$file" "$T/kept"; mkdir "$file"
output=$(said bash "$here/../scripts/collect_vitals.sh" 2>&1); rc=$?
check "a folder in the place of the report" "1 collect_vitals: $file is a folder, not a file; remove it" "$rc $output"
check "nothing went into it" "" "$(ls -A "$file"; find "$T" -maxdepth 1 -name '.*.tmp')"
rmdir "$file"; ln -s "$T/web" "$file"
said bash "$here/../scripts/collect_vitals.sh"
check "a link to a folder is replaced" yes "$([ -f "$file" ] && [ ! -L "$file" ] && echo yes || echo no)"
rm "$T/kept"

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
check "an empty account is refused" "collect_vitals: bad STIX_HUB_USER '' in $T/stix; it must be an account on the hub, or take the line out; nothing was sent" "$(cat "$T/refused")"

# What the machine is, by its settings file: a file that 0.1.5 reported with goes on reporting, to the
# same place. This is how 0.1.5 read it.
read_by_015() (
  STIX_ROLE="" STIX_HUB_HOST="" STIX_HUB_USER=vitals
  while IFS='=' read -r k v; do
    v="${v%\"}"; v="${v#\"}"
    case "$k" in
      STIX_ROLE) STIX_ROLE="$v" ;;
      STIX_HUB_HOST) STIX_HUB_HOST="$v" ;;
      STIX_HUB_USER) STIX_HUB_USER="$v" ;;
    esac
  done < <(grep -E '^STIX_[A-Z_]+=' "$1")
  printf '%s %s@%s\n' "$STIX_ROLE" "$STIX_HUB_USER" "$STIX_HUB_HOST"
)
asked() { timeout 60 bash "$here/../scripts/collect_vitals.sh" --settings 2>&1; }
settings() { printf '%b' "$1" > "$T/stix"; asked; }
# A run with the settings as they are: what it says, then where the report went.
deliver() {
  rm -f "$T/sent"
  STIX_NODE_KEY="$T/node_key" said bash "$here/../scripts/collect_vitals.sh"
  [ ! -e "$T/sent" ] || cat "$T/sent"
}
rm -f "$T/journal"
hub='STIX_HUB_HOST=10.0.0.1\n'
while IFS='|' read -r what text role; do
  printf '%b' "$text" > "$T/stix"
  check "0.1.5 reports with $what" "$role vitals@10.0.0.1" "$(read_by_015 "$T/stix")"
  check "so does this version: $what" "vitals@10.0.0.1:/files/$host.vitals" "$(deliver)"
  check "setup sees the same: $what" "role=$role"$'\n'"hub=10.0.0.1" "$(asked | grep -v '^roles=')"
done <<EOF
what setup writes|STIX_ROLE=node\n$hub|node
lines of its own|# mine\n\n  # STIX_ROLE=other\nLANG=C\nSTIX_ROLE=node\n$hub|node
an export of the names|STIX_ROLE=node\n${hub}export STIX_ROLE STIX_HUB_HOST\n|node
the old role above the new|STIX_ROLE=hub\nSTIX_ROLE=node\n$hub|node
other names with it in them|OLD_STIX_ROLE=hub\nSTIX_ROLE=node\nSTIX_ROLE_NOTE=a server\n$hub|node
a note without #|STIX_ROLE is node here, was STIX_ROLE=hub\nSTIX_ROLE=node\n$hub|node
an empty role above|STIX_ROLE=\nSTIX_ROLE=node\n$hub|node
no quote at the end|STIX_ROLE="node\nSTIX_HUB_HOST="10.0.0.1\n|node
no quote at the start|STIX_ROLE=node"\nSTIX_HUB_HOST=10.0.0.1"\n|node
quotes|STIX_ROLE="node"\nSTIX_HUB_HOST="10.0.0.1"\n|node
a role that isn't read beside it|export STIX_ROLE=hub\n STIX_ROLE=hub\nSTIX_ROLE=node\n$hub|node
no line end at the end|${hub}STIX_ROLE=node|node
EOF
check "nothing of it in the journal" "" "$(grep -s "$T/stix" "$T/journal")"
# 0.1.5 had no desktops; the hub's own file goes nowhere.
check "settings: desktop" $'role=desktop\nhub=10.0.0.1' "$(settings "STIX_ROLE=desktop\n$hub")"
check "settings: hub, as Windows ends the lines that it doesn't use" $'role=hub\nhub=x\r' "$(settings 'STIX_ROLE=hub\nSTIX_HUB_HOST=x\r\n')"
check "settings: how many roles, for setup" $'role=node\nhub=10.0.0.1\nroles=2' "$(settings "STIX_ROLE=node\nSTIX_ROLE=node\n$hub")"
# No role: as if it wasn't set up.
while IFS='|' read -r what text; do
  printf '%b' "$text" > "$T/stix"
  check "settings: no role: $what" "role=" "$(asked | grep -v '^hub=\|^roles=')"
  check "no role, no key: quiet: $what" "" "$(STIX_NODE_KEY="$T/nokey" said bash "$here/../scripts/collect_vitals.sh")"
done <<EOF
nothing|
only notes|\n# STIX_ROLE=node\n
other settings|$hub
an empty one|STIX_ROLE=\n$hub
an empty one below|STIX_ROLE=node\nSTIX_ROLE=""\n$hub
only its name|export STIX_ROLE\nSTIX_ROLE_NOTE=node\nOLD_STIX_ROLE=node\n
Windows line ends elsewhere|STIX_HUB_HOST=10.0.0.1\r\n
EOF
rm "$T/stix"; check "settings: no file" $'role=\nhub=' "$(asked)"
ln -s /dev/null "$T/stix"; check "settings: a link to /dev/null" $'role=\nhub=' "$(asked)"; rm "$T/stix"
check "settings: not from the environment" $'role=\nhub=' "$(STIX_ROLE=node STIX_HUB_HOST=a asked)"

# refused WHAT [run]: a run and `--settings` say one and the same line, which in a run ends with "nothing
# was sent", and nothing goes out. The journal has it from the first of two runs. With "run" only a run
# says it, because setup puts that right.
refused() {
  local run asked
  rm -f "$T/journal" "$T/sent" "$T/state/settings"
  if asked=$(asked); then [ -n "${2:-}" ] || echo "settings took it"; elif [ -n "${2:-}" ]; then echo "settings refused it"; fi
  [ ! -e "$T/journal" ] || echo "a question is in the journal"
  for _ in 1 2; do run=$(STIX_NODE_KEY="$T/node_key" timeout 60 bash "$here/../scripts/collect_vitals.sh" 2>&1) && echo "the run took it"; done
  if [ -z "${2:-}" ]; then [ "$run" = "$asked; nothing was sent" ] || echo "differ: $run / $asked"
  else case "$run" in *"; nothing was sent") ;; *) echo "doesn't say that nothing was sent" ;; esac
  fi
  [ "$(wc -l <<<"$run")" -eq 1 ] || echo "more than a line"
  [ ! -e "$T/sent" ] || echo sent
  [ "collect_vitals: $(sed 's/^-t stix -p warning printf %s.n //' "$T/journal")" = "$run" ] || echo "journal: $(cat "$T/journal")"
  case "$run" in *"$1"*) ;; *) echo "said: $run" ;; esac
}
while IFS='|' read -r text says; do
  printf '%b' "$text" > "$T/stix"
  check "settings: refused: $text" "" "$(refused "$says")"
done <<'EOF'
STIX_ROLE=Desktop\nSTIX_HUB_HOST=10.0.0.1\n|unknown STIX_ROLE 'Desktop'
STIX_ROLE=node \n|unknown STIX_ROLE 'node '
STIX_ROLE='node'\n|unknown STIX_ROLE ''node''
STIX_ROLE=node\nSTIX_ROLE=nod\n|unknown STIX_ROLE 'nod'
STIX_ROLE=node\r\nSTIX_HUB_HOST=10.0.0.1\r\n|has Windows line ends
STIX_ROLE="node"\r\n|has Windows line ends
STIX_ROLE=node\nSTIX_HUB_HOST=10.0.0.1\r\n|has Windows line ends
export STIX_ROLE=node\n|the line 'export STIX_ROLE=node' gives no role
export STIX_HUB_HOST=10.0.0.1 STIX_ROLE="node"\n|gives no role
 STIX_ROLE=node\n|the line ' STIX_ROLE=node' gives no role
STIX_ROLE = node\n|gives no role
stix_role=node\n|gives no role
\xEF\xBB\xBFSTIX_ROLE=node\n|gives no role
STIX_ROLE=\nexport STIX_ROLE=node\n|the line 'export
EOF
# Where to report to. Setup asks for that itself, so it isn't in its way. Nor is a file that isn't text:
# it shows that one, or writes it anew.
while IFS='|' read -r text says; do
  printf '%b' "$text" > "$T/stix"
  check "no place to report to: $text" "" "$(refused "$says" run)"
done <<'EOF'
STIX_ROLE=node\n|no STIX_HUB_HOST in
STIX_ROLE=desktop\nSTIX_HUB_HOST=\n|no STIX_HUB_HOST in
STIX_ROLE=node\nSTIX_HUB_HOST=-oProxyCommand=x\n|bad STIX_HUB_HOST '-oProxyCommand=x' in
STIX_ROLE=desktop\nSTIX_HUB_HOST=a b\n|bad STIX_HUB_HOST 'a b' in
STIX_ROLE=node\nSTIX_HUB_HOST=10.0.0.1\nSTIX_HUB_USER=A b\n|bad STIX_HUB_USER 'A b' in
STIX_ROLE=node\nSTIX_HUB_HOST=10.0\0.0.1\n|is not a text file (it has a zero byte in it); move it away and run setup again
STIX_ROLE=no\0de\nSTIX_HUB_HOST=10.0.0.1\n|is not a text file
\0\0\0\0|is not a text file
EOF
check "a zero byte: setup gets one line" "1 yes" "$(settings 'export STIX_ROLE=no\0de\n' | awk '/export STIX_ROLE=node. gives no role/ { ok = 1 } END { print NR, ok ? "yes" : "" }')"
check "and no other" $'role=\nhub=' "$(settings 'STIX_ROLE=no\0de\n')"
# Changed, and refused once more: told again. Put right: a report goes out.
echo 'STIX_ROLE=nod' > "$T/stix"; deliver > /dev/null
check "a changed file is told again" 2 "$(wc -l < "$T/journal")"
printf 'STIX_ROLE=node\r\nSTIX_HUB_HOST=10.0.0.1\r\n' > "$T/stix"
# shellcheck disable=SC2016  # its backticks
fix=$(asked | sed 's/.*`sudo //; s/`.*//'); bash -c "$fix"
check "what it says to run puts it right" "vitals@10.0.0.1:/files/$host.vitals" "$(deliver)"
other="$T/stix is not a regular file; move it away and run setup again"
rm "$T/stix"; mkfifo "$T/stix"; check "settings: a pipe is refused, not waited for" "" "$(refused "$other")"
rm "$T/stix"; ln -s "$T/nowhere" "$T/stix"; check "settings: a link to nothing" "" "$(refused "$other")"
rm "$T/stix"; ln -s /dev/zero "$T/stix"; check "settings: a device that never ends" "" "$(refused "$other")"
rm "$T/stix"; mkdir "$T/stix"
check "settings: a folder" "" "$(refused "$T/stix is a folder, not a file; move it away (for example to $T/stix.old) and run setup again")"
rmdir "$T/stix"
if [ "$(id -u)" -ne 0 ]; then
  echo 'STIX_ROLE=node' > "$T/stix"; chmod 200 "$T/stix"
  check "settings: a file that can't be read" "" "$(refused "$T/stix can't be read (owner and rights: $(id -un):$(id -gn) 200)")"
  rm "$T/stix"
fi

# A desktop's own list of units whose failure is no problem.
report() { STIX_NODE_KEY="$T/node_key" STIX_IGNORED_UNITS="$T/root/etc/stix/ignored_units" said bash "$here/../scripts/collect_vitals.sh"; }
role() { printf 'STIX_ROLE=%s\nSTIX_HUB_HOST=10.0.0.1\n' "$1" > "$T/stix"; }
stand_in scp "cp \"\${@: -2:1}\" '$T/got'"
stand_in systemctl "case \"\$1\" in show) exit 1 ;; esac; printf '%s\n' 'cups.service loaded failed failed CUPS' 'cups.socket loaded failed failed CUPS' 'web.service loaded failed failed Web'"
units() { grep '^failed_units' "$T/got"; }
list="$T/root/etc/stix/ignored_units"
check_list() { STIX_IGNORED_UNITS="$list" bash "$here/../scripts/collect_vitals.sh" --check-ignored-units; }
role desktop; : > "$T/journal"
check "desktop, no list: says nothing" "" "$(report)"
check "desktop, no list" "failed_units=cups.service cups.socket web.service" "$(units)"
printf '%s\n' '# the printer' cups 'web*' gone.service > "$list"; chmod 644 "$list"
check "desktop, a list: says nothing" "" "$(report; report)"
check "desktop, a list" $'failed_units=cups.socket web.service\nfailed_units_ignored=cups.service' "$(units)"
check "desktop, a list: the report is good" "OK $T/got" "$(bash "$here/check_vitals.sh" "$T/got")"
check "desktop, a list: history has what counts" "history_1_failed_units=cups.socket web.service" "$(grep '^history_1_failed_units' "$T/got")"
told="$list: line 3: a pattern; only whole names count"
check "desktop: a bad line is in the journal, once" "$told" "$(grep -F ignored_units "$T/journal" | sed 's/.*%s\\n //')"
check "desktop: and setup names it" "line 3: a pattern; only whole names count" "$(check_list)"
role node; report
check "a server doesn't read that list" "failed_units=cups.service cups.socket web.service" "$(units)"
role desktop
printf '%s\n' cups cups.socket web > "$list"; report
check "desktop, all of them ignored" $'failed_units=none\nfailed_units_ignored=cups.service cups.socket web.service' "$(units)"
check "desktop, all of them ignored: the report is good" "OK $T/got" "$(bash "$here/check_vitals.sh" "$T/got")"
chmod 666 "$list"; report
check "desktop, a list that others can write: every unit counts" "failed_units=cups.service cups.socket web.service" "$(units)"
check "desktop, a list that others can write: told" yes "$(tail -n 1 "$T/journal" | grep -q 'ignored_units: ignored: .*; every failed unit counts$' && echo yes || echo no)"
chmod 644 "$list"
stand_in systemctl "case \"\$1\" in show) exit 1 ;; esac"; report
check "desktop, nothing failed" "failed_units=none" "$(units)"
# A file that doesn't answer: every unit counts, and the report goes out.
stand_in systemctl "case \"\$1\" in show) exit 1 ;; esac; echo 'cups.service loaded failed failed CUPS'"
stand_in dd "case \"\$*\" in *ignored_units*) sleep 30 ;; esac; exec $(type -P dd) \"\$@\""
check "desktop, a list that hangs: says nothing" "" "$(report)"
check "desktop, a list that hangs" "failed_units=cups.service" "$(units)"
rm "$T/web/dd"
# As many names as fit, and the last one counts.
seq -f 'u%g' 9000 > "$list"; echo cups >> "$list"; check "a list of 9001 names fits" yes "$([ "$(stat -c %s "$list")" -lt 65536 ] && echo yes)"
report; check "desktop, a very long list" $'failed_units=none\nfailed_units_ignored=cups.service' "$(units)"
# A helper that gets no turn: every unit counts, and the journal hears of it once.
stand_in tr "case \"\$*\" in *000) kill -STOP \$\$ ;; esac; exec $(type -P tr) \"\$@\""
: > "$T/journal"
# shellcheck disable=SC2016  # expanded by the inner shell
stalled() { STIX_NODE_KEY="$T/node_key" STIX_IGNORED_UNITS="$list" said bash -c '. "$1"; WEB_ENDING_SECONDS=1; main' _ "$here/../scripts/collect_vitals.sh"; }
check "desktop, a stalled list: says nothing" "" "$(stalled; stalled)"
check "desktop, a stalled list: every unit counts" "failed_units=cups.service" "$(units)"
check "desktop, a stalled list: told once" "$list: ignored: could not be read; every failed unit counts" \
  "$(grep -F ignored_units "$T/journal" | sed 's/.*%s\\n //')"
rm "$T/web/tr"; mv "$list" "$T/list_before"

# A desktop that can't reach its hub is quiet, a server isn't, and nor is a desktop with another failure.
fails() { stand_in scp "printf '%s\r\n' $(printf '%q ' "$@") 'scp: Connection closed' >&2; exit 255"; }
fails 'ssh: connect to host 10.0.0.1 port 22: No route to host'
role desktop; output=$(report); rc=$?
check "desktop, no hub: quiet, with a status of its own" "75 " "$rc $output"
check "desktop, no hub: nothing is left" "" "$(find "$T/state" -name 'out.*')"
before=$(grep -c '^history_1_timestamp' "$T/state/history")
check "desktop, no hub: the sample is kept" 1 "$before"
# After a day without a report delivered the journal has a line, and one more a day later.
undelivered() { grep -o 'no report delivered.*' "$T/journal"; }
kept="$T/state/delivered"
# noted DAYS FROM UP [BOOT]: as it would stand there: a report last delivered that many days ago, by the
# clock, and the day counted from FROM seconds ago by the clock and UP seconds ago by the uptime, in this
# boot or in BOOT.
noted() {
  local now up; now=$(date +%s); up=$(cut -d. -f1 /proc/uptime)
  echo "$((now - $1 * 86400)) $((now - $2)) ${4:-$(cat /proc/sys/kernel/random/boot_id)} $((up - $3))" > "$kept"
}
# anew: whether what stands there now begins with this run.
anew() { [ $(($(date +%s) - $(cut -d' ' -f1 "$kept"))) -lt 120 ] && echo anew || echo "goes on"; }
: > "$T/journal"
check "desktop, no hub: less than a day" "75 " "$(report; echo "$? $(undelivered)")"
noted 3 90000 90000
since="no report delivered to the hub since $(date -d "@$(cut -d' ' -f1 "$kept")" '+%Y-%m-%d %H:%M')"
check "desktop, no hub for days: told, and only in the journal" "" "$(report)"
check "desktop, no hub for days: the line" "$since" "$(undelivered)"
check "desktop, no hub for days: under stix's name" 1 "$(grep -c '^-t stix -p warning printf .* no report delivered' "$T/journal")"
report; check "desktop, no hub for days: not in the next run" "$since goes on" "$(undelivered) $(anew)"
# clock WHAT WANT NOTED...: what a run and the next one do with that record.
clock() {
  local what="$1" want="$2"; shift 2
  noted "$@"; : > "$T/journal"; report; report
  check "desktop, no hub: $what" "$want" "$(undelivered | wc -l) $(anew)"
}
clock "a clock set ahead by days" "0 anew" 3 259200 60
clock "a clock set back by days" "0 anew" 3 60 259200
clock "a clock that drifted" "1 goes on" 3 90100 90000
clock "a delivery that is still to come" "0 anew" -2 60 60
clock "another boot, and a day that is still to begin" "0 anew" 3 -432000 60 dead-beef
clock "another boot, less than a day" "0 goes on" 3 3600 60 dead-beef
noted 3 172800 0 dead-beef; : > "$T/journal"; report
check "desktop, no hub: another boot, nothing in its first run" "0 goes on" "$(undelivered | wc -l) $(anew)"
report; report
check "desktop, no hub: another boot, then once" 1 "$(undelivered | wc -l)"
# The clock was ahead by two days at that boot, and is right by the next run.
noted 3 172800 0 dead-beef; : > "$T/journal"; report
awk '{ $1 += 172800; $2 += 172800; print }' "$kept" > "$T/noted"; cp "$T/noted" "$kept"; report; report
check "desktop, no hub: a clock that was wrong at boot" "0 anew" "$(undelivered | wc -l) $(anew)"
mkfifo "$T/state/delivered.tmp" "$T/state/history.tmp"
check "desktop: pipes in the state folder hold nothing up" "75 " "$(report; echo "$? $(undelivered)")"
rm "$T/state/delivered.tmp"
for bad in '' 'x y z 1' '1 2 3' "$(printf '9%.0s' $(seq 300))"; do
  : > "$T/journal"; echo "$bad" > "$kept"; report; report
  check "desktop, no hub: a record that is none begins anew: ${bad:0:20}" " 4" "$(undelivered) $(wc -w < "$kept")"
done
rm "$kept"; mkdir "$kept"; check "desktop, no hub: where it can't be kept nothing is told" "" "$(report; undelivered)"; rmdir "$kept"
noted 3 172800 172800; stand_in scp ':'; report; fails 'ssh: connect to host 10.0.0.1 port 22: No route to host'; : > "$T/journal"; report
check "desktop: a delivery begins the day anew" "" "$(undelivered)"
rm "$kept"
role node; output=$(report); rc=$?
check "a server keeps no such record" no "$([ -e "$kept" ] && echo yes || echo no)"
check "server, no hub: one line, as ever" "1 collect_vitals: scp to vitals@10.0.0.1 failed: ssh: connect to host 10.0.0.1 port 22: No route to host" \
  "$rc ${output%%; scp: *}"
check "server, no hub: one line" 1 "$(wc -l <<<"$output")"
fails 'vitals-desktops@10.0.0.1: Permission denied (publickey).'
role desktop; output=$(report); rc=$?
check "desktop, key refused: one line" "1 1 yes" "$rc $(wc -l <<<"$output") $(grep -q 'Permission denied' <<<"$output" && echo yes)"
rm "$T/node_key"

# No role: quiet, unless a node key is still there. Without the file (settings purged, package installed
# again) setup makes it anew. With it setup refuses, so that isn't what it says.
printf '' > "$T/stix"
output=$(STIX_NODE_KEY="$T/nokey" said bash "$here/../scripts/collect_vitals.sh" 2>&1); rc=$?
check "no role, no key: quiet" "0 " "$rc $output"
touch "$T/node_key"
names="collect_vitals: $T/stix names no role, but this machine has $T/node_key, the key of a server or a desktop; look at the file and put its STIX_ROLE= line right, or move the file away and run setup again; nothing was sent"
for text in '' '# mine\n' 'STIX_ROLE=\nSTIX_HUB_HOST=10.0.0.1\n'; do
  printf '%b' "$text" > "$T/stix"
  output=$(STIX_NODE_KEY="$T/node_key" said bash "$here/../scripts/collect_vitals.sh" 2>&1); rc=$?
  check "a node key and a file without a role: '$text'" "1 $names" "$rc $output"
done
rm "$T/stix"; ln -s /dev/null "$T/stix"
output=$(STIX_NODE_KEY="$T/node_key" said bash "$here/../scripts/collect_vitals.sh" 2>&1); rc=$?
check "a node key and a link to /dev/null" "1 $names" "$rc $output"
rm "$T/stix"
output=$(STIX_NODE_KEY="$T/node_key" said bash "$here/../scripts/collect_vitals.sh" 2>&1); rc=$?
check "a node key and no file: run setup" "1 collect_vitals: no $T/stix, but $T/node_key exists: run 'sudo stix setup node --hub ADDR' again (or setup desktop); nothing was sent" "$rc $output"

[ "$fail" -eq 0 ] && echo "collector_run_test: passed"
exit "$fail"
