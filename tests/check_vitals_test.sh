#!/usr/bin/env bash
# Regression test for tests/check_vitals.sh against the real fixtures.
# Every fixture must pass except truncated.vitals, which must fail only for
# being truncated.
# Usage: bash tests/check_vitals_test.sh

set -uo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
fail=0
for f in "$here"/fixtures/*.vitals; do
  out=$(bash "$here/check_vitals.sh" "$f"); rc=$?
  case "$(basename "$f")" in
    truncated.vitals)
      if [ "$rc" -eq 0 ] || ! grep -q 'truncated' <<<"$out" || grep -q 'outside history_count' <<<"$out"; then
        echo "FAIL truncated.vitals: want only truncation errors, got:"; echo "$out"; fail=1
      fi ;;
    *)
      if [ "$rc" -ne 0 ]; then echo "FAIL $(basename "$f"):"; echo "$out"; fail=1; fi ;;
  esac
done
# App health keys (docs/app-health.md): a good pair passes, broken ones fail.
base="$here/fixtures/healthy-resolute.vitals"
tmp=$(mktemp -d)
sed 's/^history_count=/app_magvault=problem\napp_magvault_problems=serve down|drive x failing\napps_dir=unsafe\nhistory_count=/' "$base" > "$tmp/good.vitals"
sed 's/^history_count=/app_x=ok\napp_x_problems=serve down\napp_z=maybe\napp_z_problems=none\napp_w_problems=none\nhistory_count=/' "$base" > "$tmp/bad.vitals"
if ! bash "$here/check_vitals.sh" "$tmp/good.vitals" >/dev/null; then echo "FAIL app keys: good pair rejected"; fail=1; fi
out=$(bash "$here/check_vitals.sh" "$tmp/bad.vitals")
for want in "app_x_problems must be none" "app_z: maybe" "app_w_problems has no state key"; do
  grep -q "$want" <<<"$out" || { echo "FAIL app keys: missing '$want'"; fail=1; }
done
# machine_id: optional; 32 lowercase hex digits or unknown.
sed 's/^history_count=/machine_id=0123456789abcdef0123456789abcdef\nhistory_count=/' "$base" > "$tmp/id-good.vitals"
sed 's/^history_count=/machine_id=XYZ\nhistory_count=/' "$base" > "$tmp/id-bad.vitals"
if ! bash "$here/check_vitals.sh" "$tmp/id-good.vitals" >/dev/null; then echo "FAIL machine_id: good id rejected"; fail=1; fi
grep -q "machine_id: XYZ" <<<"$(bash "$here/check_vitals.sh" "$tmp/id-bad.vitals")" || { echo "FAIL machine_id: bad id accepted"; fail=1; }
# probes_hung: optional tool names; the values a hung tool leaves are allowed.
sed 's/^history_count=/probes_hung=zpool smartctl\nhistory_count=/; s/^ips=.*/ips=unknown/; s/^last_login=.*/last_login=unknown/' "$base" > "$tmp/hung-good.vitals"
sed 's/^history_count=/probes_hung=\nhistory_count=/' "$base" > "$tmp/hung-bad.vitals"
out=$(bash "$here/check_vitals.sh" "$tmp/hung-good.vitals") || { echo "FAIL probes_hung: good file rejected: $out"; fail=1; }
grep -q "probes_hung: " <<<"$(bash "$here/check_vitals.sh" "$tmp/hung-bad.vitals")" || { echo "FAIL probes_hung: empty list accepted"; fail=1; }
# probes_failed: optional; what got no answer, and those readings are unknown.
# failed KEY VALUE [SED...]: the checker's answer for a file with this line.
failed() { local k="$1" v="$2"; shift 2; sed "$@" -e "s/^nproc=/$k=$v\n&/" "$base" > "$tmp/failed.vitals"; bash "$here/check_vitals.sh" "$tmp/failed.vitals"; }
silent=(-e 's/^zfs=.*/zfs=unknown/' -e 's/^fail2ban=.*/fail2ban=unknown/' -e 's/^history_count=/app_x=unknown\napp_x_problems=no state\n&/')
for v in none zfs:zpool 'zfs:zpool fail2ban:fail2ban-client:stopped app_x'; do
  out=$(failed probes_failed "$v" "${silent[@]}") || { echo "FAIL probes_failed=$v rejected: $out"; fail=1; }
done
for v in '' zfs 'none zfs:zpool' zfs:zpool:slow 'Zfs:zpool' root_pct:df; do
  grep -q probes_failed <<<"$(failed probes_failed "$v" "${silent[@]}")" || { echo "FAIL probes_failed=$v accepted"; fail=1; }
done
for kv in 'probes_failed zfs:zpool' 'probes_failed none' 'fail2ban banned 2' 'fail2ban not_present' 'fail2ban unknown'; do
  out=$(failed "history_1_${kv%% *}" "${kv#* }" -e '/^history_1_fail2ban=/d') || { echo "FAIL history_1 $kv rejected: $out"; fail=1; }
done
for kv in 'probes_failed ' 'fail2ban banned' 'fail2ban 2'; do
  grep -q "history_1_${kv%% *}" <<<"$(failed "history_1_${kv%% *}" "${kv#* }" -e '/^history_1_fail2ban=/d')" || { echo "FAIL history_1 $kv accepted"; fail=1; }
done
# smart_warning: optional, beside smart=warning only; a drive's words or empty, in history too.
for v in '' 'specified temperature exceeded'; do
  out=$(failed smart_warning "$v" -e 's/^smart=.*/smart=warning/') || { echo "FAIL smart_warning=$v rejected: $out"; fail=1; }
  out=$(failed history_1_smart_warning "$v" -e 's/^history_1_smart=.*/history_1_smart=warning/') || { echo "FAIL history_1_smart_warning=$v rejected: $out"; fail=1; }
done
grep -q smart_warning <<<"$(failed smart_warning hot -e 's/^smart=.*/smart=healthy/')" || { echo "FAIL smart_warning beside healthy accepted"; fail=1; }
for v in 'a|b' '12345678901234567890123456789012345678901'; do
  grep -q smart_warning <<<"$(failed smart_warning "$v" -e 's/^smart=.*/smart=warning/')" || { echo "FAIL smart_warning=$v accepted"; fail=1; }
done
# smart_last_seen: optional, beside smart=warning only and without smart_warning; a day, in history too.
out=$(failed smart_last_seen 2026-12-28 -e 's/^smart=.*/smart=warning/') || { echo "FAIL smart_last_seen rejected: $out"; fail=1; }
out=$(failed history_1_smart_last_seen 2026-12-28 -e 's/^history_1_smart=.*/history_1_smart=warning/') || { echo "FAIL history_1_smart_last_seen rejected: $out"; fail=1; }
for v in '' yesterday 2026-12-28T10:00:00Z; do
  grep -q smart_last_seen <<<"$(failed smart_last_seen "$v" -e 's/^smart=.*/smart=warning/')" || { echo "FAIL smart_last_seen=$v accepted"; fail=1; }
done
# smart_unsure: the same; one of two words.
for v in failing maybe; do
  out=$(failed smart_unsure "$v" -e 's/^smart=.*/smart=warning/') || { echo "FAIL smart_unsure=$v rejected: $out"; fail=1; }
done
out=$(failed history_1_smart_unsure maybe -e 's/^history_1_smart=.*/history_1_smart=warning/') || { echo "FAIL history_1_smart_unsure rejected: $out"; fail=1; }
grep -q smart_unsure <<<"$(failed smart_unsure yes -e 's/^smart=.*/smart=warning/')" || { echo "FAIL smart_unsure=yes accepted"; fail=1; }
grep -q smart_unsure <<<"$(failed smart_unsure maybe -e 's/^smart=.*/smart=healthy/')" || { echo "FAIL smart_unsure beside healthy accepted"; fail=1; }
grep -q smart_last_seen <<<"$(failed smart_last_seen 2026-12-28 -e 's/^smart=.*/smart=healthy/')" || { echo "FAIL smart_last_seen beside healthy accepted"; fail=1; }
grep -q smart_last_seen <<<"$(failed smart_last_seen 2026-12-28 -e 's/^smart=.*/smart=warning\nsmart_warning=hot/')" || { echo "FAIL smart_last_seen beside smart_warning accepted"; fail=1; }
# home_pct: optional; a number or unknown, in history too.
for k in home_pct history_1_home_pct; do for v in 7 unknown x; do sed "s/^root_pct=.*/&\n$k=$v/" "$base" > "$tmp/$k-$v.vitals"; done; done
for f in "$tmp"/*home_pct-{7,unknown}.vitals; do
  bash "$here/check_vitals.sh" "$f" >/dev/null || { echo "FAIL ${f##*/}: rejected"; fail=1; }
done
for k in home_pct history_1_home_pct; do
  grep -q "$k: x" <<<"$(bash "$here/check_vitals.sh" "$tmp/$k-x.vitals")" || { echo "FAIL $k: x accepted"; fail=1; }
done
# root_pct: a number, or unknown when df gave no answer in time.
for v in unknown x; do sed "s/^root_pct=.*/root_pct=$v/" "$base" > "$tmp/root-$v.vitals"; done
if ! bash "$here/check_vitals.sh" "$tmp/root-unknown.vitals" >/dev/null; then echo "FAIL root_pct: unknown rejected"; fail=1; fi
grep -q "root_pct: x" <<<"$(bash "$here/check_vitals.sh" "$tmp/root-x.vitals")" || { echo "FAIL root_pct: x accepted"; fail=1; }
# A percentage is a whole number from 0 to 100, in history too; load_pct can be more.
for k in {,history_1_}{root_pct,mem_used_pct,gpu_util,home_pct}; do for v in 0 100 101 007x -1 5.5 1000; do
  sed "/^$k=/d; s/^nproc=.*/&\n$k=$v/" "$base" > "$tmp/pct.vitals"
  out=$(bash "$here/check_vitals.sh" "$tmp/pct.vitals"); rc=$?
  case "$v" in
    0|100) [ "$rc" -eq 0 ] || { echo "FAIL $k=$v rejected: $out"; fail=1; } ;;
    *) grep -q "$k: $v" <<<"$out" || { echo "FAIL $k=$v accepted"; fail=1; } ;;
  esac
done; done
sed 's/^load_pct=.*/load_pct=250/' "$base" > "$tmp/load.vitals"
bash "$here/check_vitals.sh" "$tmp/load.vitals" >/dev/null || { echo "FAIL load_pct=250 rejected"; fail=1; }
# Web pages: a name, an address or the note "unknown", and no gap in the numbers.
# web KEYS: the checker's answer for a good file with these lines.
web() { { sed '/^end=1$/d' "$base"; printf '%s\n' "$@" end=1; } > "$tmp/web.vitals"; bash "$here/check_vitals.sh" "$tmp/web.vitals"; }
one=(web_1_name=Forgejo web_1_addr=http://10.0.0.5:3000)
out=$(web "${one[@]}" web_2_name=CUPS web_2_addr=http://localhost:631 web_2_note=local "web_3_name=Photo box" web_3_addr= web_3_note=unknown \
  web_4_name=x "web_4_addr=https://[fd00::5]:8443/a/b.c" web_4_note=hand) || { echo "FAIL web pages: good ones rejected: $out"; fail=1; }
while read -r want lines; do
  # shellcheck disable=SC2086  # one word per line of the file
  grep -q "$want" <<<"$(web "${one[@]}" $lines)" || { echo "FAIL web pages: accepted: $lines"; fail=1; }
done <<'EOF'
no.web_2 web_3_name=x web_3_addr=http://a
needs.a.name web_2_name=x
needs.a.name web_2_addr=http://a
needs.a.name web_2_note=local
unknown.key web_21_name=x web_21_addr=http://a
unknown.key web_02_name=x
unknown.key web_2_user=x
web_2_name: web_2_name= web_2_addr=http://a
web_2_name: web_2_name=123456789012345678901234567890123 web_2_addr=http://a
web_2_note: web_2_name=x web_2_addr=http://a web_2_note=open
note.unknown web_2_name=x web_2_addr=
note.unknown web_2_name=x web_2_addr=http://a web_2_note=unknown
web_2_addr: web_2_name=x web_2_addr=ftp://a
web_2_addr: web_2_name=x web_2_addr=http://ann:x@a
web_2_addr: web_2_name=x web_2_addr=http://a/?q
web_2_addr: web_2_name=x web_2_addr=http://a/#q
EOF
# How a desktop's last login came: only `ssh`, and only beside a login.
via() { sed "s/^last_login=.*/last_login=$1\nlast_login_via=$2/" "$base" > "$tmp/via.vitals"; bash "$here/check_vitals.sh" "$tmp/via.vitals"; }
via 'ann 2026-12-17T20:19:58Z' ssh > /dev/null || { echo "FAIL last_login_via rejected"; fail=1; }
via 'ann unknown' ssh > /dev/null || { echo "FAIL last_login_via rejected, time unknown"; fail=1; }
while IFS='|' read -r login how; do
  via "$login" "$how" > /dev/null && { echo "FAIL accepted: last_login=$login last_login_via=$how"; fail=1; }
done <<'EOF'
none|ssh
unknown|ssh
ann 2026-12-17T20:19:58Z|
ann 2026-12-17T20:19:58Z|telnet
EOF
# A graphics card that no tool can read: only without a use, and never empty.
while IFS='|' read -r want use card; do
  sed "s/^gpu_util=.*/gpu_util=$use\ngpu_card=$card/" "$base" > "$tmp/card.vitals"
  out=$(bash "$here/check_vitals.sh" "$tmp/card.vitals") && got=good || got=bad
  [ "$got" = "$want" ] || { echo "FAIL gpu_util=$use gpu_card=$card is $got: $out"; fail=1; }
done <<'EOF'
good|not_present|Intel
good|not_present|NVIDIA GeForce RTX 3060, Intel
bad|not_present|
bad|unknown|Intel
bad|12|Intel
EOF
# A desktop's ignored units: names, and none that counts as well.
ignored() { sed "s/^failed_units=.*/failed_units=$1\nfailed_units_ignored=$2/" "$base" > "$tmp/units.vitals"; bash "$here/check_vitals.sh" "$tmp/units.vitals"; }
ignored none a.service > /dev/null || { echo "FAIL ignored unit rejected"; fail=1; }
ignored b.service 'a.service c.timer' > /dev/null || { echo "FAIL ignored units rejected"; fail=1; }
while IFS='|' read -r units ignored; do
  ignored "$units" "$ignored" > /dev/null && { echo "FAIL accepted: failed_units=$units failed_units_ignored=$ignored"; fail=1; }
done <<'EOF'
none|
none|none
none|a.service  b.service
unknown|a.service
b.service a.service|a.service
EOF
# In history too, load_pct is a whole number.
for v in 250 x 5.5 ""; do
  sed "s/^history_1_load_pct=.*/history_1_load_pct=$v/" "$base" > "$tmp/load.vitals"
  out=$(bash "$here/check_vitals.sh" "$tmp/load.vitals"); rc=$?
  if [ "$v" = 250 ]; then [ "$rc" -eq 0 ] || { echo "FAIL history_1_load_pct=$v rejected: $out"; fail=1; }
  else grep -q "history_1_load_pct: $v" <<<"$out" || { echo "FAIL history_1_load_pct=$v accepted"; fail=1; }; fi
done
rm -rf "$tmp"

[ "$fail" -eq 0 ] && echo "check_vitals_test: all fixtures as expected"
exit "$fail"
