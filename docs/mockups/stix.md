# Vitalstatistix (stix) TUI mockups (ratatui)

> **Drawn by the code.** Every screen below is the real dashboard drawn into ratatui's test
> backend with placeholder servers (`src/tui/mockups.rs`); a test fails when the code and this
> file differ. After a deliberate change: `STIX_WRITE_MOCKUPS=1 cargo test mockups`.
> Colours do not show here. The marks carry the same: ✓ is green, ● blue, ! yellow, ✖ red, ○ and
> — grey. Values are bright, labels and times grey, borders dark. The pane in use has a blue border
> and title, or a double border in a terminal without colours, as in the last drawing. The selected
> row stands on a bar.

Behaviour source of truth is `docs/PLAN.md`; the help text is `share/help.txt`. Exception-only:
the Problems list shows only what is wrong; every server stays visible in the Servers pane.

## Layout

- **Top row:** the local time, and the program name and version.
- **Hub:** reachable or not (with ssh's reason when not), the age of the hub's own file (the
  server whose IPs include the hub address), and problems on the hub machine itself.
- **Problems:** current problems only, ordered by kind, then server; an app's lines in the
  app's own order. "since" (from the problem log) shows in the wide layout only; "before" a time
  when no older sample says that it wasn't there yet.
- **Servers:** every server with a file, freshest first; four lines each between `=` rules.
  After them, with a ! and not counted, the expected servers without one, by name.
- **Detail** (Enter or d, from either pane): every value of the server's file, its app health,
  recent sudo use (who and when, never the command) and its current problems.
- **Log** (l or L): the last noticed first, in local time; a problem found late can carry an
  earlier time than the line below it, or "before" one. c clears but keeps open
  problems (asks first), e exports to `~/stix-log-<date>-<time>.txt`.
- **Ping** (p, Servers pane or Detail): 4 packets to the server's first address, WireGuard first.
- **Help** (F1 or ?) and **About** (a in help).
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
| l / L | Log; there c clear, e export |
| F1 / ? | Help; there a About |

## Dashboard, 150x42

```text
╭ Time ────────────────╮╭ Vitalstatistix ──────────────────────────────────────╮╭ Servers (9) ───────────────────────────────────────────────────────╮
│ 17 Dec 2026  17:32   ││             Vitalstatistix  ·  stix X.Y.Z            ││ ================================================================== │
╰──────────────────────╯╰──────────────────────────────────────────────────────╯│▶ hub01          ✓ fresh   17:31 · 1m ago                           │
╭ Hub ─────────────────────────────────────────────────────────────────────────╮│  10.8.0.1                                                          │
│ ✓ reachable   hub01 file: ✓ fresh 1m ago                                     ││  up 41d 2h   last login: admin  17 Dec 2026 09:05                  │
│ Hub problems: ✓ none                                                         ││  last upgrade: 14 Dec 2026                                         │
│                                                                              ││ ================================================================== │
╰──────────────────────────────────────────────────────────────────────────────╯│  dl385          ✓ fresh   17:30 · 2m ago                           │
╭ Problems (15) ───────────────────────────────────────────────────────────────╮│  10.8.0.12  192.168.1.50                                           │
│  ✖ OFFLINE   backup02  no vitals for 15 h                       since 16 Dec ││  up 14d 3h   last login: admin  17 Dec 2026 14:22                  │
│  ✖ OFFLINE   nas01     no vitals for 47 min                      since 16:58 ││  last upgrade: 14 Dec 2026  ·  ! updates waiting                   │
│  ! MISSING   web03     no file on the hub                        since 17:00 ││ ================================================================== │
│  ! STALE     pve02     no vitals for 26 min                      since 17:22 ││  gw02           ✓ fresh   17:30 · 2m ago                           │
│  ✖ ZFS       dl385     a ZFS pool is not healthy                 since 16:50 ││  10.8.0.20  203.0.113.7                                            │
│▶ ✖ SMART     dl385     a drive reports a SMART failure           since 16:50 ││  up 62d 9h   last login: admin  17 Dec 2026 16:10                  │
│  ✖ DISK      media01   root disk 93% full                       before 16:40 ││  last upgrade: 14 Dec 2026                                         │
│  ! UNIT      media01   jellyfin.service failed                  before 16:40 ││ ================================================================== │
│  ! MAGVAULT  dl385     zmag-02 drive 314AKTRKFWCC failing        since 17:10 ││  build01        ✓ fresh   17:29 · 3m ago                           │
│  ! LOGINS    gw02      14 failed SSH logins in the last hour     since 17:05 ││  10.8.0.31                                                         │
│  ! FAIL2BAN  gw02      3 addresses banned                        since 17:05 ││  up 5d 1h   last login: ci  17 Dec 2026 17:02                      │
│  ! CLOCK     build01   clock 7 min ahead of the hub's            since 17:00 ││  last upgrade: 14 Dec 2026                                         │
│  ! CPU       build01   load 19.5 on 8 cores for 30 min           since 17:00 ││ ================================================================== │
│  ! MEM       build01   memory 93% used for 30 min                since 17:00 ││  media01        ✓ fresh   17:29 · 3m ago                           │
│  ! GPU       ai01      GPU 91% busy for 30 min                   since 17:00 ││  10.8.0.40  192.168.1.60                                           │
│                                                                              ││  up 41d 2h   last login: admin  16 Dec 2026 21:48                  │
│                                                                              ││  last upgrade: 14 Dec 2026                                         │
│                                                                              ││ ================================================================== │
│                                                                              ││  ai01           ✓ fresh   17:28 · 4m ago                           │
│                                                                              ││  10.8.0.55                                                         │
│                                                                              ││  up 3d 20h   last login: admin  17 Dec 2026 13:40                  │
│                                                                              ││  last upgrade: 14 Dec 2026                                         │
│                                                                              ││ ================================================================== │
│                                                                              ││  pve02          ! stale   17:06 · 26m ago                          │
│                                                                              ││  10.8.0.14  192.168.1.51                                           │
│                                                                              ││  up 41d 2h   last login: admin  9 Dec 2026 20:11                   │
│                                                                              ││  last upgrade: 14 Dec 2026  ·  ! updates waiting                   │
│                                                                              ││ ================================================================== │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│ Current problems only. Resolved ones are logged.                             ││ ↓ 3 more · fresh → stale → offline                                 │
╰──────────────────────────────────────────────────────────────────────────────╯╰────────────────────────────────────────────────────────────────────╯
 ←→ / Tab pane · ↑↓ move · Enter/d detail · p ping · l log · r refresh · F1 help · q quit                                  checked 17:32 · next 17:42
```

## Server detail (Enter or d), 150x42

```text
╭ Detail · gw02 ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                                                                                                                                                    │
│  State                                                                    Logins and activity                                                      │
│  state          ✓ fresh                                                   last login     admin  17 Dec 2026 16:10                                  │
│  last report    17 Dec 2026 17:30 · 2m ago                                failed logins  14 in the last hour                                       │
│  hostname       gw02                                                      fail2ban       ! 3 banned                                                │
│  uptime         up 62d 9h                                                                                                                          │
│  IPs            10.8.0.20  203.0.113.7                                    Recent sudo (who and when)                                               │
│                                                                           17 Dec 2026 16:11  admin                                                 │
│  Resources                                                                17 Dec 2026 16:14  admin                                                 │
│  load           0.76  (1 core)                                                                                                                     │
│  load %         76 %                                                      Current problems (2)                                                     │
│  memory used    22 %                                                      ! LOGINS    14 failed SSH logins in the last hour                        │
│  root disk      26 %  ·  home disk 48 %                                   ! FAIL2BAN  3 addresses banned                                           │
│  GPU            — not present                                                                                                                      │
│                                                                                                                                                    │
│  Health                                                                                                                                            │
│  ZFS            — no pools                                                                                                                         │
│  failed units   ✓ none                                                                                                                             │
│  SMART (daily)  — not checked (no smartctl or SMART disk)                                                                                          │
│  updates        last 14 Dec 2026 · ✓ no updates waiting                                                                                            │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
╰────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
 Esc back · ↑↓ scroll · p ping · r refresh · F1 help
```

## Full log (l), 150x42

```text
╭ Log · history ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│  date and time      event       kind       server          detail                                                                                  │
│  17 Dec 2026 16:50  ✖ APPEARED  SMART      dl385           a drive reports a SMART failure                                                         │
│  17 Dec 2026 16:50  ✖ APPEARED  ZFS        dl385           a ZFS pool is not healthy                                                               │
│  17 Dec 2026 16:58  ✖ APPEARED  OFFLINE    nas01           no vitals for 36 min                                                                    │
│       before 16:40  ! APPEARED  UNIT       media01         jellyfin.service failed                                                                 │
│  17 Dec 2026 15:20  ✓ RESOLVED  GPU        ai01            GPU 91% busy for 30 min                                                                 │
│  17 Dec 2026 14:02  ! APPEARED  GPU        ai01            GPU 91% busy for 30 min                                                                 │
│  17 Dec 2026 11:48  ✓ RESOLVED  STALE      pve02           no vitals for 16 min                                                                    │
│  17 Dec 2026 11:22  ! APPEARED  STALE      pve02           no vitals for 16 min                                                                    │
│  16 Dec 2026 23:40  ✓ RESOLVED  UNIT       media01         plex.service failed                                                                     │
│  16 Dec 2026 23:10  ! APPEARED  UNIT       media01         plex.service failed                                                                     │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
╰────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
 ↑↓ scroll · PgUp/PgDn page · c clear · e export · Esc back · F1 help
```

## Clear the log (c on the log screen), 150x42

```text
╭ Log · history ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│  date and time      event       kind       server          detail                                                                                  │
│  17 Dec 2026 16:50  ✖ APPEARED  SMART      dl385           a drive reports a SMART failure                                                         │
│  17 Dec 2026 16:50  ✖ APPEARED  ZFS        dl385           a ZFS pool is not healthy                                                               │
│  17 Dec 2026 16:58  ✖ APPEARED  OFFLINE    nas01           no vitals for 36 min                                                                    │
│       before 16:40  ! APPEARED  UNIT       media01         jellyfin.service failed                                                                 │
│  17 Dec 2026 15:20  ✓ RESOLVED  GPU        ai01            GPU 91% busy for 30 min                                                                 │
│  17 Dec 2026 14:02  ! APPEARED  GPU        ai01            GPU 91% busy for 30 min                                                                 │
│  17 Dec 2026 11:48  ✓ RESOLVED  STALE      pve02           no vitals for 16 min                                                                    │
│  17 Dec 2026 11:22  ! APPEARED  STALE      pve02           no vitals for 16 min                                                                    │
│  16 Dec 2026 23:40  ✓ RESOLVED  UNIT       media01         plex.service failed                                                                     │
│  16 Dec 2026 23:10  ! APPEARED  UNIT       media01         plex.service failed                                                                     │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                             ╭ Clear log ─────────────────────────────────────────────────────────────────────────────╮                             │
│                             │                                                                                        │                             │
│                             │  Clear the problem log?                                                                │                             │
│                             │  Lines for problems that are still open are kept, so they are not logged as new.       │                             │
│                             │                                                                                        │                             │
│                             │  y  clear       any other key  keep it                                                 │                             │
│                             ╰────────────────────────────────────────────────────────────────────────────────────────╯                             │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
╰────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
 ↑↓ scroll · PgUp/PgDn page · c clear · e export · Esc back · F1 help
```

## Dashboard, 120x36

```text
╭ Time ────────────────╮╭ Vitalstatistix ──────────────────────╮╭ Servers (9) ─────────────────────────────────────────╮
│ 17 Dec 2026  17:32   ││     Vitalstatistix  ·  stix X.Y.Z    ││ ==================================================== │
╰──────────────────────╯╰──────────────────────────────────────╯│▶ hub01          ✓ fresh   17:31 · 1m ago             │
╭ Hub ─────────────────────────────────────────────────────────╮│  10.8.0.1                                            │
│ ✓ reachable   hub01 file: ✓ fresh 1m ago                     ││  up 41d 2h   last login: admin  17 Dec 2026 09:05    │
│ Hub problems: ✓ none                                         ││  last upgrade: 14 Dec 2026                           │
│                                                              ││ ==================================================== │
╰──────────────────────────────────────────────────────────────╯│  dl385          ✓ fresh   17:30 · 2m ago             │
╭ Problems (15) ───────────────────────────────────────────────╮│  10.8.0.12  192.168.1.50                             │
│  ✖ OFFLINE   backup02  no vitals for 15 h                    ││  up 14d 3h   last login: admin  17 Dec 2026 14:22    │
│  ✖ OFFLINE   nas01     no vitals for 47 min                  ││  last upgrade: 14 Dec 2026  ·  ! updates waiting     │
│  ! MISSING   web03     no file on the hub                    ││ ==================================================== │
│  ! STALE     pve02     no vitals for 26 min                  ││  gw02           ✓ fresh   17:30 · 2m ago             │
│  ✖ ZFS       dl385     a ZFS pool is not healthy             ││  10.8.0.20  203.0.113.7                              │
│▶ ✖ SMART     dl385     a drive reports a SMART failure       ││  up 62d 9h   last login: admin  17 Dec 2026 16:10    │
│  ✖ DISK      media01   root disk 93% full                    ││  last upgrade: 14 Dec 2026                           │
│  ! UNIT      media01   jellyfin.service failed               ││ ==================================================== │
│  ! MAGVAULT  dl385     zmag-02 drive 314AKTRKFWCC failing    ││  build01        ✓ fresh   17:29 · 3m ago             │
│  ! LOGINS    gw02      14 failed SSH logins in the last hour ││  10.8.0.31                                           │
│  ! FAIL2BAN  gw02      3 addresses banned                    ││  up 5d 1h   last login: ci  17 Dec 2026 17:02        │
│  ! CLOCK     build01   clock 7 min ahead of the hub's        ││  last upgrade: 14 Dec 2026                           │
│  ! CPU       build01   load 19.5 on 8 cores for 30 min       ││ ==================================================== │
│  ! MEM       build01   memory 93% used for 30 min            ││  media01        ✓ fresh   17:29 · 3m ago             │
│  ! GPU       ai01      GPU 91% busy for 30 min               ││  10.8.0.40  192.168.1.60                             │
│                                                              ││  up 41d 2h   last login: admin  16 Dec 2026 21:48    │
│                                                              ││  last upgrade: 14 Dec 2026                           │
│                                                              ││ ==================================================== │
│                                                              ││  ai01           ✓ fresh   17:28 · 4m ago             │
│                                                              ││  10.8.0.55                                           │
│                                                              ││  up 3d 20h   last login: admin  17 Dec 2026 13:40    │
│                                                              ││  last upgrade: 14 Dec 2026                           │
│                                                              ││ ==================================================== │
│                                                              ││                                                      │
│ Current problems only. Resolved ones are logged.             ││ ↓ 4 more · fresh → stale → offline                   │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 ←→ / Tab pane · ↑↓ move · Enter/d detail · p ping · l log · r refresh · F1 help · q quit    checked 17:32 · next 17:42
```

## Server detail (Enter or d), 120x36

```text
╭ Detail · gw02 ───────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                                                                                                                      │
│  State                                                     Logins and activity                                       │
│  state          ✓ fresh                                    last login     admin  17 Dec 2026 16:10                   │
│  last report    17 Dec 2026 17:30 · 2m ago                 failed logins  14 in the last hour                        │
│  hostname       gw02                                       fail2ban       ! 3 banned                                 │
│  uptime         up 62d 9h                                                                                            │
│  IPs            10.8.0.20  203.0.113.7                     Recent sudo (who and when)                                │
│                                                            17 Dec 2026 16:11  admin                                  │
│  Resources                                                 17 Dec 2026 16:14  admin                                  │
│  load           0.76  (1 core)                                                                                       │
│  load %         76 %                                       Current problems (2)                                      │
│  memory used    22 %                                       ! LOGINS    14 failed SSH logins in the last hour         │
│  root disk      26 %  ·  home disk 48 %                    ! FAIL2BAN  3 addresses banned                            │
│  GPU            — not present                                                                                        │
│                                                                                                                      │
│  Health                                                                                                              │
│  ZFS            — no pools                                                                                           │
│  failed units   ✓ none                                                                                               │
│  SMART (daily)  — not checked (no smartctl or SMART disk)                                                            │
│  updates        last 14 Dec 2026 · ✓ no updates waiting                                                              │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
 Esc back · ↑↓ scroll · p ping · r refresh · F1 help
```

## Full log (l), 120x36

```text
╭ Log · history ───────────────────────────────────────────────────────────────────────────────────────────────────────╮
│  date and time      event       kind       server          detail                                                    │
│  17 Dec 2026 16:50  ✖ APPEARED  SMART      dl385           a drive reports a SMART failure                           │
│  17 Dec 2026 16:50  ✖ APPEARED  ZFS        dl385           a ZFS pool is not healthy                                 │
│  17 Dec 2026 16:58  ✖ APPEARED  OFFLINE    nas01           no vitals for 36 min                                      │
│       before 16:40  ! APPEARED  UNIT       media01         jellyfin.service failed                                   │
│  17 Dec 2026 15:20  ✓ RESOLVED  GPU        ai01            GPU 91% busy for 30 min                                   │
│  17 Dec 2026 14:02  ! APPEARED  GPU        ai01            GPU 91% busy for 30 min                                   │
│  17 Dec 2026 11:48  ✓ RESOLVED  STALE      pve02           no vitals for 16 min                                      │
│  17 Dec 2026 11:22  ! APPEARED  STALE      pve02           no vitals for 16 min                                      │
│  16 Dec 2026 23:40  ✓ RESOLVED  UNIT       media01         plex.service failed                                       │
│  16 Dec 2026 23:10  ! APPEARED  UNIT       media01         plex.service failed                                       │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
 ↑↓ scroll · PgUp/PgDn page · c clear · e export · Esc back · F1 help
```

## Ping (p), 150x42

```text
╭ Time ────────────────╮╭ Vitalstatistix ──────────────────────────────────────╮╭ Ping · gw02 10.8.0.20 ─────────────────────────────────────────────╮
│ 17 Dec 2026  17:32   ││             Vitalstatistix  ·  stix X.Y.Z            ││                                                                    │
╰──────────────────────╯╰──────────────────────────────────────────────────────╯│  PING 10.8.0.20 (10.8.0.20) 56(84) bytes of data.                  │
╭ Hub ─────────────────────────────────────────────────────────────────────────╮│  64 bytes from 10.8.0.20: icmp_seq=1 ttl=64 time=0.412 ms          │
│ ✓ reachable   hub01 file: ✓ fresh 1m ago                                     ││  64 bytes from 10.8.0.20: icmp_seq=2 ttl=64 time=0.388 ms          │
│ Hub problems: ✓ none                                                         ││  64 bytes from 10.8.0.20: icmp_seq=3 ttl=64 time=0.401 ms          │
│                                                                              ││  64 bytes from 10.8.0.20: icmp_seq=4 ttl=64 time=0.395 ms          │
╰──────────────────────────────────────────────────────────────────────────────╯│  --- 10.8.0.20 ping statistics ---                                 │
╭ Problems (15) ───────────────────────────────────────────────────────────────╮│  4 packets transmitted, 4 received, 0% packet loss, time 3004ms    │
│  ✖ OFFLINE   backup02  no vitals for 15 h                       since 16 Dec ││                                                                    │
│  ✖ OFFLINE   nas01     no vitals for 47 min                      since 16:58 ││  any key closes                                                    │
│  ! MISSING   web03     no file on the hub                        since 17:00 ││                                                                    │
│  ! STALE     pve02     no vitals for 26 min                      since 17:22 ││                                                                    │
│  ✖ ZFS       dl385     a ZFS pool is not healthy                 since 16:50 ││                                                                    │
│  ✖ SMART     dl385     a drive reports a SMART failure           since 16:50 ││                                                                    │
│  ✖ DISK      media01   root disk 93% full                       before 16:40 ││                                                                    │
│  ! UNIT      media01   jellyfin.service failed                  before 16:40 ││                                                                    │
│  ! MAGVAULT  dl385     zmag-02 drive 314AKTRKFWCC failing        since 17:10 ││                                                                    │
│  ! LOGINS    gw02      14 failed SSH logins in the last hour     since 17:05 ││                                                                    │
│  ! FAIL2BAN  gw02      3 addresses banned                        since 17:05 ││                                                                    │
│  ! CLOCK     build01   clock 7 min ahead of the hub's            since 17:00 ││                                                                    │
│  ! CPU       build01   load 19.5 on 8 cores for 30 min           since 17:00 ││                                                                    │
│  ! MEM       build01   memory 93% used for 30 min                since 17:00 ││                                                                    │
│  ! GPU       ai01      GPU 91% busy for 30 min                   since 17:00 ││                                                                    │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│ Current problems only. Resolved ones are logged.                             ││                                                                    │
╰──────────────────────────────────────────────────────────────────────────────╯╰────────────────────────────────────────────────────────────────────╯
 ←→ / Tab pane · ↑↓ move · Enter/d detail · p ping · l log · r refresh · F1 help · q quit                                  checked 17:32 · next 17:42
```

## Help (F1 or ?), 120x36, first page

```text
╭ Help · stix ─────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                                                                                                                      │
│  stix in a nutshell                                                                                                  │
│                                                                                                                      │
│  stix keeps an eye on your servers and tells you only what needs attention.                                          │
│                                                                                                                      │
│  Every server writes a small "vitals" file every 10 minutes (load, memory, disks, failed                             │
│  services, logins, updates and more) and copies it to one central machine, the hub. Whenever                         │
│  you look, stix fetches those files from the hub, checks them, and lists what is wrong.                              │
│                                                                                                                      │
│    - Nothing to see means nothing is wrong. A healthy server never appears under Problems.                           │
│    - Every server is still listed in the Servers pane, so you can always check on one.                               │
│    - Each problem stays on the list until it is fixed, and every change is written to a log.                         │
│                                                                                                                      │
│  There are three roles. A machine can have more than one.                                                            │
│                                                                                                                      │
│    hub      collects the files. One per network. It also reports on itself.                                          │
│    node     a server being watched. It sends its file to the hub every 10 minutes.                                   │
│    client   a machine you watch from, such as your laptop. It reads the hub's files.                                 │
│                                                                                                                      │
│  There is no list of servers to keep up to date: a server shows up as soon as it sends its                           │
│  first file, and a retired one is removed with one command on the hub.                                               │
│                                                                                                                      │
│  Getting started                                                                                                     │
│                                                                                                                      │
│  1. Install stix on every machine:                                                                                   │
│       sudo add-apt-repository ppa:odofad/stable                                                                      │
│       sudo apt install stix                                                                                          │
│     Upgrades come with the normal `sudo apt upgrade`.                                                                │
│                                                                                                                      │
│     To build from the source instead (as your normal user):                                                          │
│       sudo apt install git cargo rustc                                                                               │
│       git clone https://github.com/odofad/Vitalstatistix                                                             │
│       cd Vitalstatistix                                                                                              │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
 ↑↓ PgUp/PgDn scroll · a About stix · Esc back
```

## About (a in help), 120x36

```text
╭ About stix ──────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                              /\                                                                                      │
│                             /  \          /\                                                                         │
│           _________________/    \        /  \    ____________________                                                │
│                                  \      /    \  /                                                                    │
│                                   \    /      \/                                                                     │
│                                    \__/                                                                              │
│                                                                                                                      │
│           V I T A L S T A T I S T I X      exception-only server monitor                                             │
│                                                                                                                      │
│        Version    0.1.5-rc.1, built from commit abc1234 of 19 Dec 2026                                               │
│        Copyright  © 2026 Painted Dog TV (Pty) Ltd                                                                    │
│        Licence    Apache License 2.0, the LICENSE file in the source                                                 │
│        Source     https://github.com/odofad/Vitalstatistix                                                           │
│                                                                                                                      │
│        Built from 81 Rust crates (every one by name: stix about):                                                    │
│           55  Apache-2.0 OR MIT                                                                                      │
│           20  MIT                                                                                                    │
│            2  Apache-2.0 OR Apache-2.0 WITH LLVM-exception OR MIT                                                    │
│            4  under other open licences                                                                              │
│                                                                                                                      │
│        Runs, not included (each only where it is installed):                                                         │
│          OpenSSH (scp, ssh, sshd)            BSD               systemd (journalctl, systemctl)     LGPL-2.1+         │
│          util-linux (flock, runuser, last)   GPL-2.0           GNU coreutils (timeout, install)    GPL-3.0           │
│          iputils (ping)                      GPL-2.0+ and BSD  smartmontools (smartctl)            GPL-2.0           │
│          OpenZFS (zpool)                     CDDL-1.0          fail2ban (fail2ban-client)          GPL-2.0           │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
 ↑↓ scroll · Esc back to help
```

## Enter on an expected server without a file, 120x36

```text
╭ Time ────────────────╮╭ Vitalstatistix ──────────────────────╮╭ Servers (9) ─────────────────────────────────────────╮
│ 17 Dec 2026  17:32   ││     Vitalstatistix  ·  stix X.Y.Z    ││ ==================================================== │
╰──────────────────────╯╰──────────────────────────────────────╯│  media01        ✓ fresh   17:29 · 3m ago             │
╭ Hub ─────────────────────────────────────────────────────────╮│  10.8.0.40  192.168.1.60                             │
│ ✓ reachable   hub01 file: ✓ fresh 1m ago                     ││  up 41d 2h   last login: admin  16 Dec 2026 21:48    │
│ Hub problems: ✓ none                                         ││  last upgrade: 14 Dec 2026                           │
│                                                              ││ ==================================================== │
╰──────────────────────────────────────────────────────────────╯│  ai01           ✓ fresh   17:28 · 4m ago             │
╭ Problems (15) ───────────────────────────────────────────────╮│  10.8.0.55                                           │
│  ✖ OFFLINE   backup02  no vitals for 15 h                    ││  up 3d 20h   last login: admin  17 Dec 2026 13:40    │
│  ✖ OFFLINE   nas01     no vitals for 47 min                  ││  last upgrade: 14 Dec 2026                           │
│  ! MISSING   web03     no file on the hub                    ││ ==================================================== │
│  ! STALE     pve02     no vitals for 26 min                  ││  pve02          ! stale   17:06 · 26m ago            │
│  ✖ ZFS       dl385     a ZFS pool is not healthy             ││  10.8.0.14  192.168.1.51                             │
│  ✖ SMART     dl385     a drive reports a SMART failure       ││  up 41d 2h   last login: admin  9 Dec 2026 20:11     │
│  ✖ DISK      media01   root disk 93% full                    ││  last upgrade: 14 Dec 2026  ·  ! updates waiting     │
│  ! UNIT      media01   jellyfin.service failed               ││ ==================================================== │
│  ! MAGVAULT  dl385     zmag-02 drive 314AKTRKFWCC failing    ││  nas01          ✖ offline 16:45 · 47m ago            │
│  ! LOGINS    gw02      14 failed SSH logins in the last hour ││  10.8.0.16                                           │
│  ! FAIL2BAN  gw02      3 addresses banned                    ││  up 41d 2h   last login: admin  15 Dec 2026 10:00    │
│  ! CLOCK     build01   clock 7 min ahead of the hub's        ││  last upgrade: 14 Dec 2026                           │
│  ! CPU       build01   load 19.5 on 8 cores for 30 min       ││ ==================================================== │
│  ! MEM       build01   memory 93% used for 30 min            ││  backup02       ✖ offline 02:32 · 15h 0m ago         │
│  ! GPU       ai01      GPU 91% busy for 30 min               ││  10.8.0.18                                           │
│                                                              ││  up 41d 2h   last login: none                        │
│                                                              ││  last upgrade: 14 Dec 2026                           │
│                                                              ││ ==================================================== │
│                                                              ││▶ web03          ! no file on the hub                 │
│                                                              ││  —                                                   │
│                                                              ││  up —   last login: —                                │
│                                                              ││  last upgrade: —                                     │
│                                                              ││ ==================================================== │
│                                                              ││                                                      │
│ Current problems only. Resolved ones are logged.             ││ fresh → stale → offline                              │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 ←→ / Tab pane · ↑↓ move · Enter/d detail · p ping · l log · r refresh · F1 help · q qu… ! web03 has no file on the hub
```

## Hub unreachable, 120x36

```text
╭ Time ────────────────╮╭ Vitalstatistix ──────────────────────╮╭ Servers (9) ─────────────────────────────────────────╮
│ 17 Dec 2026  17:32   ││     Vitalstatistix  ·  stix X.Y.Z    ││ ==================================================== │
╰──────────────────────╯╰──────────────────────────────────────╯│▶ hub01          ✓ fresh   17:31 · 1m ago             │
╭ Hub ─────────────────────────────────────────────────────────╮│  10.8.0.1                                            │
│ ✖ unreachable   10.8.0.1                                     ││  up 41d 2h   last login: admin  17 Dec 2026 09:05    │
│ ssh: connect to host 10.8.0.1 port 22: No route to host; Co… ││  last upgrade: 14 Dec 2026                           │
│                                                              ││ ==================================================== │
╰──────────────────────────────────────────────────────────────╯│  dl385          ✓ fresh   17:30 · 2m ago             │
╭ Problems (16) ───────────────────────────────────────────────╮│  10.8.0.12  192.168.1.50                             │
│▶ ✖ HUB       10.8.0.1  unreachable: ssh: connect to host 10.…││  up 14d 3h   last login: admin  17 Dec 2026 14:22    │
│  ✖ OFFLINE   backup02  no vitals for 15 h                    ││  last upgrade: 14 Dec 2026  ·  ! updates waiting     │
│  ✖ OFFLINE   nas01     no vitals for 47 min                  ││ ==================================================== │
│  ! MISSING   web03     no file on the hub                    ││  gw02           ✓ fresh   17:30 · 2m ago             │
│  ! STALE     pve02     no vitals for 26 min                  ││  10.8.0.20  203.0.113.7                              │
│  ✖ ZFS       dl385     a ZFS pool is not healthy             ││  up 62d 9h   last login: admin  17 Dec 2026 16:10    │
│  ✖ SMART     dl385     a drive reports a SMART failure       ││  last upgrade: 14 Dec 2026                           │
│  ✖ DISK      media01   root disk 93% full                    ││ ==================================================== │
│  ! UNIT      media01   jellyfin.service failed               ││  build01        ✓ fresh   17:29 · 3m ago             │
│  ! MAGVAULT  dl385     zmag-02 drive 314AKTRKFWCC failing    ││  10.8.0.31                                           │
│  ! LOGINS    gw02      14 failed SSH logins in the last hour ││  up 5d 1h   last login: ci  17 Dec 2026 17:02        │
│  ! FAIL2BAN  gw02      3 addresses banned                    ││  last upgrade: 14 Dec 2026                           │
│  ! CLOCK     build01   clock 7 min ahead of the hub's        ││ ==================================================== │
│  ! CPU       build01   load 19.5 on 8 cores for 30 min       ││  media01        ✓ fresh   17:29 · 3m ago             │
│  ! MEM       build01   memory 93% used for 30 min            ││  10.8.0.40  192.168.1.60                             │
│  ! GPU       ai01      GPU 91% busy for 30 min               ││  up 41d 2h   last login: admin  16 Dec 2026 21:48    │
│                                                              ││  last upgrade: 14 Dec 2026                           │
│                                                              ││ ==================================================== │
│                                                              ││  ai01           ✓ fresh   17:28 · 4m ago             │
│                                                              ││  10.8.0.55                                           │
│                                                              ││  up 3d 20h   last login: admin  17 Dec 2026 13:40    │
│                                                              ││  last upgrade: 14 Dec 2026                           │
│                                                              ││ ==================================================== │
│                                                              ││                                                      │
│ Current problems only. Resolved ones are logged.             ││ ↓ 4 more · fresh → stale → offline                   │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 ←→ / Tab pane · ↑↓ move · Enter/d detail · p ping · l log · r refresh · F1 help · q quit    checked 17:32 · next 17:42
```

## Dashboard in a terminal without colours, 120x36

```text
╭ Time ────────────────╮╭ Vitalstatistix ──────────────────────╮╭ Servers (9) ─────────────────────────────────────────╮
│ 17 Dec 2026  17:32   ││     Vitalstatistix  ·  stix X.Y.Z    ││ ==================================================== │
╰──────────────────────╯╰──────────────────────────────────────╯│▶ hub01          ✓ fresh   17:31 · 1m ago             │
╭ Hub ─────────────────────────────────────────────────────────╮│  10.8.0.1                                            │
│ ✓ reachable   hub01 file: ✓ fresh 1m ago                     ││  up 41d 2h   last login: admin  17 Dec 2026 09:05    │
│ Hub problems: ✓ none                                         ││  last upgrade: 14 Dec 2026                           │
│                                                              ││ ==================================================== │
╰──────────────────────────────────────────────────────────────╯│  dl385          ✓ fresh   17:30 · 2m ago             │
╔ Problems (15) ═══════════════════════════════════════════════╗│  10.8.0.12  192.168.1.50                             │
║▶ ✖ OFFLINE   backup02  no vitals for 15 h                    ║│  up 14d 3h   last login: admin  17 Dec 2026 14:22    │
║  ✖ OFFLINE   nas01     no vitals for 47 min                  ║│  last upgrade: 14 Dec 2026  ·  ! updates waiting     │
║  ! MISSING   web03     no file on the hub                    ║│ ==================================================== │
║  ! STALE     pve02     no vitals for 26 min                  ║│  gw02           ✓ fresh   17:30 · 2m ago             │
║  ✖ ZFS       dl385     a ZFS pool is not healthy             ║│  10.8.0.20  203.0.113.7                              │
║  ✖ SMART     dl385     a drive reports a SMART failure       ║│  up 62d 9h   last login: admin  17 Dec 2026 16:10    │
║  ✖ DISK      media01   root disk 93% full                    ║│  last upgrade: 14 Dec 2026                           │
║  ! UNIT      media01   jellyfin.service failed               ║│ ==================================================== │
║  ! MAGVAULT  dl385     zmag-02 drive 314AKTRKFWCC failing    ║│  build01        ✓ fresh   17:29 · 3m ago             │
║  ! LOGINS    gw02      14 failed SSH logins in the last hour ║│  10.8.0.31                                           │
║  ! FAIL2BAN  gw02      3 addresses banned                    ║│  up 5d 1h   last login: ci  17 Dec 2026 17:02        │
║  ! CLOCK     build01   clock 7 min ahead of the hub's        ║│  last upgrade: 14 Dec 2026                           │
║  ! CPU       build01   load 19.5 on 8 cores for 30 min       ║│ ==================================================== │
║  ! MEM       build01   memory 93% used for 30 min            ║│  media01        ✓ fresh   17:29 · 3m ago             │
║  ! GPU       ai01      GPU 91% busy for 30 min               ║│  10.8.0.40  192.168.1.60                             │
║                                                              ║│  up 41d 2h   last login: admin  16 Dec 2026 21:48    │
║                                                              ║│  last upgrade: 14 Dec 2026                           │
║                                                              ║│ ==================================================== │
║                                                              ║│  ai01           ✓ fresh   17:28 · 4m ago             │
║                                                              ║│  10.8.0.55                                           │
║                                                              ║│  up 3d 20h   last login: admin  17 Dec 2026 13:40    │
║                                                              ║│  last upgrade: 14 Dec 2026                           │
║                                                              ║│ ==================================================== │
║                                                              ║│                                                      │
║ Current problems only. Resolved ones are logged.             ║│ ↓ 4 more · fresh → stale → offline                   │
╚══════════════════════════════════════════════════════════════╝╰──────────────────────────────────────────────────────╯
 ←→ / Tab pane · ↑↓ move · Enter/d detail · p ping · l log · r refresh · F1 help · q quit    checked 17:32 · next 17:42
```

## Terminal too small

```text
The terminal is 100×12; stix needs at least 120×36. Make the window larger, or press q to quit.











```
