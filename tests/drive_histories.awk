# Made-up histories of a server's drives, for tests/collector_test.sh: drives are added, removed and renamed, they
# fail, recover, and stop answering. This knows the drives themselves, and nothing of the rules in judge_drives, which
# sees names only.
#   awk -v seed=N -v histories=N [-v upgraded=1] -f drive_histories.awk
# Prints `history N`, then for each round `round N RESULT` and its drives, `d<TAB>VERDICT<TAB>NAME...`. RESULT is `lost`
# when a failing drive is unaccounted for: it is there and hasn't been well since, or it is not, and no drive of its
# own has come in its place since. No report may look well then. Else it is `-`.
# With `upgraded` one drive was failing before the first round, and nobody noted which.
#
# Left out is what no rule can tell from names and verdicts:
# - a drive that never gave a verdict and gets another name;
# - a drive that says it has no SMART, once its name has changed;
# - with `upgraded`: another drive that turns out to be failing at its first verdict.

# The awks have random numbers of their own; with these, all of them make up the same histories.
function random() { return (state = state * 16807 % 2147483647) / 2147483647 }
function chance(p) { return random() < p }
function pick(a, b, c, d) { r = int(random() * 4); return r == 0 ? a : r == 1 ? b : r == 2 ? c : d }
function rename(d) { name[d] = "D" d "." (++names); if (here[d]) renamed[d] = 1 }
function put(now) {
  n++; here[n] = 1; came[n] = now; smart[n] = chance(.85); links[n] = chance(.75); quiet[n] = chance(.1)
  rename(n); renamed[n] = 0
  return n
}
# One of those that are there, or of those that are not; 0 when there is none.
function any(there,    d, k, found) {
  for (d = 1; d <= n; d++) if (here[d] == there) found[++k] = d
  return k ? found[1 + int(random() * k)] : 0
}
function happens(now,    d, what) {
  what = int(random() * 15); d = any(1)
  if (what < 2) put(now)
  else if (what == 2) { d = any(0); if (d) { here[d] = 1; used[d] = 0; if (went[d] < now) came[d] = now } }
  else if (!d) return
  else if (what < 5) { here[d] = 0; went[d] = now }
  else if (what == 5) { here[d] = 0; went[d] = now; d = put(now); smart[d] = 1; quiet[d] = 0 }
  else if (what == 6) { if (told[d]) rename(d) }
  else if (what < 9) bad[d] = smart[d]
  else if (what == 9) bad[d] = 0
  else if (what < 12) quiet[d] = 1
  else if (what == 12) quiet[d] = 0
  else if (told[d] && came[d] < now) { links[d] = !links[d]; renamed[d] = 1 }
}
function verdict(d) {
  if (!smart[d]) return "none"
  if (quiet[d]) return bad[d] && !renamed[d] ? pick("", "hung", "none", "") : ""
  return bad[d] ? "failed" : pick("ok", "ok", "ok", "warns hot")
}
# Whether each failing drive that is not there has one of its own that came later. Those that fit the one that
# failed last fit the others too, so it can choose first.
function replaced(    d, f, c, seen, mine, k) {
  while (1) {
    f = 0
    for (d = 1; d <= n; d++) if (failed[d] && !here[d] && !(d in seen) && (!f || failed[d] > failed[f])) f = d
    if (!f) break
    seen[f] = 1; k = 0
    for (c = 1; c <= n; c++) if (told[c] && !used[c] && !(c in mine) && came[c] > failed[f]) k = c
    if (!k) return 0
    mine[k] = 1
  }
  for (f in seen) failed[f] = 0
  for (c in mine) used[c] = 1
  return 1
}

BEGIN {
  state = (seed * 7919 + 1) % 2147483647; for (k = 0; k < 20; k++) random()
  for (h = 1; h <= histories; h++) {
    print "history " h
    n = 0; before = 0
    split("", here); split("", told); split("", failed); split("", used); split("", bad); split("", went); split("", renamed)
    for (k = 1 + int(random() * 4); k > 0; k--) put(0)
    if (upgraded) { before = any(1); smart[before] = bad[before] = failed[before] = told[before] = 1; quiet[before] = chance(.7) }
    for (now = 1; now <= 12; now++) {
      if (now > 1 || upgraded) for (k = int(random() * 4); k > 0; k--) happens(now)
      round = ""
      for (d = 1; d <= n; d++) if (here[d]) {
        v = verdict(d)
        line = "d\t" v "\t" (links[d] ? name[d] "\t" name[d] "w" : "/dev/" name[d]) "\n"
        round = chance(.5) ? round line : line round
        if (v == "failed") {
          if (before && !told[d] && came[d] <= 1 && d != before) { failed[before] = 0; before = 0 }
          if (!failed[d]) failed[d] = now
        } else if (v ~ /^(ok|warns)/) failed[d] = 0
        if (v ~ /^(ok|warns|failed)/) told[d] = 1
      }
      lost = !replaced()
      for (d = 1; d <= n; d++) if (failed[d] && here[d]) lost = 1
      printf "round %d %s\n%s", now, lost ? "lost" : "-", round
    }
  }
}
