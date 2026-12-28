# Vitals fixtures

Sample `.vitals` files for the client's parser and problem-rule tests (rulebook §7).

Fixtures are real collector output, saved from runs on real machines, not hand-written. Needed before phase 1's gate:

| File | How to get it |
| --- | --- |
| `healthy-resolute.vitals` | a normal run on `silly_hub` |
| `healthy-f2b-resolute.vitals` | a normal run on `silly_server1`, with fail2ban installed |
| `first-run.vitals` | the first run after install (`history_count=0`) |
| `zfs-degraded.vitals` | a machine with a degraded pool, or a test pool with an offlined device |
| `failed-unit.vitals` | a machine with a failed unit (`systemd-run --unit=stix-fail false`) |
| `unknowns.vitals` | run as a non-root user with fail2ban and smartctl installed |
| `hung-zpool.vitals` | a run with a stand-in `zpool` first in the `PATH` that only sleeps (`probes_hung=zpool`) |
| `separate-home.vitals` | a third run with a stand-in mount list that shows a data disk at `/home` (`home_pct`) |
| `truncated.vitals` | any file with the last lines cut off (must have no `end=1`) |

To capture one by hand (the test bot follows `docs/test-bot.md` instead):

```bash
sudo /usr/lib/stix/collect_vitals.sh            # or scripts/collect_vitals.sh from the repo
sudo cp /var/server-status/files/<host>.vitals tests/fixtures/<name>.vitals   # on the hub
```

The repository is public: redact hostnames, IP addresses, the `last_login` user and `sudo_recent` before committing, as `docs/test-bot.md` step 1.16 describes. Check every fixture with `bash tests/check_vitals.sh tests/fixtures/*.vitals`.

Prolonged-high CPU, memory and GPU are tested by editing the history values in a copy of a real file; note that in the test that uses it.

`web_pages.txt` is no sample but a list: which addresses and names of web pages are taken and which are not. The collector's test and the client's both read it, so a change of the form is made there first.
