# Vitalstatistix (stix) TUI mockup (ratatui)

> **Mockup only.** Design reference for the `stix` client. There is no code yet.
> Character-grid drawings at 150x42 (comfortable) and 120x36 (minimum), the same sizes used for Magvault. The plan names no size, so this is an assumption. Colours, glyphs and all sample values (hostnames, IPs, times, log events) are placeholders.

Behaviour source of truth is `docs/PLAN.md` and `README.md`. Exception-only: the dashboard lists only what is broken, stale or offline. Healthy servers stay quiet in the Problems list but are always visible in the Servers pane.

## Layout

- **Top row:** Time box (top-left), program name and version (Vitalstatistix / stix x.y.z) in the centre box, above the left column.
- **Hub block:** hub reachable or not, the hub's own file age and state, any problems from the hub itself. Always visible.
- **Problems (left, scrollable):** current problems only: offline, stale, drive and ZFS warnings, failed units, suspicious activity (>=5 failed logins, fail2ban bans), SMART warnings, prolonged high CPU / memory / GPU (3 consecutive drops). A resolved problem disappears and is logged with a timestamp.
- **Servers (right, scrollable):** every server that has a file, freshest first (fresh, stale, offline). Hostname, state and last seen, IPs, uptime, last login (stix / vitals sessions filtered out), last update time. Red when updates are available. Each server is separated by a line of `=` across the full pane width.
- **Detail** (Enter or `d`): the full vitals for the selected server.
- **Full log** (`L`): complete history from the log file with Clear and Export.
- **IP submenu** (`i`): every server that has ever reported, last-known IPs and state (from README).

## Keys

| Key | Meaning |
|-----|---------|
| Esc | Back / close detail, log or IP screen |
| q | Quit (main screen only) |
| Up / Down | Move in the focused list |
| Tab / Left / Right | Switch panes |
| Enter / d | Open detail |
| i | IP submenu |
| r | Refresh (re-scp) |
| L | Full log screen |
| ? / F1 | Help |
| c / e (log screen) | Clear (asks first) / Export (timestamped .txt in the home directory). Proposed letters; the plan names the buttons but not keys. |

## Dashboard, 150x42

```text
┌─ Time ───────────────┐┌─ Vitalstatistix ─────────────────────────────────────┐┌─ Servers (9) ──────────────────────────────────────────────────────┐
│ 2026-12-17  17:32    ││            Vitalstatistix  ·  stix 0.1.0             ││ ================================================================== │
└──────────────────────┘└──────────────────────────────────────────────────────┘│  hub01         fresh    17:31 · 1m ago                             │
┌─ Hub ────────────────────────────────────────────────────────────────────────┐│  10.8.0.1                                                          │
│ ● reachable   hub01 file: fresh 1m ago                                       ││  up 41d 2h   last login: odofad  2026-12-17 09:05                  │
│ Hub problems: none                                                           ││  updates: 2026-12-14                                               │
│                                                                              ││ ================================================================== │
└──────────────────────────────────────────────────────────────────────────────┘│  dl385         fresh    17:30 · 2m ago                             │
╔═ Problems (11) ══════════════════════════════════════════════════════════════╗│  10.8.0.12  192.168.1.50                                           │
║   OFFLINE   nas01     no vitals for 47m                        since 16:58   ║│  up 14d 3h   last login: odofad  2026-12-17 14:22                  │
║   OFFLINE   backup02  no vitals for 15h                        since yesterday│  updates: 2026-12-10  (updates available)                          │
║   STALE     pve02     2 missed drops                           since 17:22   ║│ ================================================================== │
║   SMART     dl385     drive warning: /dev/sdc                  since today   ║│  gw02          fresh    17:30 · 2m ago                             │
║   ZFS       dl385     pool tank not healthy                    since 17:10   ║│  10.8.0.20  203.0.113.7                                            │
║   UNIT      media01   failed: jellyfin.service                 since 16:40   ║│  up 62d 9h   last login: admin  2026-12-17 16:10                   │
║ ▶ LOGINS    gw02      14 failed logins, last 30m               since 17:05   ║│  updates: 2026-12-15                                               │
║   FAIL2BAN  gw02      3 banned IPs                             since 17:05   ║│ ================================================================== │
║   CPU       build01   load > 2x cores, 3 drops (~30m)          since 17:00   ║│  build01       fresh    17:29 · 3m ago                             │
║   MEM       build01   93% used, 3 drops (~30m)                 since 17:00   ║│  10.8.0.31                                                         │
║   GPU       ai01      91% for 3 drops (~30m)                   since 16:58   ║│  up 5d 1h   last login: ci  2026-12-17 17:02                       │
║                                                                              ║│  updates: 2026-12-16                                               │
║                                                                              ║│ ================================================================== │
║                                                                              ║│  media01       fresh    17:29 · 3m ago                             │
║                                                                              ║│  10.8.0.40  192.168.1.60                                           │
║                                                                              ║│  up 22d 6h   last login: odofad  2026-12-16 21:48                  │
║                                                                              ║│  updates: 2026-12-12                                               │
║                                                                              ║│ ================================================================== │
║                                                                              ║│  ai01          fresh    17:28 · 4m ago                             │
║                                                                              ║│  10.8.0.55                                                         │
║                                                                              ║│  up 3d 20h   last login: odofad  2026-12-17 13:40                  │
║                                                                              ║│  updates: 2026-12-17                                               │
║                                                                              ║│ ================================================================== │
║                                                                              ║│  pve02         stale    17:06 · 26m ago                            │
║                                                                              ║│  10.8.0.14  192.168.1.51                                           │
║                                                                              ║│  up 90d 4h   last login: odofad  2026-12-09 20:11                  │
║                                                                              ║│  updates: 2026-12-05  (updates available)                          │
║                                                                              ║│ ================================================================== │
║                                                                              ║│                                                                    │
║                                                                              ║│                                                                    │
║ Current problems only. Resolved ones are logged.                             ║│ ↓ 2 more · fresh → stale → offline                                 │
╚══════════════════════════════════════════════════════════════════════════════╝└────────────────────────────────────────────────────────────────────┘
 ←→ / Tab pane · ↑↓ move · Enter/d detail · i IPs · L log · r refresh · ? help · q quit
```

## Server detail (Enter or d), 150x42

```text
╔═ Detail · gw02 ════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════╗
║                                                                                                                                                    ║
║  State                                                                   Logins and activity                                                       ║
║  hostname       gw02                                                     last login     admin  2026-12-17 16:10                                    ║
║  state          fresh                                                    failed logins  14 in last 30m                                             ║
║  last report    2026-12-17 17:30 · 2m ago                                fail2ban       3 banned IPs                                               ║
║  uptime         up 62d 9h                                                                                                                          ║
║  IPs            10.8.0.20  203.0.113.7                                   Recent sudo                                                               ║
║                                                                           Dec 17 16:11 admin : COMMAND=apt update                                  ║
║  Resources                                                                Dec 17 16:14 admin : COMMAND=systemctl restart ssh                       ║
║  load           0.42  (4 cores)                                           Dec 17 16:20 admin : session closed                                      ║
║  CPU            11 %                                                                                                                               ║
║  memory used    38 %                                                     Recent failed logins                                                      ║
║  root disk      61 %                                                      198.51.100.23   root     x6                                              ║
║  GPU            not present                                               198.51.100.88   admin    x5                                              ║
║                                                                           203.0.113.200   ubuntu   x3                                              ║
║  Health                                                                                                                                            ║
║  ZFS            healthy                                                                                                                            ║
║  failed units   none                                                                                                                               ║
║  SMART (daily)  healthy                                                                                                                            ║
║  updates        last 2026-12-15 · none available                                                                                                   ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║  Stix and vitals sessions are filtered out of last login.                                                                                          ║
║                                                                                                                                                    ║
╚════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════╝
 Esc back · ↑↓ scroll · r refresh · ? help
```

## Full log (L), 150x42

```text
╔═ Log · history ════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════╗
║ date and time       event     server    detail                                                                                                     ║
║ ▶ 2026-12-17 17:10  APPEARED  dl385     ZFS pool tank not healthy                                                                                  ║
║   2026-12-17 17:05  APPEARED  gw02      14 failed logins, last 30m                                                                                 ║
║   2026-12-17 17:05  APPEARED  gw02      fail2ban: 3 banned IPs                                                                                     ║
║   2026-12-17 17:00  APPEARED  build01   CPU load > 2x cores for 3 drops                                                                            ║
║   2026-12-17 16:58  APPEARED  nas01     offline, no vitals for 3 drops                                                                             ║
║   2026-12-17 16:40  APPEARED  media01   failed unit jellyfin.service                                                                               ║
║   2026-12-17 15:20  RESOLVED  ai01      GPU utilisation back under 80 %                                                                            ║
║   2026-12-17 14:02  APPEARED  ai01      GPU 91% for 3 drops                                                                                        ║
║   2026-12-17 11:48  RESOLVED  pve02     stale cleared, report fresh                                                                                ║
║   2026-12-17 11:22  APPEARED  pve02     stale, 2 missed drops                                                                                      ║
║   2026-12-16 23:40  RESOLVED  media01   failed unit plex.service                                                                                   ║
║   2026-12-16 23:10  APPEARED  media01   failed unit plex.service                                                                                   ║
║   2026-12-16 02:10  APPEARED  backup02  offline, no vitals for 3 drops                                                                             ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
╚═[ c  Clear ]══[ e  Export ]═══Clear empties the on-disk log (asks first). Export writes a timestamped .txt into your home directory.═══════════════╝


 ↑↓ move · PgUp/PgDn page · c clear · e export · Esc back
```

## IP submenu (i), 150x42

```text
╔═ IPs · every server that has ever reported ════════════════════════════════════════════════════════════════════════════════════════════════════════╗
║                                                                                                                                                    ║
║  server        last-known IPs                    state     last seen                                                                               ║
║    hub01         10.8.0.1                          fresh     17:31 · 1m ago                                                                        ║
║  ▶ dl385         10.8.0.12  192.168.1.50           fresh     17:30 · 2m ago                                                                        ║
║    gw02          10.8.0.20  203.0.113.7            fresh     17:30 · 2m ago                                                                        ║
║    build01       10.8.0.31                         fresh     17:29 · 3m ago                                                                        ║
║    media01       10.8.0.40  192.168.1.60           fresh     17:29 · 3m ago                                                                        ║
║    ai01          10.8.0.55                         fresh     17:28 · 4m ago                                                                        ║
║    pve02         10.8.0.14  192.168.1.51           stale     17:06 · 26m ago                                                                       ║
║    nas01         10.8.0.70  192.168.1.80           offline   16:45 · 47m ago                                                                       ║
║    backup02      10.8.0.71                         offline   2026-12-16 02:10 · 15h ago                                                            ║
║                                                                                                                                                    ║
║  Offline servers stay listed: a file on the hub means the server exists.                                                                           ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
╚════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════╝
 ↑↓ move · Enter detail · Esc back
```

## Dashboard, 120x36

```text
┌─ Time ───────────────┐┌─ Vitalstatistix ─────────────────────┐┌─ Servers (9) ────────────────────────────────────────┐
│ 2026-12-17  17:32    ││    Vitalstatistix  ·  stix 0.1.0     ││ ==================================================== │
└──────────────────────┘└──────────────────────────────────────┘│  hub01         fresh    17:31 · 1m ago               │
┌─ Hub ────────────────────────────────────────────────────────┐│  10.8.0.1                                            │
│ ● reachable   hub01 file: fresh 1m ago                       ││  up 41d 2h   last login: odofad  2026-12-17 09:05    │
│ Hub problems: none                                           ││  updates: 2026-12-14                                 │
│                                                              ││ ==================================================== │
└──────────────────────────────────────────────────────────────┘│  dl385         fresh    17:30 · 2m ago               │
╔═ Problems (11) ══════════════════════════════════════════════╗│  10.8.0.12  192.168.1.50                             │
║   OFFLINE   nas01     no vitals for 47m                      ║│  up 14d 3h   last login: odofad  2026-12-17 14:22    │
║   OFFLINE   backup02  no vitals for 15h                      ║│  updates: 2026-12-10  (updates available)            │
║   STALE     pve02     2 missed drops                         ║│ ==================================================== │
║   SMART     dl385     drive warning: /dev/sdc                ║│  gw02          fresh    17:30 · 2m ago               │
║   ZFS       dl385     pool tank not healthy                  ║│  10.8.0.20  203.0.113.7                              │
║   UNIT      media01   failed: jellyfin.service               ║│  up 62d 9h   last login: admin  2026-12-17 16:10     │
║ ▶ LOGINS    gw02      14 failed logins, last 30m             ║│  updates: 2026-12-15                                 │
║   FAIL2BAN  gw02      3 banned IPs                           ║│ ==================================================== │
║   CPU       build01   load > 2x cores, 3 drops (~30m)        ║│  build01       fresh    17:29 · 3m ago               │
║   MEM       build01   93% used, 3 drops (~30m)               ║│  10.8.0.31                                           │
║   GPU       ai01      91% for 3 drops (~30m)                 ║│  up 5d 1h   last login: ci  2026-12-17 17:02         │
║                                                              ║│  updates: 2026-12-16                                 │
║                                                              ║│ ==================================================== │
║                                                              ║│  media01       fresh    17:29 · 3m ago               │
║                                                              ║│  10.8.0.40  192.168.1.60                             │
║                                                              ║│  up 22d 6h   last login: odofad  2026-12-16 21:48    │
║                                                              ║│  updates: 2026-12-12                                 │
║                                                              ║│ ==================================================== │
║                                                              ║│  ai01          fresh    17:28 · 4m ago               │
║                                                              ║│  10.8.0.55                                           │
║                                                              ║│  up 3d 20h   last login: odofad  2026-12-17 13:40    │
║                                                              ║│  updates: 2026-12-17                                 │
║                                                              ║│ ==================================================== │
║                                                              ║│                                                      │
║ Current problems only. Resolved ones are logged.             ║│ ↓ 3 more · fresh → stale → offline                   │
╚══════════════════════════════════════════════════════════════╝└──────────────────────────────────────────────────────┘
 ←→ / Tab pane · ↑↓ move · Enter/d detail · i IPs · L log · r refresh · ? help · q quit
```

## Server detail (Enter or d), 120x36

```text
╔═ Detail · gw02 ══════════════════════════════════════════════════════════════════════════════════════════════════════╗
║                                                                                                                      ║
║  State                                                    Logins and activity                                        ║
║  hostname       gw02                                      last login     admin  2026-12-17 16:10                     ║
║  state          fresh                                     failed logins  14 in last 30m                              ║
║  last report    2026-12-17 17:30 · 2m ago                 fail2ban       3 banned IPs                                ║
║  uptime         up 62d 9h                                                                                            ║
║  IPs            10.8.0.20  203.0.113.7                    Recent sudo                                                ║
║                                                            Dec 17 16:11 admin : COMMAND=apt update                   ║
║  Resources                                                 Dec 17 16:14 admin : COMMAND=systemctl restart ssh        ║
║  load           0.42  (4 cores)                            Dec 17 16:20 admin : session closed                       ║
║  CPU            11 %                                                                                                 ║
║  memory used    38 %                                      Recent failed logins                                       ║
║  root disk      61 %                                       198.51.100.23   root     x6                               ║
║  GPU            not present                                198.51.100.88   admin    x5                               ║
║                                                            203.0.113.200   ubuntu   x3                               ║
║  Health                                                                                                              ║
║  ZFS            healthy                                                                                              ║
║  failed units   none                                                                                                 ║
║  SMART (daily)  healthy                                                                                              ║
║  updates        last 2026-12-15 · none available                                                                     ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║  Stix and vitals sessions are filtered out of last login.                                                            ║
║                                                                                                                      ║
╚══════════════════════════════════════════════════════════════════════════════════════════════════════════════════════╝
 Esc back · ↑↓ scroll · r refresh · ? help
```

## Full log (L), 120x36

```text
╔═ Log · history ══════════════════════════════════════════════════════════════════════════════════════════════════════╗
║ date and time       event     server    detail                                                                       ║
║ ▶ 2026-12-17 17:10  APPEARED  dl385     ZFS pool tank not healthy                                                    ║
║   2026-12-17 17:05  APPEARED  gw02      14 failed logins, last 30m                                                   ║
║   2026-12-17 17:05  APPEARED  gw02      fail2ban: 3 banned IPs                                                       ║
║   2026-12-17 17:00  APPEARED  build01   CPU load > 2x cores for 3 drops                                              ║
║   2026-12-17 16:58  APPEARED  nas01     offline, no vitals for 3 drops                                               ║
║   2026-12-17 16:40  APPEARED  media01   failed unit jellyfin.service                                                 ║
║   2026-12-17 15:20  RESOLVED  ai01      GPU utilisation back under 80 %                                              ║
║   2026-12-17 14:02  APPEARED  ai01      GPU 91% for 3 drops                                                          ║
║   2026-12-17 11:48  RESOLVED  pve02     stale cleared, report fresh                                                  ║
║   2026-12-17 11:22  APPEARED  pve02     stale, 2 missed drops                                                        ║
║   2026-12-16 23:40  RESOLVED  media01   failed unit plex.service                                                     ║
║   2026-12-16 23:10  APPEARED  media01   failed unit plex.service                                                     ║
║   2026-12-16 02:10  APPEARED  backup02  offline, no vitals for 3 drops                                               ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
╚═[ c  Clear ]══[ e  Export ]═══Clear empties the on-disk log (asks first). Export writes a timestamped .txt into yo═══╝


 ↑↓ move · PgUp/PgDn page · c clear · e export · Esc back
```

## IP submenu (i), 120x36

```text
╔═ IPs · every server that has ever reported ══════════════════════════════════════════════════════════════════════════╗
║                                                                                                                      ║
║  server        last-known IPs                    state     last seen                                                 ║
║    hub01         10.8.0.1                          fresh     17:31 · 1m ago                                          ║
║  ▶ dl385         10.8.0.12  192.168.1.50           fresh     17:30 · 2m ago                                          ║
║    gw02          10.8.0.20  203.0.113.7            fresh     17:30 · 2m ago                                          ║
║    build01       10.8.0.31                         fresh     17:29 · 3m ago                                          ║
║    media01       10.8.0.40  192.168.1.60           fresh     17:29 · 3m ago                                          ║
║    ai01          10.8.0.55                         fresh     17:28 · 4m ago                                          ║
║    pve02         10.8.0.14  192.168.1.51           stale     17:06 · 26m ago                                         ║
║    nas01         10.8.0.70  192.168.1.80           offline   16:45 · 47m ago                                         ║
║    backup02      10.8.0.71                         offline   2026-12-16 02:10 · 15h ago                              ║
║                                                                                                                      ║
║  Offline servers stay listed: a file on the hub means the server exists.                                             ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
╚══════════════════════════════════════════════════════════════════════════════════════════════════════════════════════╝
 ↑↓ move · Enter detail · Esc back
```

## Open points for the plan

- The plan does not name keys for the log screen's Clear and Export buttons; `c` and `e` are proposals.
- The detail screen layout is derived from the collector's field list; the plan only says "full vitals".
- Time and date format on the dashboard is not specified; ISO style is assumed.
