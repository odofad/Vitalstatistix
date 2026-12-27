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

- **Header**, on every page: the page and what is open on it, on the dashboard with how many
  problems are serious (✖) and how many are warnings (!); then this computer's name, whether the
  hub can be reached, and when stix last checked and checks next. After a check that failed it
  shows the time of the last good one.
- **Foot line**, on every page: the keys that do something right now, the likeliest first. A
  message takes its place until the next key or check.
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
 stix   Servers ✖ 5 ! 10                                                                    laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭ Hub ─────────────────────────────────────────────────────────────────────────╮╭ Servers 9 ─────────────────────────────────────────────────────────╮
│ ✓ reachable   hub01 file: ✓ fresh 1m ago                                     ││ ================================================================== │
│ Hub problems: ✓ none                                                         ││▶ hub01          ✓ fresh   17:31 · 1m ago                           │
│                                                                              ││  10.8.0.1                                                          │
╰──────────────────────────────────────────────────────────────────────────────╯│  up 41d 2h   last login: admin  17 Dec 2026 09:05                  │
╭ Problems 15 ─────────────────────────────────────────────────────────────────╮│  last upgrade: 14 Dec 2026                                         │
│  ✖ OFFLINE   backup02  no vitals for 15 h                       since 16 Dec ││ ================================================================== │
│  ✖ OFFLINE   nas01     no vitals for 47 min                      since 16:58 ││  dl385          ✓ fresh   17:30 · 2m ago                           │
│  ! MISSING   web03     no file on the hub                        since 17:00 ││  10.8.0.12  192.168.1.50                                           │
│  ! STALE     pve02     no vitals for 26 min                      since 17:22 ││  up 14d 3h   last login: admin  17 Dec 2026 14:22                  │
│  ✖ ZFS       dl385     a ZFS pool is not healthy                 since 16:50 ││  last upgrade: 14 Dec 2026  ·  ! updates waiting                   │
│▶ ✖ SMART     dl385     a drive reports a SMART failure           since 16:50 ││ ================================================================== │
│  ✖ DISK      media01   root disk 93% full                       before 16:40 ││  gw02           ✓ fresh   17:30 · 2m ago                           │
│  ! UNIT      media01   jellyfin.service failed                  before 16:40 ││  10.8.0.20  203.0.113.7                                            │
│  ! MAGVAULT  dl385     zmag-02 drive EXAMPLE0001 failing         since 17:10 ││  up 62d 9h   last login: admin  17 Dec 2026 16:10                  │
│  ! LOGINS    gw02      14 failed SSH logins in the last hour     since 17:05 ││  last upgrade: 14 Dec 2026                                         │
│  ! FAIL2BAN  gw02      3 addresses banned                        since 17:05 ││ ================================================================== │
│  ! CLOCK     build01   clock 7 min ahead of the hub's            since 17:00 ││  build01        ✓ fresh   17:29 · 3m ago                           │
│  ! CPU       build01   load 19.5 on 8 cores for 30 min           since 17:00 ││  10.8.0.31                                                         │
│  ! MEM       build01   memory 93% used for 30 min                since 17:00 ││  up 5d 1h   last login: ci  17 Dec 2026 17:02                      │
│  ! GPU       ai01      GPU 91% busy for 30 min                   since 17:00 ││  last upgrade: 14 Dec 2026                                         │
│                                                                              ││ ================================================================== │
│                                                                              ││  media01        ✓ fresh   17:29 · 3m ago                           │
│                                                                              ││  10.8.0.40  192.168.1.60                                           │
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
│ Current problems only. Resolved ones are logged.                             ││ ↓ 3 more · fresh → stale → offline                                 │
╰──────────────────────────────────────────────────────────────────────────────╯╰────────────────────────────────────────────────────────────────────╯
 Enter details   Tab servers   l log   r check now   F1 all keys   q quit
```

## Server detail (Enter or d), 150x42

```text
 stix   Servers > gw02                                                                      laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭ Details ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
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
╰────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
 Esc back   p ping   r check now   F1 all keys
```

## Full log (l), 150x42

```text
 stix   Servers > Problem log                                                               laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭ Problem log ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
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
╰────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
 Esc back   e export   c clear   r check now   F1 all keys
```

## Clear the log (c on the log screen), 150x42

```text
 stix   Servers > Problem log                                                               laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭ Problem log ───────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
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
 y clear   any other key keep it
```

## Dashboard, 120x36

```text
 stix   Servers ✖ 5 ! 10                                      laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭ Hub ─────────────────────────────────────────────────────────╮╭ Servers 9 ───────────────────────────────────────────╮
│ ✓ reachable   hub01 file: ✓ fresh 1m ago                     ││ ==================================================== │
│ Hub problems: ✓ none                                         ││▶ hub01          ✓ fresh   17:31 · 1m ago             │
│                                                              ││  10.8.0.1                                            │
╰──────────────────────────────────────────────────────────────╯│  up 41d 2h   last login: admin  17 Dec 2026 09:05    │
╭ Problems 15 ─────────────────────────────────────────────────╮│  last upgrade: 14 Dec 2026                           │
│  ✖ OFFLINE   backup02  no vitals for 15 h                    ││ ==================================================== │
│  ✖ OFFLINE   nas01     no vitals for 47 min                  ││  dl385          ✓ fresh   17:30 · 2m ago             │
│  ! MISSING   web03     no file on the hub                    ││  10.8.0.12  192.168.1.50                             │
│  ! STALE     pve02     no vitals for 26 min                  ││  up 14d 3h   last login: admin  17 Dec 2026 14:22    │
│  ✖ ZFS       dl385     a ZFS pool is not healthy             ││  last upgrade: 14 Dec 2026  ·  ! updates waiting     │
│▶ ✖ SMART     dl385     a drive reports a SMART failure       ││ ==================================================== │
│  ✖ DISK      media01   root disk 93% full                    ││  gw02           ✓ fresh   17:30 · 2m ago             │
│  ! UNIT      media01   jellyfin.service failed               ││  10.8.0.20  203.0.113.7                              │
│  ! MAGVAULT  dl385     zmag-02 drive EXAMPLE0001 failing     ││  up 62d 9h   last login: admin  17 Dec 2026 16:10    │
│  ! LOGINS    gw02      14 failed SSH logins in the last hour ││  last upgrade: 14 Dec 2026                           │
│  ! FAIL2BAN  gw02      3 addresses banned                    ││ ==================================================== │
│  ! CLOCK     build01   clock 7 min ahead of the hub's        ││  build01        ✓ fresh   17:29 · 3m ago             │
│  ! CPU       build01   load 19.5 on 8 cores for 30 min       ││  10.8.0.31                                           │
│  ! MEM       build01   memory 93% used for 30 min            ││  up 5d 1h   last login: ci  17 Dec 2026 17:02        │
│  ! GPU       ai01      GPU 91% busy for 30 min               ││  last upgrade: 14 Dec 2026                           │
│                                                              ││ ==================================================== │
│                                                              ││  media01        ✓ fresh   17:29 · 3m ago             │
│                                                              ││  10.8.0.40  192.168.1.60                             │
│                                                              ││  up 41d 2h   last login: admin  16 Dec 2026 21:48    │
│                                                              ││  last upgrade: 14 Dec 2026                           │
│                                                              ││ ==================================================== │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│ Current problems only. Resolved ones are logged.             ││ ↓ 5 more · fresh → stale → offline                   │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 Enter details   Tab servers   l log   r check now   F1 all keys   q quit
```

## Server detail (Enter or d), 120x36

```text
 stix   Servers > gw02                                        laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭ Details ─────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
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
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
 Esc back   p ping   r check now   F1 all keys
```

## Full log (l), 120x36

```text
 stix   Servers > Problem log                                 laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭ Problem log ─────────────────────────────────────────────────────────────────────────────────────────────────────────╮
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
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
 Esc back   e export   c clear   r check now   F1 all keys
```

## Ping (p), 150x42

```text
 stix   Servers ✖ 5 ! 10                                                                    laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭ Hub ─────────────────────────────────────────────────────────────────────────╮╭ Ping gw02 10.8.0.20 ───────────────────────────────────────────────╮
│ ✓ reachable   hub01 file: ✓ fresh 1m ago                                     ││                                                                    │
│ Hub problems: ✓ none                                                         ││  PING 10.8.0.20 (10.8.0.20) 56(84) bytes of data.                  │
│                                                                              ││  64 bytes from 10.8.0.20: icmp_seq=1 ttl=64 time=0.412 ms          │
╰──────────────────────────────────────────────────────────────────────────────╯│  64 bytes from 10.8.0.20: icmp_seq=2 ttl=64 time=0.388 ms          │
╭ Problems 15 ─────────────────────────────────────────────────────────────────╮│  64 bytes from 10.8.0.20: icmp_seq=3 ttl=64 time=0.401 ms          │
│  ✖ OFFLINE   backup02  no vitals for 15 h                       since 16 Dec ││  64 bytes from 10.8.0.20: icmp_seq=4 ttl=64 time=0.395 ms          │
│  ✖ OFFLINE   nas01     no vitals for 47 min                      since 16:58 ││  --- 10.8.0.20 ping statistics ---                                 │
│  ! MISSING   web03     no file on the hub                        since 17:00 ││  4 packets transmitted, 4 received, 0% packet loss, time 3004ms    │
│  ! STALE     pve02     no vitals for 26 min                      since 17:22 ││                                                                    │
│  ✖ ZFS       dl385     a ZFS pool is not healthy                 since 16:50 ││  any key closes                                                    │
│  ✖ SMART     dl385     a drive reports a SMART failure           since 16:50 ││                                                                    │
│  ✖ DISK      media01   root disk 93% full                       before 16:40 ││                                                                    │
│  ! UNIT      media01   jellyfin.service failed                  before 16:40 ││                                                                    │
│  ! MAGVAULT  dl385     zmag-02 drive EXAMPLE0001 failing         since 17:10 ││                                                                    │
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
│                                                                              ││                                                                    │
│ Current problems only. Resolved ones are logged.                             ││                                                                    │
╰──────────────────────────────────────────────────────────────────────────────╯╰────────────────────────────────────────────────────────────────────╯
 any key close
```

## Help (F1 or ?), 120x36, first page

```text
 stix   Servers > Help                                        laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭ Help ────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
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
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
 ↑↓ scroll   PgDn next page   a about stix   Esc back
```

## About (a in help), 120x36

```text
 stix   Servers > About stix                                  laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭ About stix ──────────────────────────────────────────────────────────────────────────────────────────────────────────╮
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
│        Version    0.1.4, built from commit abc1234 of 19 Dec 2026                                                    │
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
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
 Esc back   r check now   F1 all keys
```

## Enter on an expected server without a file, 120x36

```text
 stix   Servers ✖ 5 ! 10                                      laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭ Hub ─────────────────────────────────────────────────────────╮╭ Servers 9 ───────────────────────────────────────────╮
│ ✓ reachable   hub01 file: ✓ fresh 1m ago                     ││ ==================================================== │
│ Hub problems: ✓ none                                         ││  ai01           ✓ fresh   17:28 · 4m ago             │
│                                                              ││  10.8.0.55                                           │
╰──────────────────────────────────────────────────────────────╯│  up 3d 20h   last login: admin  17 Dec 2026 13:40    │
╭ Problems 15 ─────────────────────────────────────────────────╮│  last upgrade: 14 Dec 2026                           │
│  ✖ OFFLINE   backup02  no vitals for 15 h                    ││ ==================================================== │
│  ✖ OFFLINE   nas01     no vitals for 47 min                  ││  pve02          ! stale   17:06 · 26m ago            │
│  ! MISSING   web03     no file on the hub                    ││  10.8.0.14  192.168.1.51                             │
│  ! STALE     pve02     no vitals for 26 min                  ││  up 41d 2h   last login: admin  9 Dec 2026 20:11     │
│  ✖ ZFS       dl385     a ZFS pool is not healthy             ││  last upgrade: 14 Dec 2026  ·  ! updates waiting     │
│  ✖ SMART     dl385     a drive reports a SMART failure       ││ ==================================================== │
│  ✖ DISK      media01   root disk 93% full                    ││  nas01          ✖ offline 16:45 · 47m ago            │
│  ! UNIT      media01   jellyfin.service failed               ││  10.8.0.16                                           │
│  ! MAGVAULT  dl385     zmag-02 drive EXAMPLE0001 failing     ││  up 41d 2h   last login: admin  15 Dec 2026 10:00    │
│  ! LOGINS    gw02      14 failed SSH logins in the last hour ││  last upgrade: 14 Dec 2026                           │
│  ! FAIL2BAN  gw02      3 addresses banned                    ││ ==================================================== │
│  ! CLOCK     build01   clock 7 min ahead of the hub's        ││  backup02       ✖ offline 02:32 · 15h 0m ago         │
│  ! CPU       build01   load 19.5 on 8 cores for 30 min       ││  10.8.0.18                                           │
│  ! MEM       build01   memory 93% used for 30 min            ││  up 41d 2h   last login: none                        │
│  ! GPU       ai01      GPU 91% busy for 30 min               ││  last upgrade: 14 Dec 2026                           │
│                                                              ││ ==================================================== │
│                                                              ││▶ web03          ! no file on the hub                 │
│                                                              ││  —                                                   │
│                                                              ││  up —   last login: —                                │
│                                                              ││  last upgrade: —                                     │
│                                                              ││ ==================================================== │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│ Current problems only. Resolved ones are logged.             ││ fresh → stale → offline                              │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 ! web03 has no file on the hub
```

## Hub unreachable, 120x36

```text
 stix   Servers ✖ 6 ! 10                               laptop-1   ✖ hub unreachable   ! last checked 17:32   next 17:42

╭ Hub ─────────────────────────────────────────────────────────╮╭ Servers 9 ───────────────────────────────────────────╮
│ ✖ unreachable   10.8.0.1                                     ││ ==================================================== │
│ ssh: connect to host 10.8.0.1 port 22: No route to host; Co… ││▶ hub01          ✓ fresh   17:31 · 1m ago             │
│                                                              ││  10.8.0.1                                            │
╰──────────────────────────────────────────────────────────────╯│  up 41d 2h   last login: admin  17 Dec 2026 09:05    │
╭ Problems 16 ─────────────────────────────────────────────────╮│  last upgrade: 14 Dec 2026                           │
│▶ ✖ HUB       10.8.0.1  unreachable: ssh: connect to host 10.…││ ==================================================== │
│  ✖ OFFLINE   backup02  no vitals for 15 h                    ││  dl385          ✓ fresh   17:30 · 2m ago             │
│  ✖ OFFLINE   nas01     no vitals for 47 min                  ││  10.8.0.12  192.168.1.50                             │
│  ! MISSING   web03     no file on the hub                    ││  up 14d 3h   last login: admin  17 Dec 2026 14:22    │
│  ! STALE     pve02     no vitals for 26 min                  ││  last upgrade: 14 Dec 2026  ·  ! updates waiting     │
│  ✖ ZFS       dl385     a ZFS pool is not healthy             ││ ==================================================== │
│  ✖ SMART     dl385     a drive reports a SMART failure       ││  gw02           ✓ fresh   17:30 · 2m ago             │
│  ✖ DISK      media01   root disk 93% full                    ││  10.8.0.20  203.0.113.7                              │
│  ! UNIT      media01   jellyfin.service failed               ││  up 62d 9h   last login: admin  17 Dec 2026 16:10    │
│  ! MAGVAULT  dl385     zmag-02 drive EXAMPLE0001 failing     ││  last upgrade: 14 Dec 2026                           │
│  ! LOGINS    gw02      14 failed SSH logins in the last hour ││ ==================================================== │
│  ! FAIL2BAN  gw02      3 addresses banned                    ││  build01        ✓ fresh   17:29 · 3m ago             │
│  ! CLOCK     build01   clock 7 min ahead of the hub's        ││  10.8.0.31                                           │
│  ! CPU       build01   load 19.5 on 8 cores for 30 min       ││  up 5d 1h   last login: ci  17 Dec 2026 17:02        │
│  ! MEM       build01   memory 93% used for 30 min            ││  last upgrade: 14 Dec 2026                           │
│  ! GPU       ai01      GPU 91% busy for 30 min               ││ ==================================================== │
│                                                              ││  media01        ✓ fresh   17:29 · 3m ago             │
│                                                              ││  10.8.0.40  192.168.1.60                             │
│                                                              ││  up 41d 2h   last login: admin  16 Dec 2026 21:48    │
│                                                              ││  last upgrade: 14 Dec 2026                           │
│                                                              ││ ==================================================== │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│ Current problems only. Resolved ones are logged.             ││ ↓ 5 more · fresh → stale → offline                   │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 Tab servers   l log   r check now   F1 all keys   q quit
```

## Dashboard in a terminal without colours, 120x36

```text
 stix   Servers ✖ 5 ! 10                                      laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭ Hub ─────────────────────────────────────────────────────────╮╭ Servers 9 ───────────────────────────────────────────╮
│ ✓ reachable   hub01 file: ✓ fresh 1m ago                     ││ ==================================================== │
│ Hub problems: ✓ none                                         ││▶ hub01          ✓ fresh   17:31 · 1m ago             │
│                                                              ││  10.8.0.1                                            │
╰──────────────────────────────────────────────────────────────╯│  up 41d 2h   last login: admin  17 Dec 2026 09:05    │
╔ Problems 15 ═════════════════════════════════════════════════╗│  last upgrade: 14 Dec 2026                           │
║▶ ✖ OFFLINE   backup02  no vitals for 15 h                    ║│ ==================================================== │
║  ✖ OFFLINE   nas01     no vitals for 47 min                  ║│  dl385          ✓ fresh   17:30 · 2m ago             │
║  ! MISSING   web03     no file on the hub                    ║│  10.8.0.12  192.168.1.50                             │
║  ! STALE     pve02     no vitals for 26 min                  ║│  up 14d 3h   last login: admin  17 Dec 2026 14:22    │
║  ✖ ZFS       dl385     a ZFS pool is not healthy             ║│  last upgrade: 14 Dec 2026  ·  ! updates waiting     │
║  ✖ SMART     dl385     a drive reports a SMART failure       ║│ ==================================================== │
║  ✖ DISK      media01   root disk 93% full                    ║│  gw02           ✓ fresh   17:30 · 2m ago             │
║  ! UNIT      media01   jellyfin.service failed               ║│  10.8.0.20  203.0.113.7                              │
║  ! MAGVAULT  dl385     zmag-02 drive EXAMPLE0001 failing     ║│  up 62d 9h   last login: admin  17 Dec 2026 16:10    │
║  ! LOGINS    gw02      14 failed SSH logins in the last hour ║│  last upgrade: 14 Dec 2026                           │
║  ! FAIL2BAN  gw02      3 addresses banned                    ║│ ==================================================== │
║  ! CLOCK     build01   clock 7 min ahead of the hub's        ║│  build01        ✓ fresh   17:29 · 3m ago             │
║  ! CPU       build01   load 19.5 on 8 cores for 30 min       ║│  10.8.0.31                                           │
║  ! MEM       build01   memory 93% used for 30 min            ║│  up 5d 1h   last login: ci  17 Dec 2026 17:02        │
║  ! GPU       ai01      GPU 91% busy for 30 min               ║│  last upgrade: 14 Dec 2026                           │
║                                                              ║│ ==================================================== │
║                                                              ║│  media01        ✓ fresh   17:29 · 3m ago             │
║                                                              ║│  10.8.0.40  192.168.1.60                             │
║                                                              ║│  up 41d 2h   last login: admin  16 Dec 2026 21:48    │
║                                                              ║│  last upgrade: 14 Dec 2026                           │
║                                                              ║│ ==================================================== │
║                                                              ║│                                                      │
║                                                              ║│                                                      │
║                                                              ║│                                                      │
║                                                              ║│                                                      │
║ Current problems only. Resolved ones are logged.             ║│ ↓ 5 more · fresh → stale → offline                   │
╚══════════════════════════════════════════════════════════════╝╰──────────────────────────────────────────────────────╯
 Enter details   Tab servers   l log   r check now   F1 all keys   q quit
```

## Terminal too small

```text
The terminal is 100×12; stix needs at least 120×36. Make the window larger, or press q to quit.











```
