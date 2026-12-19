# Vitalstatistix (stix) TUI mockups (ratatui)

> **Drawn by the code.** Every screen below is the real dashboard drawn into ratatui's test
> backend with placeholder servers (`src/tui/mockups.rs`); a test fails when the code and this
> file differ. After a deliberate change: `STIX_WRITE_MOCKUPS=1 cargo test mockups`.
> Colours do not show here: problems and offline servers are red, stale servers and warnings
> yellow, fresh servers and resolved log lines green, the updates line red when updates wait.

Behaviour source of truth is `docs/PLAN.md`; the help text is `share/help.txt`. Exception-only:
the Problems list shows only what is wrong; every server stays visible in the Servers pane.

## Layout

- **Top row:** the local time, and the program name and version.
- **Hub:** reachable or not (with ssh's reason when not), the age of the hub's own file (the
  server whose IPs include the hub address), and problems on the hub machine itself.
- **Problems:** current problems only, ordered by kind, then server; an app's lines in the
  app's own order. "since" (from the problem log) shows in the wide layout only.
- **Servers:** every server with a file, freshest first; four lines each between `=` rules.
- **Detail** (Enter or d, from either pane): every value of the server's file, its app health,
  recent sudo use (who and when, never the command) and its current problems.
- **Log** (L): newest first in local time; c clears but keeps open problems (asks first),
  e exports to `~/stix-log-<date>-<time>.txt`.
- **Ping** (p, Servers pane or Detail): 4 packets to the server's first address, WireGuard first.
- **Help** (F1 or ?) and **About** (a in help), as in Magvault.
- Below 120x36 the screen says so instead of drawing.

## Keys

| Key | Meaning |
|-----|---------|
| Esc | Back (detail, log, help, about); any key closes the ping overlay |
| q | Quit (dashboard only) |
| Up / Down / Home | Move in the focused pane; scroll a page (also PgUp / PgDn / End) |
| Tab / Left / Right | Switch panes |
| Enter / d | Detail |
| p | Ping |
| r | Check the hub now (also every 10 minutes) |
| L | Log; there c clear, e export |
| F1 / ? | Help; there a About |

## Dashboard, 150x42

```text
┌ Time ────────────────┐┌ Vitalstatistix ──────────────────────────────────────┐┌ Servers (9) ───────────────────────────────────────────────────────┐
│ 2026-12-17  17:32    ││             Vitalstatistix  ·  stix 0.1.0            ││ ================================================================== │
└──────────────────────┘└──────────────────────────────────────────────────────┘│ ▶ hub01         fresh    17:31 · 1m ago                            │
┌ Hub ─────────────────────────────────────────────────────────────────────────┐│   10.8.0.1                                                         │
│ ● reachable   hub01 file: fresh 1m ago                                       ││   up 41d 2h   last login: admin  2026-12-17 09:05                  │
│ Hub problems: none                                                           ││   updates: 2026-12-14                                              │
│                                                                              ││ ================================================================== │
└──────────────────────────────────────────────────────────────────────────────┘│   dl385         fresh    17:30 · 2m ago                            │
╔ Problems (12) ═══════════════════════════════════════════════════════════════╗│   10.8.0.12  192.168.1.50                                          │
║   OFFLINE   backup02  no vitals for 15 h                         since 12-16 ║│   up 14d 3h   last login: admin  2026-12-17 14:22                  │
║   OFFLINE   nas01     no vitals for 47 min                       since 16:58 ║│   updates: 2026-12-14  (updates available)                         │
║   STALE     pve02     no vitals for 26 min                       since 17:22 ║│ ================================================================== │
║   ZFS       dl385     a ZFS pool is not healthy                  since 17:10 ║│   gw02          fresh    17:30 · 2m ago                            │
║   SMART     dl385     a drive reports a SMART failure            since 17:10 ║│   10.8.0.20  203.0.113.7                                           │
║ ▶ UNIT      media01   jellyfin.service failed                    since 16:40 ║│   up 62d 9h   last login: admin  2026-12-17 16:10                  │
║   MAGVAULT  dl385     zmag-02 drive 314AKTRKFWCC failing         since 17:10 ║│   updates: 2026-12-14                                              │
║   LOGINS    gw02      14 failed SSH logins in the last hour      since 17:05 ║│ ================================================================== │
║   FAIL2BAN  gw02      3 addresses banned                         since 17:05 ║│   build01       fresh    17:29 · 3m ago                            │
║   CPU       build01   load 19.5 on 8 cores for 30 min            since 17:00 ║│   10.8.0.31                                                        │
║   MEM       build01   memory 93% used for 30 min                 since 17:00 ║│   up 5d 1h   last login: ci  2026-12-17 17:02                      │
║   GPU       ai01      GPU 91% busy for 30 min                    since 17:00 ║│   updates: 2026-12-14                                              │
║                                                                              ║│ ================================================================== │
║                                                                              ║│   media01       fresh    17:29 · 3m ago                            │
║                                                                              ║│   10.8.0.40  192.168.1.60                                          │
║                                                                              ║│   up 41d 2h   last login: admin  2026-12-16 21:48                  │
║                                                                              ║│   updates: 2026-12-14                                              │
║                                                                              ║│ ================================================================== │
║                                                                              ║│   ai01          fresh    17:28 · 4m ago                            │
║                                                                              ║│   10.8.0.55                                                        │
║                                                                              ║│   up 3d 20h   last login: admin  2026-12-17 13:40                  │
║                                                                              ║│   updates: 2026-12-14                                              │
║                                                                              ║│ ================================================================== │
║                                                                              ║│   pve02         stale    17:06 · 26m ago                           │
║                                                                              ║│   10.8.0.14  192.168.1.51                                          │
║                                                                              ║│   up 41d 2h   last login: admin  2026-12-09 20:11                  │
║                                                                              ║│   updates: 2026-12-14  (updates available)                         │
║                                                                              ║│ ================================================================== │
║                                                                              ║│                                                                    │
║                                                                              ║│                                                                    │
║ Current problems only. Resolved ones are logged.                             ║│ ↓ 2 more · fresh → stale → offline                                 │
╚══════════════════════════════════════════════════════════════════════════════╝└────────────────────────────────────────────────────────────────────┘
 ←→ / Tab pane · ↑↓ move · Enter/d detail · p ping · L log · r refresh · F1 help · q quit                                  checked 17:32 · next 17:42
```

## Server detail (Enter or d), 150x42

```text
╔ Detail · gw02 ═════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════╗
║                                                                                                                                                    ║
║  State                                                                    Logins and activity                                                      ║
║  state          fresh                                                     last login     admin  2026-12-17 16:10                                   ║
║  last report    2026-12-17 17:30 · 2m ago                                 failed logins  14 in the last hour                                       ║
║  hostname       gw02                                                      fail2ban       banned 3                                                  ║
║  uptime         up 62d 9h                                                                                                                          ║
║  IPs            10.8.0.20  203.0.113.7                                    Recent sudo (who and when)                                               ║
║                                                                           2026-12-17 16:11  admin                                                  ║
║  Resources                                                                2026-12-17 16:14  admin                                                  ║
║  load           0.76  (1 core)                                                                                                                     ║
║  load %         76 %                                                      Current problems (2)                                                     ║
║  memory used    22 %                                                      LOGINS    14 failed SSH logins in the last hour                          ║
║  root disk      26 %                                                      FAIL2BAN  3 addresses banned                                             ║
║  GPU            not present                                                                                                                        ║
║                                                                                                                                                    ║
║  Health                                                                                                                                            ║
║  ZFS            not present                                                                                                                        ║
║  failed units   none                                                                                                                               ║
║  SMART (daily)  not present                                                                                                                        ║
║  updates        last 2026-12-14 · none available                                                                                                   ║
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
 Esc back · ↑↓ scroll · p ping · r refresh · F1 help
```

## Full log (L), 150x42

```text
╔ Log · history ═════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════╗
║  date and time     event     kind       server          detail                                                                                     ║
║  2026-12-17 17:10  APPEARED  SMART      dl385           a drive reports a SMART failure                                                            ║
║  2026-12-17 17:10  APPEARED  ZFS        dl385           a ZFS pool is not healthy                                                                  ║
║  2026-12-17 16:58  APPEARED  OFFLINE    nas01           no vitals for 36 min                                                                       ║
║  2026-12-17 16:40  APPEARED  UNIT       media01         jellyfin.service failed                                                                    ║
║  2026-12-17 15:20  RESOLVED  GPU        ai01            GPU 91% busy for 30 min                                                                    ║
║  2026-12-17 14:02  APPEARED  GPU        ai01            GPU 91% busy for 30 min                                                                    ║
║  2026-12-17 11:48  RESOLVED  STALE      pve02           no vitals for 16 min                                                                       ║
║  2026-12-17 11:22  APPEARED  STALE      pve02           no vitals for 16 min                                                                       ║
║  2026-12-16 23:40  RESOLVED  UNIT       media01         plex.service failed                                                                        ║
║  2026-12-16 23:10  APPEARED  UNIT       media01         plex.service failed                                                                        ║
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
║                                                                                                                                                    ║
║                                                                                                                                                    ║
╚════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════╝
 ↑↓ scroll · PgUp/PgDn page · c clear · e export · Esc back · F1 help
```

## Clear the log (c on the log screen), 150x42

```text
╔ Log · history ═════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════╗
║  date and time     event     kind       server          detail                                                                                     ║
║  2026-12-17 17:10  APPEARED  SMART      dl385           a drive reports a SMART failure                                                            ║
║  2026-12-17 17:10  APPEARED  ZFS        dl385           a ZFS pool is not healthy                                                                  ║
║  2026-12-17 16:58  APPEARED  OFFLINE    nas01           no vitals for 36 min                                                                       ║
║  2026-12-17 16:40  APPEARED  UNIT       media01         jellyfin.service failed                                                                    ║
║  2026-12-17 15:20  RESOLVED  GPU        ai01            GPU 91% busy for 30 min                                                                    ║
║  2026-12-17 14:02  APPEARED  GPU        ai01            GPU 91% busy for 30 min                                                                    ║
║  2026-12-17 11:48  RESOLVED  STALE      pve02           no vitals for 16 min                                                                       ║
║  2026-12-17 11:22  APPEARED  STALE      pve02           no vitals for 16 min                                                                       ║
║  2026-12-16 23:40  RESOLVED  UNIT       media01         plex.service failed                                                                        ║
║  2026-12-16 23:10  APPEARED  UNIT       media01         plex.service failed                                                                        ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                                                                                                                                                    ║
║                             ╔ Clear log ═════════════════════════════════════════════════════════════════════════════╗                             ║
║                             ║                                                                                        ║                             ║
║                             ║  Clear the problem log?                                                                ║                             ║
║                             ║  Lines for problems that are still open are kept, so they are not logged as new.       ║                             ║
║                             ║                                                                                        ║                             ║
║                             ║  y  clear       any other key  keep it                                                 ║                             ║
║                             ╚════════════════════════════════════════════════════════════════════════════════════════╝                             ║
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
 ↑↓ scroll · PgUp/PgDn page · c clear · e export · Esc back · F1 help
```

## Dashboard, 120x36

```text
┌ Time ────────────────┐┌ Vitalstatistix ──────────────────────┐┌ Servers (9) ─────────────────────────────────────────┐
│ 2026-12-17  17:32    ││     Vitalstatistix  ·  stix 0.1.0    ││ ==================================================== │
└──────────────────────┘└──────────────────────────────────────┘│ ▶ hub01         fresh    17:31 · 1m ago              │
┌ Hub ─────────────────────────────────────────────────────────┐│   10.8.0.1                                           │
│ ● reachable   hub01 file: fresh 1m ago                       ││   up 41d 2h   last login: admin  2026-12-17 09:05    │
│ Hub problems: none                                           ││   updates: 2026-12-14                                │
│                                                              ││ ==================================================== │
└──────────────────────────────────────────────────────────────┘│   dl385         fresh    17:30 · 2m ago              │
╔ Problems (12) ═══════════════════════════════════════════════╗│   10.8.0.12  192.168.1.50                            │
║   OFFLINE   backup02  no vitals for 15 h                     ║│   up 14d 3h   last login: admin  2026-12-17 14:22    │
║   OFFLINE   nas01     no vitals for 47 min                   ║│   updates: 2026-12-14  (updates available)           │
║   STALE     pve02     no vitals for 26 min                   ║│ ==================================================== │
║   ZFS       dl385     a ZFS pool is not healthy              ║│   gw02          fresh    17:30 · 2m ago              │
║   SMART     dl385     a drive reports a SMART failure        ║│   10.8.0.20  203.0.113.7                             │
║ ▶ UNIT      media01   jellyfin.service failed                ║│   up 62d 9h   last login: admin  2026-12-17 16:10    │
║   MAGVAULT  dl385     zmag-02 drive 314AKTRKFWCC failing     ║│   updates: 2026-12-14                                │
║   LOGINS    gw02      14 failed SSH logins in the last hour  ║│ ==================================================== │
║   FAIL2BAN  gw02      3 addresses banned                     ║│   build01       fresh    17:29 · 3m ago              │
║   CPU       build01   load 19.5 on 8 cores for 30 min        ║│   10.8.0.31                                          │
║   MEM       build01   memory 93% used for 30 min             ║│   up 5d 1h   last login: ci  2026-12-17 17:02        │
║   GPU       ai01      GPU 91% busy for 30 min                ║│   updates: 2026-12-14                                │
║                                                              ║│ ==================================================== │
║                                                              ║│   media01       fresh    17:29 · 3m ago              │
║                                                              ║│   10.8.0.40  192.168.1.60                            │
║                                                              ║│   up 41d 2h   last login: admin  2026-12-16 21:48    │
║                                                              ║│   updates: 2026-12-14                                │
║                                                              ║│ ==================================================== │
║                                                              ║│   ai01          fresh    17:28 · 4m ago              │
║                                                              ║│   10.8.0.55                                          │
║                                                              ║│   up 3d 20h   last login: admin  2026-12-17 13:40    │
║                                                              ║│   updates: 2026-12-14                                │
║                                                              ║│ ==================================================== │
║                                                              ║│                                                      │
║ Current problems only. Resolved ones are logged.             ║│ ↓ 3 more · fresh → stale → offline                   │
╚══════════════════════════════════════════════════════════════╝└──────────────────────────────────────────────────────┘
 ←→ / Tab pane · ↑↓ move · Enter/d detail · p ping · L log · r refresh · F1 help · q quit    checked 17:32 · next 17:42
```

## Server detail (Enter or d), 120x36

```text
╔ Detail · gw02 ═══════════════════════════════════════════════════════════════════════════════════════════════════════╗
║                                                                                                                      ║
║  State                                                     Logins and activity                                       ║
║  state          fresh                                      last login     admin  2026-12-17 16:10                    ║
║  last report    2026-12-17 17:30 · 2m ago                  failed logins  14 in the last hour                        ║
║  hostname       gw02                                       fail2ban       banned 3                                   ║
║  uptime         up 62d 9h                                                                                            ║
║  IPs            10.8.0.20  203.0.113.7                     Recent sudo (who and when)                                ║
║                                                            2026-12-17 16:11  admin                                   ║
║  Resources                                                 2026-12-17 16:14  admin                                   ║
║  load           0.76  (1 core)                                                                                       ║
║  load %         76 %                                       Current problems (2)                                      ║
║  memory used    22 %                                       LOGINS    14 failed SSH logins in the last hour           ║
║  root disk      26 %                                       FAIL2BAN  3 addresses banned                              ║
║  GPU            not present                                                                                          ║
║                                                                                                                      ║
║  Health                                                                                                              ║
║  ZFS            not present                                                                                          ║
║  failed units   none                                                                                                 ║
║  SMART (daily)  not present                                                                                          ║
║  updates        last 2026-12-14 · none available                                                                     ║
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
 Esc back · ↑↓ scroll · p ping · r refresh · F1 help
```

## Full log (L), 120x36

```text
╔ Log · history ═══════════════════════════════════════════════════════════════════════════════════════════════════════╗
║  date and time     event     kind       server          detail                                                       ║
║  2026-12-17 17:10  APPEARED  SMART      dl385           a drive reports a SMART failure                              ║
║  2026-12-17 17:10  APPEARED  ZFS        dl385           a ZFS pool is not healthy                                    ║
║  2026-12-17 16:58  APPEARED  OFFLINE    nas01           no vitals for 36 min                                         ║
║  2026-12-17 16:40  APPEARED  UNIT       media01         jellyfin.service failed                                      ║
║  2026-12-17 15:20  RESOLVED  GPU        ai01            GPU 91% busy for 30 min                                      ║
║  2026-12-17 14:02  APPEARED  GPU        ai01            GPU 91% busy for 30 min                                      ║
║  2026-12-17 11:48  RESOLVED  STALE      pve02           no vitals for 16 min                                         ║
║  2026-12-17 11:22  APPEARED  STALE      pve02           no vitals for 16 min                                         ║
║  2026-12-16 23:40  RESOLVED  UNIT       media01         plex.service failed                                          ║
║  2026-12-16 23:10  APPEARED  UNIT       media01         plex.service failed                                          ║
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
║                                                                                                                      ║
║                                                                                                                      ║
╚══════════════════════════════════════════════════════════════════════════════════════════════════════════════════════╝
 ↑↓ scroll · PgUp/PgDn page · c clear · e export · Esc back · F1 help
```

## Ping (p), 150x42

```text
┌ Time ────────────────┐┌ Vitalstatistix ──────────────────────────────────────┐╔ Servers (9) ═══════════════════════════════════════════════════════╗
│ 2026-12-17  17:32    ││             Vitalstatistix  ·  stix 0.1.0            │║ ================================================================== ║
└──────────────────────┘└──────────────────────────────────────────────────────┘║   hub01         fresh    17:31 · 1m ago                            ║
┌ Hub ─────────────────────────────────────────────────────────────────────────┐║   10.8.0.1                                                         ║
│ ● reachable   hub01 file: fresh 1m ago                                       │║   up 41d 2h   last login: admin  2026-12-17 09:05                  ║
│ Hub problems: none                                                           │║   updates: 2026-12-14                                              ║
│                                                                              │║ ================================================================== ║
└──────────────────────────────────────────────────────────────────────────────┘║   dl385         fresh    17:30 · 2m ago                            ║
┌ Problems (12) ───────────────────────────────────────────────────────────────┐║   10.8.0.12  192.168.1.50                                          ║
│   OFFLINE   backup02  no vitals for 15 h                         since 12-16 │║   up 14d 3h   last login: admin  2026-12-17 14:22                  ║
│   OFFLINE   nas01     no vitals for 47 min                       since 16:58 │║   updates: 2026-12-14  (updates available)                         ║
│   STALE     pve02     no vitals for 26 min                       since 17:22 │║ ================================================================== ║
│   ZFS       dl385     a ZFS pool is not healthy                  since 17:10 │║ ▶ gw02          fresh    17:30 · 2m ago                            ║
│   SMART     dl385     a drive reports a SMART failure            since 17:10 │║   10.8.0.20  203.0.113.7                                           ║
│   UNIT      media01   jellyfin.service failed                    since 16:40 │║   up 62d 9h   last login: admin  2026-12-17 16:10                  ║
│   MAGVAULT  dl385     zmag-0╔ Ping · gw02 10.8.0.20 ═════════════════════════════════════════════════════════════════╗                             ║
│   LOGINS    gw02      14 fai║                                                                                        ║============================ ║
│   FAIL2BAN  gw02      3 addr║  PING 10.8.0.20 (10.8.0.20) 56(84) bytes of data.                                      ║o                            ║
│   CPU       build01   load 1║  64 bytes from 10.8.0.20: icmp_seq=1 ttl=64 time=0.412 ms                              ║                             ║
│   MEM       build01   memory║  64 bytes from 10.8.0.20: icmp_seq=2 ttl=64 time=0.388 ms                              ║7 17:02                      ║
│   GPU       ai01      GPU 91║  64 bytes from 10.8.0.20: icmp_seq=3 ttl=64 time=0.401 ms                              ║                             ║
│                             ║  64 bytes from 10.8.0.20: icmp_seq=4 ttl=64 time=0.395 ms                              ║============================ ║
│                             ║  --- 10.8.0.20 ping statistics ---                                                     ║o                            ║
│                             ║  4 packets transmitted, 4 received, 0% packet loss, time 3004ms                        ║                             ║
│                             ║                                                                                        ║12-16 21:48                  ║
│                             ║  any key closes                                                                        ║                             ║
│                             ╚════════════════════════════════════════════════════════════════════════════════════════╝============================ ║
│                                                                              │║   ai01          fresh    17:28 · 4m ago                            ║
│                                                                              │║   10.8.0.55                                                        ║
│                                                                              │║   up 3d 20h   last login: admin  2026-12-17 13:40                  ║
│                                                                              │║   updates: 2026-12-14                                              ║
│                                                                              │║ ================================================================== ║
│                                                                              │║   pve02         stale    17:06 · 26m ago                           ║
│                                                                              │║   10.8.0.14  192.168.1.51                                          ║
│                                                                              │║   up 41d 2h   last login: admin  2026-12-09 20:11                  ║
│                                                                              │║   updates: 2026-12-14  (updates available)                         ║
│                                                                              │║ ================================================================== ║
│                                                                              │║                                                                    ║
│                                                                              │║                                                                    ║
│ Current problems only. Resolved ones are logged.                             │║ ↓ 2 more · fresh → stale → offline                                 ║
└──────────────────────────────────────────────────────────────────────────────┘╚════════════════════════════════════════════════════════════════════╝
 ←→ / Tab pane · ↑↓ move · Enter/d detail · p ping · L log · r refresh · F1 help · q quit                                  checked 17:32 · next 17:42
```

## Help (F1 or ?), 120x36, first page

```text
╔ Help · stix ═════════════════════════════════════════════════════════════════════════════════════════════════════════╗
║                                                                                                                      ║
║  What stix does                                                                                                      ║
║                                                                                                                      ║
║  stix watches your servers and shows only what needs attention. Every server writes a small                          ║
║  "vitals" file every 10 minutes and copies it to the hub. stix fetches the hub's files, judges                       ║
║  them, and lists the problems. A healthy server never appears in the Problems list; it stays                         ║
║  quiet in the Servers pane, where every server with a file is always listed.                                         ║
║                                                                                                                      ║
║  A server exists for stix because its file exists on the hub. There is no list of servers to                         ║
║  keep: set a machine up as a node and it appears; delete its file on the hub and it goes.                            ║
║                                                                                                                      ║
║  The dashboard                                                                                                       ║
║                                                                                                                      ║
║    Time        the local date and time.                                                                              ║
║    Hub         whether the hub can be reached, how old the hub's own file is, and any                                ║
║                problems on the hub machine itself. When the hub can't be reached, the                                ║
║                reason ssh gave is shown in red (for example "No route to host").                                     ║
║    Problems    the current problems, one per line: kind, server, what is wrong and, in a                             ║
║                wide terminal, when it appeared. A problem that is fixed disappears from the                          ║
║                list and is written to the log as resolved.                                                           ║
║    Servers     every server, freshest first: name, state, when it last reported, its                                 ║
║                addresses (WireGuard first), uptime, last login, and when it was last                                 ║
║                upgraded. The updates line is red when updates are waiting.                                           ║
║                                                                                                                      ║
║  The line at the bottom shows the keys, when the last check ran and when the next one is due.                        ║
║  The dashboard needs a terminal of at least 120 x 36; a smaller one says so.                                         ║
║                                                                                                                      ║
║  Keys                                                                                                                ║
║                                                                                                                      ║
║    Dashboard                                                                                                         ║
║      Tab, Left, Right    switch between the Problems and the Servers pane                                            ║
║      Up, Down, Home      move in the focused pane                                                                    ║
║      Enter, d            details of the selected server (from either pane)                                           ║
╚══════════════════════════════════════════════════════════════════════════════════════════════════════════════════════╝
 ↑↓ PgUp/PgDn scroll · a About stix · Esc back
```

## About (a in help), 120x36

```text
╔ About stix ══════════════════════════════════════════════════════════════════════════════════════════════════════════╗
║                                                                                                                      ║
║                        /\                                                                                            ║
║                       /  \          /\                                                                               ║
║     _________________/    \        /  \    ____________________                                                      ║
║                            \      /    \  /                                                                          ║
║                             \    /      \/                                                                           ║
║                              \__/                                                                                    ║
║                                                                                                                      ║
║     V I T A L S T A T I S T I X      exception-only server monitor                                                   ║
║                                                                                                                      ║
║  Version    0.1.0, built from commit abc1234 of 2026-12-19                                                           ║
║  Copyright  © 2026 Painted Dog TV (Pty) Ltd                                                                          ║
║  Licence    Apache License 2.0, the LICENSE file in the source                                                       ║
║  Source     https://github.com/odofad/Vitalstatistix                                                                 ║
║  Family     Magvault (camera media archive), MagPlay (player), MagStudio (rules, backups)                            ║
║                                                                                                                      ║
║  Built from 163 Rust crates (every one by name: stix about):                                                         ║
║    103  Apache-2.0 OR MIT                                                                                            ║
║     47  MIT                                                                                                          ║
║      2  Apache-2.0 OR Apache-2.0 WITH LLVM-exception OR MIT                                                          ║
║     11  under other open licences                                                                                    ║
║                                                                                                                      ║
║  Runs, not included (each only where it is installed):                                                               ║
║    OpenSSH (scp, ssh, sshd)            BSD               systemd (journalctl, systemctl)     LGPL-2.1+               ║
║    util-linux (flock, runuser, last)   GPL-2.0           GNU coreutils (timeout, install)    GPL-3.0                 ║
║    iputils (ping)                      GPL-2.0+ and BSD  smartmontools (smartctl)            GPL-2.0                 ║
║    OpenZFS (zpool)                     CDDL-1.0          fail2ban (fail2ban-client)          GPL-2.0                 ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
║                                                                                                                      ║
╚══════════════════════════════════════════════════════════════════════════════════════════════════════════════════════╝
 ↑↓ scroll · Esc back to help
```

## Hub unreachable, 120x36

```text
┌ Time ────────────────┐┌ Vitalstatistix ──────────────────────┐┌ Servers (9) ─────────────────────────────────────────┐
│ 2026-12-17  17:32    ││     Vitalstatistix  ·  stix 0.1.0    ││ ==================================================== │
└──────────────────────┘└──────────────────────────────────────┘│ ▶ hub01         fresh    17:31 · 1m ago              │
┌ Hub ─────────────────────────────────────────────────────────┐│   10.8.0.1                                           │
│ ● unreachable   10.8.0.1                                     ││   up 41d 2h   last login: admin  2026-12-17 09:05    │
│ ssh: connect to host 10.8.0.1 port 22: No route to host; sc… ││   updates: 2026-12-14                                │
│ Hub problems: none                                           ││ ==================================================== │
└──────────────────────────────────────────────────────────────┘│   dl385         fresh    17:30 · 2m ago              │
╔ Problems (13) ═══════════════════════════════════════════════╗│   10.8.0.12  192.168.1.50                            │
║ ▶ HUB       10.8.0.1  unreachable: ssh: connect to host 10.… ║│   up 14d 3h   last login: admin  2026-12-17 14:22    │
║   OFFLINE   backup02  no vitals for 15 h                     ║│   updates: 2026-12-14  (updates available)           │
║   OFFLINE   nas01     no vitals for 47 min                   ║│ ==================================================== │
║   STALE     pve02     no vitals for 26 min                   ║│   gw02          fresh    17:30 · 2m ago              │
║   ZFS       dl385     a ZFS pool is not healthy              ║│   10.8.0.20  203.0.113.7                             │
║   SMART     dl385     a drive reports a SMART failure        ║│   up 62d 9h   last login: admin  2026-12-17 16:10    │
║   UNIT      media01   jellyfin.service failed                ║│   updates: 2026-12-14                                │
║   MAGVAULT  dl385     zmag-02 drive 314AKTRKFWCC failing     ║│ ==================================================== │
║   LOGINS    gw02      14 failed SSH logins in the last hour  ║│   build01       fresh    17:29 · 3m ago              │
║   FAIL2BAN  gw02      3 addresses banned                     ║│   10.8.0.31                                          │
║   CPU       build01   load 19.5 on 8 cores for 30 min        ║│   up 5d 1h   last login: ci  2026-12-17 17:02        │
║   MEM       build01   memory 93% used for 30 min             ║│   updates: 2026-12-14                                │
║   GPU       ai01      GPU 91% busy for 30 min                ║│ ==================================================== │
║                                                              ║│   media01       fresh    17:29 · 3m ago              │
║                                                              ║│   10.8.0.40  192.168.1.60                            │
║                                                              ║│   up 41d 2h   last login: admin  2026-12-16 21:48    │
║                                                              ║│   updates: 2026-12-14                                │
║                                                              ║│ ==================================================== │
║                                                              ║│   ai01          fresh    17:28 · 4m ago              │
║                                                              ║│   10.8.0.55                                          │
║                                                              ║│   up 3d 20h   last login: admin  2026-12-17 13:40    │
║                                                              ║│   updates: 2026-12-14                                │
║                                                              ║│ ==================================================== │
║                                                              ║│                                                      │
║ Current problems only. Resolved ones are logged.             ║│ ↓ 3 more · fresh → stale → offline                   │
╚══════════════════════════════════════════════════════════════╝└──────────────────────────────────────────────────────┘
 ←→ / Tab pane · ↑↓ move · Enter/d detail · p ping · L log · r refresh · F1 help · q quit    checked 17:32 · next 17:42
```

## Terminal too small

```text
The terminal is 100×12; stix needs at least 120×36. Make the window larger, or press q to quit.











```
