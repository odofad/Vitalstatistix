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
[ "$fail" -eq 0 ] && echo "check_vitals_test: all fixtures as expected"
exit "$fail"
