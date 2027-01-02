#!/usr/bin/env bash
# Check one or more .vitals files against the contract in docs/PLAN.md.
# Prints "OK <file>" or one line per problem; exits 1 if any file fails.
# Usage: bash tests/check_vitals.sh FILE...

set -uo pipefail
export LC_ALL=C

check_file() {
  awk -v file="$1" '
    function bad(msg) { print file ": " msg; errors++ }
    function int_ok(v) { return v ~ /^[0-9]+$/ }
    function pct_ok(v) { return int_ok(v) && v + 0 <= 100 }
    function iso_ok(v) { return v ~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9]Z$/ }
    function oneof(v, set,   n, a, i) { n = split(set, a, " "); for (i = 1; i <= n; i++) if (v == a[i]) return 1; return 0 }

    {
      lines++; last = $0
      if (NR == 1 && $0 != "schema=1") bad("first line is not schema=1")
      if ($0 == "") { bad("blank line " NR); next }
      if ($0 ~ /[[:cntrl:]]/) bad("control character on line " NR)
      eq = index($0, "=")
      if (eq < 2) { bad("line " NR " is not key=value"); next }
      k = substr($0, 1, eq - 1); v = substr($0, eq + 1)
      if (k !~ /^[a-z0-9_]+$/) bad("bad key name on line " NR ": " k)
      if (v ~ /=/) bad("value of " k " contains =")
      if (k in val) bad("duplicate key " k)
      val[k] = v
    }

    END {
      if (lines == 0) { print file ": empty file"; exit 1 }
      if (last != "end=1") bad("last line is not end=1 (truncated?)")

      nreq = split("schema hostname nproc timestamp load load_pct mem_used_pct root_pct zfs failed_units failed_logins gpu_util smart uptime ips last_login sudo_recent last_upgrade updates_available fail2ban history_count end", req, " ")
      for (i = 1; i <= nreq; i++) if (!(req[i] in val)) bad("missing key " req[i])

      if ("hostname" in val && val["hostname"] !~ /^[A-Za-z0-9_-][A-Za-z0-9._-]*$/) bad("hostname: " val["hostname"])
      if ("timestamp" in val && !iso_ok(val["timestamp"])) bad("timestamp: " val["timestamp"])
      if ("load" in val && val["load"] !~ /^[0-9]+(\.[0-9]+)?$/) bad("load: " val["load"])
      split("nproc load_pct", ints, " ")
      for (i in ints) if ((ints[i] in val) && !int_ok(val[ints[i]])) bad(ints[i] ": " val[ints[i]])
      # Percentages, in history too. home_pct is optional.
      also["mem_used_pct"]; also["root_pct"] = also["home_pct"] = "unknown"; also["gpu_util"] = "not_present unknown"
      for (k in val) {
        pk = k; sub(/^history_[0-9]+_/, "", pk)
        if (pk == "load_pct" && k != pk && !int_ok(val[k])) bad(k ": " val[k])
        if ((pk in also) && !pct_ok(val[k]) && !oneof(val[k], also[pk])) bad(k ": " val[k])
      }
      if ("uptime" in val && val["uptime"] != "unknown" && val["uptime"] !~ /^[0-9]+d [0-9]+h$/) bad("uptime: " val["uptime"])
      if ("ips" in val && val["ips"] != "unknown" && val["ips"] !~ /^([0-9.]+( [0-9.]+)*)?$/) bad("ips: " val["ips"])
      if ("zfs" in val && !oneof(val["zfs"], "healthy not_healthy not_present unknown")) bad("zfs: " val["zfs"])
      if ("failed_units" in val && val["failed_units"] == "") bad("failed_units is empty (should be none)")
      # gpu_card: optional; the cards that no tool can read.
      if ("gpu_card" in val && (val["gpu_card"] !~ /^[ -~]+$/ || length(val["gpu_card"]) > 80 || val["gpu_util"] != "not_present")) bad("gpu_card: " val["gpu_card"])
      # failed_units_ignored: optional; names, none of them in failed_units too.
      if ("failed_units_ignored" in val) {
        if (val["failed_units_ignored"] !~ /^[^ ]+( [^ ]+)*$/ || val["failed_units_ignored"] ~ /^(none|unknown)$/) bad("failed_units_ignored: " val["failed_units_ignored"])
        if (val["failed_units"] == "unknown") bad("failed_units_ignored without failed_units")
        nu = split(val["failed_units_ignored"], ig, " ")
        for (i = 1; i <= nu; i++) if (index(" " val["failed_units"] " ", " " ig[i] " ")) bad("failed and ignored: " ig[i])
      }
      if ("last_login" in val && val["last_login"] != "none" && val["last_login"] != "unknown") {
        split(val["last_login"], ll, " ")
        if (ll[2] != "unknown" && !iso_ok(ll[2])) bad("last_login time: " val["last_login"])
      }
      # last_login_via: optional; says how that login came.
      if ("last_login_via" in val && (val["last_login_via"] != "ssh" || val["last_login"] ~ /^(none|unknown)?$/)) bad("last_login_via: " val["last_login_via"])
      if ("failed_logins" in val && !int_ok(val["failed_logins"]) && val["failed_logins"] != "unknown") bad("failed_logins: " val["failed_logins"])
      if ("last_upgrade" in val && !iso_ok(val["last_upgrade"]) && val["last_upgrade"] != "unknown") bad("last_upgrade: " val["last_upgrade"])
      if ("updates_available" in val && !oneof(val["updates_available"], "yes no unknown")) bad("updates_available: " val["updates_available"])
      if ("fail2ban" in val && val["fail2ban"] !~ /^banned [0-9]+$/ && !oneof(val["fail2ban"], "not_present unknown")) bad("fail2ban: " val["fail2ban"])
      if ("smart" in val && !oneof(val["smart"], "healthy warning not_present unknown")) bad("smart: " val["smart"])

      # smart_warning: optional, in a sample too; the words of a drive that warns while none is failing, or empty.
      for (k in val) if (k ~ /^(history_[0-9]+_)?smart_warning$/) {
        rd = k; sub(/_warning$/, "", rd)
        if (val[rd] != "warning") bad(k " without " rd "=warning")
        if (length(val[k]) > 40 || val[k] !~ /^[A-Za-z0-9 .,:\/()%+-]*$/) bad(k ": " val[k])
      }

      # smart_last_seen: optional, in a sample too; the last day of a drive that was failing and is gone.
      for (k in val) if (k ~ /^(history_[0-9]+_)?smart_last_seen$/) {
        rd = k; sub(/_last_seen$/, "", rd)
        if (val[rd] != "warning" || ((rd "_warning") in val)) bad(k " needs " rd "=warning, and no " rd "_warning")
        if (!iso_ok(val[k] "T00:00:00Z")) bad(k ": " val[k])
      }

      # smart_unsure: optional, in a sample too; one was failing, and a drive without a verdict may be that one.
      for (k in val) if (k ~ /^(history_[0-9]+_)?smart_unsure$/) {
        rd = k; sub(/_unsure$/, "", rd)
        if (val[rd] != "warning" || ((rd "_warning") in val) || ((rd "_last_seen") in val)) bad(k " needs " rd "=warning alone")
        if (!oneof(val[k], "failing maybe")) bad(k ": " val[k])
      }

      # machine_id: optional; 32 lowercase hex digits or unknown.
      if ("machine_id" in val && val["machine_id"] != "unknown" && val["machine_id"] !~ /^[0-9a-f]+$/) bad("machine_id: " val["machine_id"])
      if ("machine_id" in val && val["machine_id"] != "unknown" && length(val["machine_id"]) != 32) bad("machine_id length")
      # probes_hung: optional; tool names.
      if ("probes_hung" in val && val["probes_hung"] !~ /^[a-z0-9-]+( [a-z0-9-]+)*$/) bad("probes_hung: " val["probes_hung"])
      # probes_failed: optional; READING:TOOL, READING:TOOL:stopped, or the key of an app. The same in a sample.
      for (k in val) if (k ~ /^(history_[0-9]+_)?probes_failed$/) {
        if (val[k] == "none") continue
        ne = split(val[k], en, " ")
        if (ne == 0) bad(k " is empty")
        for (i = 1; i <= ne; i++) {
          if (en[i] !~ /^([a-z0-9_]+:[a-z0-9-]+(:stopped)?|app_[a-z0-9_]+|apps_dir)$/) bad(k ": " en[i])
          rd = en[i]; sub(/:.*/, "", rd)
          if (k == "probes_failed" && rd != "apps_dir" && val[rd] != "unknown") bad(k " names " rd ", which has a value")
        }
      }
      for (k in val) if (k ~ /^history_[0-9]+_fail2ban$/ && val[k] !~ /^banned [0-9]+$/ && !oneof(val[k], "not_present unknown")) bad(k ": " val[k])
      # App health keys (docs/app-health.md): optional, one pair per app.
      if ("apps_dir" in val && val["apps_dir"] != "unsafe") bad("apps_dir: " val["apps_dir"])
      for (k in val) {
        if (k !~ /^app_[a-z0-9_]+$/ || k ~ /_problems$/) continue
        st = val[k]; pk = k "_problems"
        if (!oneof(st, "ok problem unknown")) bad(k ": " st)
        if (!(pk in val)) { bad("missing " pk); continue }
        pv = val[pk]; nrec = split(pv, recs, "|")
        if (st == "ok" && pv != "none") bad(pk " must be none when " k "=ok")
        if (st == "problem" && (pv == "none" || nrec > 5)) bad(pk " must hold 1-5 records when " k "=problem")
        if (st == "unknown" && (pv == "none" || nrec != 1)) bad(pk " must hold one reason when " k "=unknown")
        if (pv != "none") for (r = 1; r <= nrec; r++)
          if (recs[r] == "" || length(recs[r]) > 120 || recs[r] ~ /[^ -~]/) bad(pk " record " r " is empty, too long or not ASCII")
      }
      for (k in val) if (k ~ /^app_[a-z0-9_]+_problems$/ && !(substr(k, 1, length(k) - 9) in val)) bad(k " has no state key")

      # Web pages: optional, web_1_ to web_20_ without a gap; an address, or the note "unknown".
      for (k in val) if (k ~ /^web_/) {
        n = k; sub(/^web_/, "", n); sub(/_.*/, "", n)
        if (k !~ /^web_[1-9][0-9]?_(name|addr|note)$/ || n + 0 > 20) { bad("unknown key " k); continue }
        if (!(("web_" n "_name") in val) || !(("web_" n "_addr") in val)) bad("web_" n " needs a name and an addr")
        if (n > 1 && !(("web_" n - 1 "_name") in val)) bad("no web_" n - 1 " before web_" n)
        if (k ~ /_name$/ && (val[k] == "" || length(val[k]) > 32 || val[k] ~ /[^ -~]/)) bad(k ": " val[k])
        if (k ~ /_note$/ && !oneof(val[k], "local unknown hand")) bad(k ": " val[k])
        if (k ~ /_addr$/) {
          if ((val[k] == "") != (val["web_" n "_note"] == "unknown")) bad(k ": an address, or the note unknown")
          else if (val[k] != "" && (length(val[k]) > 200 || val[k] !~ /^https?:\/\/[A-Za-z0-9.:\[\]-]+(\/[A-Za-z0-9\/._~-]*)?$/)) bad(k ": " val[k])
        }
      }

      hc = val["history_count"]
      # Force a number: values from substr() are strings, and "8" > "12" as strings.
      if (int_ok(hc)) hc = hc + 0
      if (!int_ok(hc) || hc > 12) bad("history_count: " hc)
      else {
        nh = split("timestamp load load_pct mem_used_pct root_pct zfs failed_units failed_logins gpu_util smart", hk, " ")
        for (n = 1; n <= hc; n++) for (j = 1; j <= nh; j++)
          if (!(("history_" n "_" hk[j]) in val)) bad("missing history_" n "_" hk[j])
        for (k in val) if (k ~ /^history_[0-9]+_/) {
          n = substr(k, 9) + 0
          if (n < 1 || n > hc) bad("history sample " n " outside history_count " hc)
        }
        if (hc >= 1 && val["history_1_timestamp"] >= val["timestamp"]) bad("history_1_timestamp is not older than timestamp")
      }
      if (errors) exit 1
      print "OK " file
    }' "$1"
}

[ "$#" -gt 0 ] || { echo "usage: $0 FILE..." >&2; exit 2; }
status=0
for f in "$@"; do
  [ -r "$f" ] || { echo "$f: not readable"; status=1; continue; }
  check_file "$f" || status=1
done
exit "$status"
