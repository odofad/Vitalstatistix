#!/usr/bin/env bash
# Regression test for tests/check_vitals.sh against the real fixtures.
# Every fixture must pass except truncated.vitals, which must fail only for
# being truncated (phase 1 report: 12-sample files were wrongly rejected).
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
