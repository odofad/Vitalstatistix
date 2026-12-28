# Dashboard actions and their command-line equivalents

Coding rulebook §20 asks that everything the dashboard does can be done without it. This is
the list.

| Dashboard | Without the dashboard | Status |
| --- | --- | --- |
| The Problems list | `stix status` (same check, same list; exit 0, 1 or 3) | same |
| `r` check now | `stix status` | same |
| Hub reachable or not | `stix status` (a HUB line, exit 1) | same |
| Servers pane | `ls -l ~/.cache/stix/` after `stix status`; each file is plain text | partial |
| `d` / Enter, a server's details | `cat ~/.cache/stix/<server>.vitals` | partial (raw values) |
| The web pages on a server's page | `stix web <server>`; `stix web` for all servers | same |
| `p` ping | `ping <address>` | same tool |
| `l` / `L` the log | `cat ~/.local/state/stix/problems.log` (UTC, tab-separated) | partial (no local time) |
| `e` export the log | `cp ~/.local/state/stix/problems.log <file>` | partial (raw form) |
| `c` clear the log | none; deleting the file also forgets open problems, which are then logged again as new | gap |
| F1 help | `/usr/share/doc/stix/help.txt` (`share/help.txt` in the source) | same text |
| `a` About | `stix about` (with every crate by name) | same |

Setup and the hub commands (`stix setup …`, `stix hub add-key`, `stix hub forget`) are
command-line only.
