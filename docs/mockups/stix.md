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
  message takes its place until the next key.
- **Hub:** the age of the hub's own file (the server whose IPs include the hub address), the
  problems of the hub machine itself, and what the HUB lines say. When the hub can't be reached
  or the check failed: why, that the last reports are still shown, and what to do.
- **Problems:** current problems only, the serious ones (✖) first, each group by kind, then
  server; an app's lines in the app's own order. SINCE is a time, or a date after 24 hours;
  "<16:45" and "by 16 Dec" when no older sample says that it wasn't there yet. Without a
  problem: how many servers reported.
- **Servers:** every server with a file, freshest first; four lines each, in columns that line up.
  After them, with a ! and not counted, the expected servers without one, by name.
- In both lists ▶ keeps its place while the other one is in use; the bar is on the one in use.
- A server that is paused on the hub is grey (○) in its usual place, with when that was; in yellow at the
  end of that line: how many problems it had at its last report, and the days once they are 30. While one
  had a problem there is no green tick ("○ 1 paused with a problem"), and Problems names it. Nor is there
  one when all are paused: then the header says "— none reporting". How many reported leaves them out.
- **Detail** (Enter or d, from either pane): every value of the server's file, its app health,
  recent sudo use (who and when, never the command) and its current problems, each in a pane. A
  value that is a problem has the mark of that problem. The values of a server that is offline,
  can't be read or was left out are all in grey, marks too, under a line with their time. The problems are there with all their
  text. The programs on it with a web
  page have a pane below that, when there are any. When the page is higher than the screen, the last row counts the lines that don't show.
- **Desktops** (2; 1 is the servers), only on a client that reads them: Problems of the desktops that
  are reporting, with two lines at the bottom about the others, and every desktop with a file, the last
  heard from first, then the expected ones that never reported. Silence is no problem: "reporting" is
  blue and "last seen" grey. In yellow at the end of that line: how many problems it had then, and the
  days once they are 30. A green tick only while one is
  reporting and no silent one had a problem ("○ 1 silent with a problem"); else "— none yet" or "— none reporting" in the header and a grey line in Problems. The
  readings of a silent one are grey, without that line. The header has both pages with their counts, the open one bold; each keeps its
  selection.
- **Log** (l or L): a table whose heads stay when it scrolls; long texts go on in the next line.
  The last noticed first, in local time; a problem found late can carry an
  earlier time than the line below it, or "before" one. c clears but keeps open
  problems (asks first), e exports to `~/stix-log-<date>-<time>.txt`, with -2, -3 …
  after the time when that is there.
- **Ping** (p, Servers pane or Detail): 4 packets to the server's first address, WireGuard first.
- **Help** (F1 or ?) and **About** (a in help).
- **Splash:** the first screen, for about 3 seconds or until any key, which does nothing else. The
  first check runs behind it. It shows once per login of the user, and never tells of a failure.
- Below 120x36 the screen says so instead of drawing, and only q and Ctrl-C do anything.

## Keys

| Key | Meaning |
|-----|---------|
| Esc | Back (detail, log, help, about); any key closes the ping overlay |
| Ctrl-C | Quit, from every page and window |
| q | Quit (dashboard only) |
| Up / Down / Home | Move in the focused pane; scroll a page (also PgUp / PgDn / End) |
| Tab / Left / Right | Switch panes |
| Enter / d | Detail |
| p | Ping |
| r | Check the hub now (also every 10 minutes) |
| 1 / 2 | Servers / Desktops, from the lists and the log; only with desktops |
| l / L | Log; there c clear, e export |
| F1 / ? | Help; there a About |

## Dashboard, 150x42

```text
 stix   Servers ✖ 5 ! 10                                                                    laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Hub ────────────────────────────────────────────────────────────────────────╮╭─ Servers 9 ────────────────────────────────────────────────────────╮
│ hub01 file     ✓ fresh   1 min ago                                           ││ ▶ hub01        ✓ fresh    17:31   1 min ago                        │
│ Hub problems   none                                                          ││   Address      10.8.0.1                                            │
╰──────────────────────────────────────────────────────────────────────────────╯│   Up           41d 2h    Login  admin  17 Dec 09:05                │
╭─ Problems 15 ────────────────────────────────────────────────────────────────╮│   Upgraded     14 Dec 2026                                         │
│     KIND      SERVER    PROBLEM                                        SINCE ││                                                                    │
│   ✖ OFFLINE   backup02  no vitals for 15 h                            16 Dec ││   gw02         ✓ fresh    17:30   2 min ago                        │
│   ✖ OFFLINE   nas01     no vitals for 47 min                           16:58 ││   Address      10.8.0.20  203.0.113.7                              │
│   ✖ ZFS       store01   a ZFS pool is not healthy                      16:50 ││   Up           62d 9h    Login  admin  17 Dec 16:10                │
│ ▶ ✖ SMART     store01   a drive reports a SMART failure                16:50 ││   Upgraded     14 Dec 2026                                         │
│   ✖ DISK      media01   root disk 93% full                            <16:40 ││                                                                    │
│   ! MISSING   web03     no file on the hub                             17:00 ││   store01      ✓ fresh    17:30   2 min ago                        │
│   ! STALE     pve02     no vitals for 26 min                           17:22 ││   Address      10.8.0.12  192.168.1.50                             │
│   ! UNIT      media01   jellyfin.service failed                       <16:40 ││   Up           14d 3h    Login  admin  17 Dec 14:22                │
│   ! MAGVAULT  store01   pool-02 drive EXAMPLE0001 failing              17:10 ││   Upgraded     14 Dec 2026   ! updates waiting                     │
│   ! LOGINS    gw02      14 failed SSH logins in the last hour          17:05 ││                                                                    │
│   ! FAIL2BAN  gw02      3 addresses banned                             17:05 ││   build01      ✓ fresh    17:29   3 min ago                        │
│   ! CLOCK     build01   clock 7 min ahead of the hub's                 17:00 ││   Address      10.8.0.31                                           │
│   ! CPU       build01   load 19.5 on 8 cores                           17:00 ││   Up           5d 1h     Login  ci     17 Dec 17:02                │
│   ! MEM       build01   memory 93% used                                17:00 ││   Upgraded     14 Dec 2026                                         │
│   ! GPU       ai01      GPU 91% busy                                   17:00 ││                                                                    │
│                                                                              ││   media01      ✓ fresh    17:29   3 min ago                        │
│                                                                              ││   Address      10.8.0.40  192.168.1.60                             │
│                                                                              ││   Up           41d 2h    Login  admin  16 Dec 21:48                │
│                                                                              ││   Upgraded     14 Dec 2026                                         │
│                                                                              ││                                                                    │
│                                                                              ││   ai01         ✓ fresh    17:28   4 min ago                        │
│                                                                              ││   Address      10.8.0.55                                           │
│                                                                              ││   Up           3d 20h    Login  admin  17 Dec 13:40                │
│                                                                              ││   Upgraded     14 Dec 2026                                         │
│                                                                              ││                                                                    │
│                                                                              ││   pve02        ! stale    17:06   26 min ago                       │
│                                                                              ││   Address      10.8.0.14  192.168.1.51                             │
│                                                                              ││   Up           41d 2h    Login  admin   9 Dec 20:11                │
│                                                                              ││   Upgraded     14 Dec 2026   ! updates waiting                     │
│                                                                              ││   3 more below                                                     │
│                                                                              ││                                                                    │
│ Current problems only. Resolved ones are in the log.                         ││                                                                    │
╰──────────────────────────────────────────────────────────────────────────────╯╰────────────────────────────────────────────────────────────────────╯
 Enter details   Tab servers   l log   r check now   F1 all keys   q quit
```

## Server detail (Enter or d), 150x42

```text
 stix   Servers > gw02                                                                      laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ State ─────────────────────────────────────────────────────────────────╮╭─ Logins ────────────────────────────────────────────────────────────────╮
│ State           ✓ fresh                                                 ││ Last login      admin   17 Dec 2026 16:10                               │
│ Last report     17 Dec 2026 17:30   2 min ago                           ││ Failed logins   ! 14 in the last hour                                   │
│ Hostname        gw02                                                    ││ fail2ban        ! 3 addresses banned                                    │
│ Uptime          62d 9h                                                  │╰─────────────────────────────────────────────────────────────────────────╯
│ Addresses       10.8.0.20   203.0.113.7                                 │╭─ Recent sudo ───────────────────────────────────────────────────────────╮
╰─────────────────────────────────────────────────────────────────────────╯│ WHEN               WHO                                                  │
╭─ Resources ─────────────────────────────────────────────────────────────╮│ 17 Dec 2026 16:11  admin                                                │
│ Load            0.76   1 core                                           ││ 17 Dec 2026 16:14  admin                                                │
│ Load %          76 %                                                    │╰─────────────────────────────────────────────────────────────────────────╯
│ Memory used     22 %                                                    │╭─ Problems 2 ────────────────────────────────────────────────────────────╮
│ Root disk       26 %                                                    ││   KIND      PROBLEM                                               SINCE │
│ Home disk       48 %                                                    ││ ! LOGINS    14 failed SSH logins in the last hour     17 Dec 2026 17:05 │
│ GPU             — none fitted                                           ││ ! FAIL2BAN  3 addresses banned                        17 Dec 2026 17:05 │
╰─────────────────────────────────────────────────────────────────────────╯│                                                                         │
╭─ Health ────────────────────────────────────────────────────────────────╮│                                                                         │
│ ZFS             — not used                                              ││                                                                         │
│ Failed units    none                                                    ││                                                                         │
│ SMART           — not checked: no disk smartctl can read                ││                                                                         │
│ Updates         last 14 Dec 2026   none waiting                         ││                                                                         │
╰─────────────────────────────────────────────────────────────────────────╯╰─────────────────────────────────────────────────────────────────────────╯


















 Esc back   p ping   r check now   F1 all keys
```

## Full log (l), 150x42

```text
 stix   Servers > Problem log                                                               laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Problem log ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│ WHEN               KIND     SERVER   WHAT                                                                                                          │
│ 17 Dec 2026 16:50  SMART    store01  ✖ APPEARED  a drive reports a SMART failure                                                                   │
│ 17 Dec 2026 16:50  ZFS      store01  ✖ APPEARED  a ZFS pool is not healthy                                                                         │
│ 17 Dec 2026 16:58  OFFLINE  nas01    ✖ APPEARED  no vitals for 36 min                                                                              │
│      before 16:40  UNIT     media01  ! APPEARED  jellyfin.service failed                                                                           │
│ 17 Dec 2026 15:20  GPU      ai01     ✓ RESOLVED  GPU 91% busy                                                                                      │
│ 17 Dec 2026 14:02  GPU      ai01     ! APPEARED  GPU 91% busy                                                                                      │
│ 17 Dec 2026 11:48  STALE    pve02    ✓ RESOLVED  no vitals for 16 min                                                                              │
│ 17 Dec 2026 11:22  STALE    pve02    ! APPEARED  no vitals for 16 min                                                                              │
│ 16 Dec 2026 23:40  UNIT     media01  ✓ RESOLVED  plex.service failed                                                                               │
│ 16 Dec 2026 23:10  UNIT     media01  ! APPEARED  plex.service failed                                                                               │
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

╭─ Problem log ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│ WHEN               KIND     SERVER   WHAT                                                                                                          │
│ 17 Dec 2026 16:50  SMART    store01  ✖ APPEARED  a drive reports a SMART failure                                                                   │
│ 17 Dec 2026 16:50  ZFS      store01  ✖ APPEARED  a ZFS pool is not healthy                                                                         │
│ 17 Dec 2026 16:58  OFFLINE  nas01    ✖ APPEARED  no vitals for 36 min                                                                              │
│      before 16:40  UNIT     media01  ! APPEARED  jellyfin.service failed                                                                           │
│ 17 Dec 2026 15:20  GPU      ai01     ✓ RESOLVED  GPU 91% busy                                                                                      │
│ 17 Dec 2026 14:02  GPU      ai01     ! APPEARED  GPU 91% busy                                                                                      │
│ 17 Dec 2026 11:48  STALE    pve02    ✓ RESOLVED  no vitals for 16 min                                                                              │
│ 17 Dec 2026 11:22  STALE    pve02    ! APPEARED  no vitals for 16 min                                                                              │
│ 16 Dec 2026 23:40  UNIT     media01  ✓ RESOLVED  plex.service failed                                                                               │
│ 16 Dec 2026 23:10  UNIT     media01  ! APPEARED  plex.service failed                                                                               │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                                                                                                                                                    │
│                             ╭─ Clear log ────────────────────────────────────────────────────────────────────────────╮                             │
│                             │                                                                                        │                             │
│                             │  Clear the problem log?                                                                │                             │
│                             │  Lines for problems that are still open are kept, so they are not logged as new.       │                             │
│                             │                                                                                        │                             │
│                             │  y clear   any other key keep it                                                       │                             │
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

╭─ Hub ────────────────────────────────────────────────────────╮╭─ Servers 9 ──────────────────────────────────────────╮
│ hub01 file     ✓ fresh   1 min ago                           ││ ▶ hub01        ✓ fresh    17:31   1 min ago          │
│ Hub problems   none                                          ││   Address      10.8.0.1                              │
╰──────────────────────────────────────────────────────────────╯│   Up           41d 2h    Login  admin  17 Dec 09:05  │
╭─ Problems 15 ────────────────────────────────────────────────╮│   Upgraded     14 Dec 2026                           │
│     KIND      SERVER    PROBLEM                        SINCE ││                                                      │
│   ✖ OFFLINE   backup02  no vitals for 15 h            16 Dec ││   gw02         ✓ fresh    17:30   2 min ago          │
│   ✖ OFFLINE   nas01     no vitals for 47 min           16:58 ││   Address      10.8.0.20  203.0.113.7                │
│   ✖ ZFS       store01   a ZFS pool is not healthy      16:50 ││   Up           62d 9h    Login  admin  17 Dec 16:10  │
│ ▶ ✖ SMART     store01   a drive reports a SMART failu… 16:50 ││   Upgraded     14 Dec 2026                           │
│   ✖ DISK      media01   root disk 93% full            <16:40 ││                                                      │
│   ! MISSING   web03     no file on the hub             17:00 ││   store01      ✓ fresh    17:30   2 min ago          │
│   ! STALE     pve02     no vitals for 26 min           17:22 ││   Address      10.8.0.12  192.168.1.50               │
│   ! UNIT      media01   jellyfin.service failed       <16:40 ││   Up           14d 3h    Login  admin  17 Dec 14:22  │
│   ! MAGVAULT  store01   pool-02 drive EXAMPLE0001 fai… 17:10 ││   Upgraded     14 Dec 2026   ! updates waiting       │
│   ! LOGINS    gw02      14 failed SSH logins in the l… 17:05 ││                                                      │
│   ! FAIL2BAN  gw02      3 addresses banned             17:05 ││   build01      ✓ fresh    17:29   3 min ago          │
│   ! CLOCK     build01   clock 7 min ahead of the hub's 17:00 ││   Address      10.8.0.31                             │
│   ! CPU       build01   load 19.5 on 8 cores           17:00 ││   Up           5d 1h     Login  ci     17 Dec 17:02  │
│   ! MEM       build01   memory 93% used                17:00 ││   Upgraded     14 Dec 2026                           │
│   ! GPU       ai01      GPU 91% busy                   17:00 ││                                                      │
│                                                              ││   media01      ✓ fresh    17:29   3 min ago          │
│                                                              ││   Address      10.8.0.40  192.168.1.60               │
│                                                              ││   Up           41d 2h    Login  admin  16 Dec 21:48  │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││   ai01         ✓ fresh    17:28   4 min ago          │
│                                                              ││   Address      10.8.0.55                             │
│                                                              ││   Up           3d 20h    Login  admin  17 Dec 13:40  │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││   4 more below                                       │
│ Current problems only. Resolved ones are in the log.         ││                                                      │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 Enter details   Tab servers   l log   r check now   F1 all keys   q quit
```

## Server detail (Enter or d), 120x36

```text
 stix   Servers > gw02                                        laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ State ──────────────────────────────────────────────────╮╭─ Logins ─────────────────────────────────────────────────╮
│ State           ✓ fresh                                  ││ Last login      admin   17 Dec 2026 16:10                │
│ Last report     17 Dec 2026 17:30   2 min ago            ││ Failed logins   ! 14 in the last hour                    │
│ Hostname        gw02                                     ││ fail2ban        ! 3 addresses banned                     │
│ Uptime          62d 9h                                   │╰──────────────────────────────────────────────────────────╯
│ Addresses       10.8.0.20   203.0.113.7                  │╭─ Recent sudo ────────────────────────────────────────────╮
╰──────────────────────────────────────────────────────────╯│ WHEN               WHO                                   │
╭─ Resources ──────────────────────────────────────────────╮│ 17 Dec 2026 16:11  admin                                 │
│ Load            0.76   1 core                            ││ 17 Dec 2026 16:14  admin                                 │
│ Load %          76 %                                     │╰──────────────────────────────────────────────────────────╯
│ Memory used     22 %                                     │╭─ Problems 2 ─────────────────────────────────────────────╮
│ Root disk       26 %                                     ││   KIND      PROBLEM                                SINCE │
│ Home disk       48 %                                     ││ ! LOGINS    14 failed SSH logins in    17 Dec 2026 17:05 │
│ GPU             — none fitted                            ││             the last hour                                │
╰──────────────────────────────────────────────────────────╯│ ! FAIL2BAN  3 addresses banned         17 Dec 2026 17:05 │
╭─ Health ─────────────────────────────────────────────────╮│                                                          │
│ ZFS             — not used                               ││                                                          │
│ Failed units    none                                     ││                                                          │
│ SMART           — not checked: no disk smartctl can read ││                                                          │
│ Updates         last 14 Dec 2026   none waiting          ││                                                          │
╰──────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────────╯












 Esc back   p ping   r check now   F1 all keys
```

## Full log (l), 120x36

```text
 stix   Servers > Problem log                                 laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Problem log ────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│ WHEN               KIND     SERVER   WHAT                                                                            │
│ 17 Dec 2026 16:50  SMART    store01  ✖ APPEARED  a drive reports a SMART failure                                     │
│ 17 Dec 2026 16:50  ZFS      store01  ✖ APPEARED  a ZFS pool is not healthy                                           │
│ 17 Dec 2026 16:58  OFFLINE  nas01    ✖ APPEARED  no vitals for 36 min                                                │
│      before 16:40  UNIT     media01  ! APPEARED  jellyfin.service failed                                             │
│ 17 Dec 2026 15:20  GPU      ai01     ✓ RESOLVED  GPU 91% busy                                                        │
│ 17 Dec 2026 14:02  GPU      ai01     ! APPEARED  GPU 91% busy                                                        │
│ 17 Dec 2026 11:48  STALE    pve02    ✓ RESOLVED  no vitals for 16 min                                                │
│ 17 Dec 2026 11:22  STALE    pve02    ! APPEARED  no vitals for 16 min                                                │
│ 16 Dec 2026 23:40  UNIT     media01  ✓ RESOLVED  plex.service failed                                                 │
│ 16 Dec 2026 23:10  UNIT     media01  ! APPEARED  plex.service failed                                                 │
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

## Server detail with an app and hardware problems, 120x36

```text
 stix   Servers > store01                                     laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ State ──────────────────────────────────────────────────╮╭─ Logins ─────────────────────────────────────────────────╮
│ State           ✓ fresh                                  ││ Last login      admin   17 Dec 2026 14:22                │
│ Last report     17 Dec 2026 17:30   2 min ago            ││ Failed logins   0 in the last hour                       │
│ Hostname        store01                                  ││ fail2ban        — not installed                          │
│ Uptime          14d 3h                                   │╰──────────────────────────────────────────────────────────╯
│ Addresses       10.8.0.12   192.168.1.50                 │╭─ Recent sudo ────────────────────────────────────────────╮
╰──────────────────────────────────────────────────────────╯│ WHEN               WHO                                   │
╭─ Resources ──────────────────────────────────────────────╮│ 17 Dec 2026 16:11  admin                                 │
│ Load            0.76   1 core                            ││ 17 Dec 2026 16:14  admin                                 │
│ Load %          76 %                                     │╰──────────────────────────────────────────────────────────╯
│ Memory used     22 %                                     │╭─ Problems 3 ─────────────────────────────────────────────╮
│ Root disk       26 %                                     ││   KIND      PROBLEM                                SINCE │
│ GPU             — none fitted                            ││ ✖ ZFS       a ZFS pool is not healthy  17 Dec 2026 16:50 │
╰──────────────────────────────────────────────────────────╯│ ✖ SMART     a drive reports a SMART    17 Dec 2026 16:50 │
╭─ Health ─────────────────────────────────────────────────╮│             failure                                      │
│ ZFS             ✖ not healthy                            ││ ! MAGVAULT  pool-02 drive EXAMPLE0001  17 Dec 2026 17:10 │
│ Failed units    none                                     ││             failing                                      │
│ SMART           ✖ a drive is failing   checked daily     ││                                                          │
│ Updates         last 14 Dec 2026   ! updates waiting     ││                                                          │
╰──────────────────────────────────────────────────────────╯│                                                          │
╭─ Apps 1 ─────────────────────────────────────────────────╮│                                                          │
│ magvault        ! problem                                ││                                                          │
│                 pool-02 drive EXAMPLE0001 failing        ││                                                          │
╰──────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────────╯
╭─ Web pages ───────────────────────────────────────────────────────────────────────────── reported 17 Dec 2026 17:30 ─╮
│ Forgejo     http://10.8.0.12:3000                                                                                    │
│ CUPS        http://localhost:631              this machine only                                                      │
│ Open WebUI  — port unknown                                                                                           │
│ Router      https://router.example.org/login  added by hand                                                          │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯



 Esc back   p ping   r check now   F1 all keys
```

## Server detail of an offline server, 120x36

```text
 stix   Servers > nas01                                       laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ State ──────────────────────────────────────────────────╮╭─ Logins ─────────────────────────────────────────────────╮
│ State           ✖ offline                                ││ Last login      admin   15 Dec 2026 10:00                │
│ Last report     17 Dec 2026 16:45   47 min ago           ││ Failed logins   0 in the last hour                       │
│ as of its last report, 17 Dec 2026 16:45                 ││ fail2ban        — not installed                          │
│ Hostname        nas01                                    │╰──────────────────────────────────────────────────────────╯
│ Uptime          41d 2h                                   │╭─ Recent sudo ────────────────────────────────────────────╮
│ Addresses       10.8.0.16                                ││ WHEN               WHO                                   │
╰──────────────────────────────────────────────────────────╯│ 17 Dec 2026 16:11  admin                                 │
╭─ Resources ──────────────────────────────────────────────╮│ 17 Dec 2026 16:14  admin                                 │
│ Load            0.76   1 core                            │╰──────────────────────────────────────────────────────────╯
│ Load %          76 %                                     │╭─ Problems 1 ─────────────────────────────────────────────╮
│ Memory used     22 %                                     ││   KIND     PROBLEM                                 SINCE │
│ Root disk       26 %                                     ││ ✖ OFFLINE  no vitals for 47 min        17 Dec 2026 16:58 │
│ GPU             — none fitted                            ││                                                          │
╰──────────────────────────────────────────────────────────╯│                                                          │
╭─ Health ─────────────────────────────────────────────────╮│                                                          │
│ ZFS             — not used                               ││                                                          │
│ Failed units    none                                     ││                                                          │
│ SMART           — not checked: no disk smartctl can read ││                                                          │
│ Updates         last 14 Dec 2026   none waiting          ││                                                          │
╰──────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────────╯












 Esc back   p ping   r check now   F1 all keys
```

## Ping (p), 150x42

```text
 stix   Servers ✖ 5 ! 10                                                                    laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Hub ────────────────────────────────────────────────────────────────────────╮╭─ Ping gw02 10.8.0.20 ──────────────────────────────────────────────╮
│ hub01 file     ✓ fresh   1 min ago                                           ││                                                                    │
│ Hub problems   none                                                          ││  PING 10.8.0.20 (10.8.0.20) 56(84) bytes of data.                  │
╰──────────────────────────────────────────────────────────────────────────────╯│  64 bytes from 10.8.0.20: icmp_seq=1 ttl=64 time=0.412 ms          │
╭─ Problems 15 ────────────────────────────────────────────────────────────────╮│  64 bytes from 10.8.0.20: icmp_seq=2 ttl=64 time=0.388 ms          │
│     KIND      SERVER    PROBLEM                                        SINCE ││  64 bytes from 10.8.0.20: icmp_seq=3 ttl=64 time=0.401 ms          │
│ ▶ ✖ OFFLINE   backup02  no vitals for 15 h                            16 Dec ││  64 bytes from 10.8.0.20: icmp_seq=4 ttl=64 time=0.395 ms          │
│   ✖ OFFLINE   nas01     no vitals for 47 min                           16:58 ││  --- 10.8.0.20 ping statistics ---                                 │
│   ✖ ZFS       store01   a ZFS pool is not healthy                      16:50 ││  4 packets transmitted, 4 received, 0% packet loss, time 3004ms    │
│   ✖ SMART     store01   a drive reports a SMART failure                16:50 ││                                                                    │
│   ✖ DISK      media01   root disk 93% full                            <16:40 ││  any key closes                                                    │
│   ! MISSING   web03     no file on the hub                             17:00 ││                                                                    │
│   ! STALE     pve02     no vitals for 26 min                           17:22 ││                                                                    │
│   ! UNIT      media01   jellyfin.service failed                       <16:40 ││                                                                    │
│   ! MAGVAULT  store01   pool-02 drive EXAMPLE0001 failing              17:10 ││                                                                    │
│   ! LOGINS    gw02      14 failed SSH logins in the last hour          17:05 ││                                                                    │
│   ! FAIL2BAN  gw02      3 addresses banned                             17:05 ││                                                                    │
│   ! CLOCK     build01   clock 7 min ahead of the hub's                 17:00 ││                                                                    │
│   ! CPU       build01   load 19.5 on 8 cores                           17:00 ││                                                                    │
│   ! MEM       build01   memory 93% used                                17:00 ││                                                                    │
│   ! GPU       ai01      GPU 91% busy                                   17:00 ││                                                                    │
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
│ Current problems only. Resolved ones are in the log.                         ││                                                                    │
╰──────────────────────────────────────────────────────────────────────────────╯╰────────────────────────────────────────────────────────────────────╯
 any key closes
```

## Help (F1 or ?), 120x36, first page

```text
 stix   Servers > Help                                        laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Help ───────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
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
│  1. Install stix on every machine. There are two places to get the package from. Use one of them.                    │
│                                                                                                                      │
│     Our own archive, for Ubuntu 26.04 and 26.10 (amd64). Needs `curl`:                                               │
│       curl -fsSL https://ppa.painteddog.tv/painteddog-archive-keyring.gpg \                                          │
│         | sudo tee /usr/share/keyrings/painteddog-archive-keyring.gpg > /dev/null                                    │
│       sudo chmod 644 /usr/share/keyrings/painteddog-archive-keyring.gpg                                              │
│                                                                                                                      │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
 ↑↓ scroll   PgDn next page   a about stix   Esc back
```

## About (a in help), 120x36

```text
 stix   Servers > About stix                                  laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ About stix ─────────────────────────────────────────────────────────────────────────────────────────────────────────╮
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
│        Version    X.Y.Z, built from commit abc1234 of 19 Dec 2026                                                    │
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

╭─ Hub ────────────────────────────────────────────────────────╮╭─ Servers 9 ──────────────────────────────────────────╮
│ hub01 file     ✓ fresh   1 min ago                           ││   media01      ✓ fresh    17:29   3 min ago          │
│ Hub problems   none                                          ││   Address      10.8.0.40  192.168.1.60               │
╰──────────────────────────────────────────────────────────────╯│   Up           41d 2h    Login  admin  16 Dec 21:48  │
╭─ Problems 15 ────────────────────────────────────────────────╮│   Upgraded     14 Dec 2026                           │
│     KIND      SERVER    PROBLEM                        SINCE ││                                                      │
│ ▶ ✖ OFFLINE   backup02  no vitals for 15 h            16 Dec ││   ai01         ✓ fresh    17:28   4 min ago          │
│   ✖ OFFLINE   nas01     no vitals for 47 min           16:58 ││   Address      10.8.0.55                             │
│   ✖ ZFS       store01   a ZFS pool is not healthy      16:50 ││   Up           3d 20h    Login  admin  17 Dec 13:40  │
│   ✖ SMART     store01   a drive reports a SMART failu… 16:50 ││   Upgraded     14 Dec 2026                           │
│   ✖ DISK      media01   root disk 93% full            <16:40 ││                                                      │
│   ! MISSING   web03     no file on the hub             17:00 ││   pve02        ! stale    17:06   26 min ago         │
│   ! STALE     pve02     no vitals for 26 min           17:22 ││   Address      10.8.0.14  192.168.1.51               │
│   ! UNIT      media01   jellyfin.service failed       <16:40 ││   Up           41d 2h    Login  admin   9 Dec 20:11  │
│   ! MAGVAULT  store01   pool-02 drive EXAMPLE0001 fai… 17:10 ││   Upgraded     14 Dec 2026   ! updates waiting       │
│   ! LOGINS    gw02      14 failed SSH logins in the l… 17:05 ││                                                      │
│   ! FAIL2BAN  gw02      3 addresses banned             17:05 ││   nas01        ✖ offline  16:45   47 min ago         │
│   ! CLOCK     build01   clock 7 min ahead of the hub's 17:00 ││   Address      10.8.0.16                             │
│   ! CPU       build01   load 19.5 on 8 cores           17:00 ││   Up           —         Login  admin  15 Dec 10:00  │
│   ! MEM       build01   memory 93% used                17:00 ││   Upgraded     14 Dec 2026                           │
│   ! GPU       ai01      GPU 91% busy                   17:00 ││                                                      │
│                                                              ││   backup02     ✖ offline  02:32   15 h ago           │
│                                                              ││   Address      10.8.0.18                             │
│                                                              ││   Up           —         Login  none                 │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││ ▶ web03        ! no file on the hub                  │
│                                                              ││   Address      —                                     │
│                                                              ││   Up           —         Login  —                    │
│                                                              ││   Upgraded     —                                     │
│                                                              ││   4 more above                                       │
│ Current problems only. Resolved ones are in the log.         ││                                                      │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 ! web03 has no file on the hub
```

## Dashboard with paused servers, 120x36

```text
 stix   Servers ✖ 4 ! 9                                       laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Hub ────────────────────────────────────────────────────────╮╭─ Servers 9 ──────────────────────────────────────────╮
│ hub01 file     ✓ fresh   1 min ago                           ││   media01      ✓ fresh    17:29   3 min ago          │
│ Hub problems   none                                          ││   Address      10.8.0.40  192.168.1.60               │
╰──────────────────────────────────────────────────────────────╯│   Up           41d 2h    Login  admin  16 Dec 21:48  │
╭─ Problems 13 ────────────────────────────────────────────────╮│   Upgraded     14 Dec 2026                           │
│     KIND      SERVER   PROBLEM                         SINCE ││                                                      │
│ ▶ ✖ OFFLINE   nas01    no vitals for 47 min            16:58 ││   ai01         ✓ fresh    17:28   4 min ago          │
│   ✖ ZFS       store01  a ZFS pool is not healthy       16:50 ││   Address      10.8.0.55                             │
│   ✖ SMART     store01  a drive reports a SMART failure 16:50 ││   Up           3d 20h    Login  admin  17 Dec 13:40  │
│   ✖ DISK      media01  root disk 93% full             <16:40 ││   Upgraded     14 Dec 2026                           │
│   ! STALE     pve02    no vitals for 26 min            17:22 ││                                                      │
│   ! UNIT      media01  jellyfin.service failed        <16:40 ││   pve02        ! stale    17:06   26 min ago         │
│   ! MAGVAULT  store01  pool-02 drive EXAMPLE0001 fail… 17:10 ││   Address      10.8.0.14  192.168.1.51               │
│   ! LOGINS    gw02     14 failed SSH logins in the la… 17:05 ││   Up           41d 2h    Login  admin   9 Dec 20:11  │
│   ! FAIL2BAN  gw02     3 addresses banned              17:05 ││   Upgraded     14 Dec 2026   ! updates waiting       │
│   ! CLOCK     build01  clock 7 min ahead of the hub's  17:00 ││                                                      │
│   ! CPU       build01  load 19.5 on 8 cores            17:00 ││   nas01        ✖ offline  16:45   47 min ago         │
│   ! MEM       build01  memory 93% used                 17:00 ││   Address      10.8.0.16                             │
│   ! GPU       ai01     GPU 91% busy                    17:00 ││   Up           —         Login  admin  15 Dec 10:00  │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││   backup02     ○ paused since 17 Dec     ! 1 problem │
│                                                              ││   Address      10.8.0.18                             │
│                                                              ││   Up           —         Login  none                 │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││ ▶ web03        ○ paused since 11 Nov 2026  ! 36 days │
│                                                              ││   Address      —                                     │
│                                                              ││   Up           —         Login  —                    │
│                                                              ││   Upgraded     —                                     │
│                                                              ││   4 more above                                       │
│ Current problems only. Resolved ones are in the log.         ││                                                      │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 Tab problems   l log   r check now   F1 all keys   q quit
```

## Server detail of a paused server, 120x36

```text
 stix   Servers > backup02                                    laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ State ──────────────────────────────────────────────────╮╭─ Logins ─────────────────────────────────────────────────╮
│ State           ○ paused since 17 Dec 2026 02:20         ││ Last login      none                                     │
│ Last report     17 Dec 2026 02:32   15 h ago             ││ Failed logins   0 in the last hour                       │
│ Hostname        backup02                                 ││ fail2ban        — not installed                          │
│ Uptime          41d 2h                                   │╰──────────────────────────────────────────────────────────╯
│ Addresses       10.8.0.18                                │╭─ Recent sudo ────────────────────────────────────────────╮
╰──────────────────────────────────────────────────────────╯│ WHEN               WHO                                   │
╭─ Resources ──────────────────────────────────────────────╮│ 17 Dec 2026 16:11  admin                                 │
│ Load            0.76   1 core                            ││ 17 Dec 2026 16:14  admin                                 │
│ Load %          76 %                                     │╰──────────────────────────────────────────────────────────╯
│ Memory used     22 %                                     │╭─ Problems at its last report 17 Dec 2026 02:32 ──────────╮
│ Root disk       ✖ 92 %                                   ││   KIND  PROBLEM                                    SINCE │
│ GPU             — none fitted                            ││ ✖ DISK  root disk 92% full             15 Dec 2026 06:10 │
╰──────────────────────────────────────────────────────────╯│                                                          │
╭─ Health ─────────────────────────────────────────────────╮│                                                          │
│ ZFS             — not used                               ││                                                          │
│ Failed units    none                                     ││                                                          │
│ SMART           — not checked: no disk smartctl can read ││                                                          │
│ Updates         last 14 Dec 2026   none waiting          ││                                                          │
╰──────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────────╯













 Esc back   p ping   r check now   F1 all keys
```

## Paused servers, one with a problem, and no other, 120x36

```text
 stix   Servers ○ 1 paused with a problem                     laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Hub ────────────────────────────────────────────────────────╮╭─ Servers 9 ──────────────────────────────────────────╮
│ hub01 file     ✓ fresh   1 min ago                           ││ ▶ hub01        ✓ fresh    17:31   1 min ago          │
│ Hub problems   none                                          ││   Address      10.8.0.1                              │
╰──────────────────────────────────────────────────────────────╯│   Up           41d 2h    Login  admin  17 Dec 09:05  │
╭─ Problems 0 ─────────────────────────────────────────────────╮│   Upgraded     14 Dec 2026                           │
│ No problems on servers that are reporting.                   ││                                                      │
│                                                              ││   gw02         ✓ fresh    2 min ago  pause set 17:05 │
│ 6 of 8 servers reported in the last 15 minutes.              ││   Address      10.8.0.20  203.0.113.7                │
│ paused with a problem when last seen: backup02               ││   Up           62d 9h    Login  admin  17 Dec 16:10  │
│ 2 servers are paused: backup02, web03                        ││   Upgraded     14 Dec 2026                           │
│ Resolved problems are in the log.                            ││                                                      │
│                                                              ││   store01      ✓ fresh    17:30   2 min ago          │
│                                                              ││   Address      10.8.0.12  192.168.1.50               │
│                                                              ││   Up           14d 3h    Login  admin  17 Dec 14:22  │
│                                                              ││   Upgraded     14 Dec 2026   ! updates waiting       │
│                                                              ││                                                      │
│                                                              ││   build01      ✓ fresh    17:29   3 min ago          │
│                                                              ││   Address      10.8.0.31                             │
│                                                              ││   Up           5d 1h     Login  ci     17 Dec 17:02  │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││   media01      ✓ fresh    17:29   3 min ago          │
│                                                              ││   Address      10.8.0.40  192.168.1.60               │
│                                                              ││   Up           41d 2h    Login  admin  16 Dec 21:48  │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││   ai01         ✓ fresh    17:28   4 min ago          │
│                                                              ││   Address      10.8.0.55                             │
│                                                              ││   Up           3d 20h    Login  admin  17 Dec 13:40  │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││   4 more below                                       │
│                                                              ││                                                      │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 Tab servers   l log   r check now   F1 all keys   q quit
```

## Paused servers and no problem, 120x36

```text
 stix   Servers ✓ no problems                                 laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Hub ────────────────────────────────────────────────────────╮╭─ Servers 9 ──────────────────────────────────────────╮
│ hub01 file     ✓ fresh   1 min ago                           ││ ▶ hub01        ✓ fresh    17:31   1 min ago          │
│ Hub problems   none                                          ││   Address      10.8.0.1                              │
╰──────────────────────────────────────────────────────────────╯│   Up           41d 2h    Login  admin  17 Dec 09:05  │
╭─ Problems 0 ─────────────────────────────────────────────────╮│   Upgraded     14 Dec 2026                           │
│ ✓ Nothing needs attention                                    ││                                                      │
│                                                              ││   gw02         ✓ fresh    2 min ago  pause set 17:05 │
│   6 of 8 servers reported in the last 15 minutes.            ││   Address      10.8.0.20  203.0.113.7                │
│   2 servers are paused: backup02, web03                      ││   Up           62d 9h    Login  admin  17 Dec 16:10  │
│   Resolved problems are in the log.                          ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││   store01      ✓ fresh    17:30   2 min ago          │
│                                                              ││   Address      10.8.0.12  192.168.1.50               │
│                                                              ││   Up           14d 3h    Login  admin  17 Dec 14:22  │
│                                                              ││   Upgraded     14 Dec 2026   ! updates waiting       │
│                                                              ││                                                      │
│                                                              ││   build01      ✓ fresh    17:29   3 min ago          │
│                                                              ││   Address      10.8.0.31                             │
│                                                              ││   Up           5d 1h     Login  ci     17 Dec 17:02  │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││   media01      ✓ fresh    17:29   3 min ago          │
│                                                              ││   Address      10.8.0.40  192.168.1.60               │
│                                                              ││   Up           41d 2h    Login  admin  16 Dec 21:48  │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││   ai01         ✓ fresh    17:28   4 min ago          │
│                                                              ││   Address      10.8.0.55                             │
│                                                              ││   Up           3d 20h    Login  admin  17 Dec 13:40  │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││   4 more below                                       │
│                                                              ││                                                      │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 Tab servers   l log   r check now   F1 all keys   q quit
```

## Every server paused, 120x36

```text
 stix   Servers — none reporting                              laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Hub ────────────────────────────────────────────────────────╮╭─ Servers 2 ──────────────────────────────────────────╮
│ Its own file   ! not there                                   ││ ▶ gw02         ○ paused since 17 Dec    ! 2 problems │
│ Hub problems   none                                          ││   Address      10.8.0.20  203.0.113.7                │
╰──────────────────────────────────────────────────────────────╯│   Up           —         Login  admin  17 Dec 16:10  │
╭─ Problems 0 ─────────────────────────────────────────────────╮│   Upgraded     14 Dec 2026                           │
│ No server is reporting; 2 are paused: backup02, gw02         ││                                                      │
│ paused with a problem when last seen: backup02, gw02         ││   backup02     ○ paused since 17 Dec     ! 1 problem │
│ Resolved problems are in the log.                            ││   Address      10.8.0.18                             │
│                                                              ││   Up           —         Login  none                 │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 Tab servers   l log   r check now   F1 all keys   q quit
```

## Hub unreachable, 120x36

```text
 stix   Servers ✖ 6 ! 10                               laptop-1   ✖ hub unreachable   ! last checked 17:32   next 17:42

╭─ Hub ────────────────────────────────────────────────────────╮╭─ Servers 9 ──────────────────────────────────────────╮
│ ✖ The hub 10.8.0.1 can't be reached.                         ││ ▶ hub01        ✓ fresh    17:31   1 min ago          │
│   ssh: connect to host 10.8.0.1 port 22: No route to host;   ││   Address      10.8.0.1                              │
│   Connection closed                                          ││   Up           41d 2h    Login  admin  17 Dec 09:05  │
│   The last reports are still shown. F1 says under HUB what   ││   Upgraded     14 Dec 2026                           │
│   to do. r checks again.                                     ││                                                      │
╰──────────────────────────────────────────────────────────────╯│   gw02         ✓ fresh    17:30   2 min ago          │
╭─ Problems 16 ────────────────────────────────────────────────╮│   Address      10.8.0.20  203.0.113.7                │
│     KIND      SERVER    PROBLEM                        SINCE ││   Up           62d 9h    Login  admin  17 Dec 16:10  │
│ ▶ ✖ HUB       10.8.0.1  unreachable: ssh: connect to … 17:31 ││   Upgraded     14 Dec 2026                           │
│   ✖ OFFLINE   backup02  no vitals for 15 h            16 Dec ││                                                      │
│   ✖ OFFLINE   nas01     no vitals for 47 min           16:58 ││   store01      ✓ fresh    17:30   2 min ago          │
│   ✖ ZFS       store01   a ZFS pool is not healthy      16:50 ││   Address      10.8.0.12  192.168.1.50               │
│   ✖ SMART     store01   a drive reports a SMART failu… 16:50 ││   Up           14d 3h    Login  admin  17 Dec 14:22  │
│   ✖ DISK      media01   root disk 93% full            <16:40 ││   Upgraded     14 Dec 2026   ! updates waiting       │
│   ! MISSING   web03     no file on the hub             17:00 ││                                                      │
│   ! STALE     pve02     no vitals for 26 min           17:22 ││   build01      ✓ fresh    17:29   3 min ago          │
│   ! UNIT      media01   jellyfin.service failed       <16:40 ││   Address      10.8.0.31                             │
│   ! MAGVAULT  store01   pool-02 drive EXAMPLE0001 fai… 17:10 ││   Up           5d 1h     Login  ci     17 Dec 17:02  │
│   ! LOGINS    gw02      14 failed SSH logins in the l… 17:05 ││   Upgraded     14 Dec 2026                           │
│   ! FAIL2BAN  gw02      3 addresses banned             17:05 ││                                                      │
│   ! CLOCK     build01   clock 7 min ahead of the hub's 17:00 ││   media01      ✓ fresh    17:29   3 min ago          │
│   ! CPU       build01   load 19.5 on 8 cores           17:00 ││   Address      10.8.0.40  192.168.1.60               │
│   ! MEM       build01   memory 93% used                17:00 ││   Up           41d 2h    Login  admin  16 Dec 21:48  │
│   ! GPU       ai01      GPU 91% busy                   17:00 ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││   ai01         ✓ fresh    17:28   4 min ago          │
│                                                              ││   Address      10.8.0.55                             │
│                                                              ││   Up           3d 20h    Login  admin  17 Dec 13:40  │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││   4 more below                                       │
│ Current problems only. Resolved ones are in the log.         ││                                                      │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 Tab servers   l log   r check now   F1 all keys   q quit
```

## Desktops page (2), 150x42

```text
 stix   Servers ✖ 5 ! 10   Desktops ✖ 2 ! 2                                                 laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Problems 4 ─────────────────────────────────────────────────────────────────╮╭─ Desktops 6 ───────────────────────────────────────────────────────╮
│     KIND   DESKTOP  PROBLEM                                            SINCE ││ ▶ edit01       ● reporting  17:31   1 min ago                      │
│ ▶ ✖ SMART  edit02   a drive reports a SMART failure                    09:10 ││   Address      10.8.0.101                                          │
│   ✖ DISK   edit01   home disk 93% full                                16 Dec ││   Up           0d 8h     Login  user1  17 Dec 09:02                │
│   ! UNIT   sound01  jackd.service failed                               16:40 ││   Upgraded     14 Dec 2026                                         │
│   ! CLOCK  edit02   clock 9 min behind the hub's                       17:20 ││                                                                    │
│                                                                              ││   edit02       ● reporting  17:30   2 min ago                      │
│                                                                              ││   Address      10.8.0.102                                          │
│                                                                              ││   Up           2d 7h     Login  user2  17 Dec 08:44                │
│                                                                              ││   Upgraded     14 Dec 2026   ! updates waiting                     │
│                                                                              ││                                                                    │
│                                                                              ││   sound01      ● reporting  17:26   6 min ago                      │
│                                                                              ││   Address      10.8.0.105  192.168.1.71                            │
│                                                                              ││   Up           0d 8h     Login  admin  17 Dec 14:20                │
│                                                                              ││   Upgraded     14 Dec 2026                                         │
│                                                                              ││                                                                    │
│                                                                              ││   grade01      ○ last seen 14 Dec 18:05                ! 1 problem │
│                                                                              ││   Address      10.8.0.110                                          │
│                                                                              ││   Up           —         Login  user2  14 Dec 08:15                │
│                                                                              ││   Upgraded     2 Dec 2026                                          │
│                                                                              ││                                                                    │
│                                                                              ││   render03     ○ last seen 11 Nov 09:12                  ! 36 days │
│                                                                              ││   Address      10.8.0.113                                          │
│                                                                              ││   Up           —         Login  user3  10 Nov 09:30                │
│                                                                              ││   Upgraded     8 Nov 2026                                          │
│                                                                              ││                                                                    │
│                                                                              ││   cut04        ○ never reported                                    │
│                                                                              ││   Address      —                                                   │
│                                                                              ││   Up           —         Login  —                                  │
│                                                                              ││   Upgraded     —                                                   │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│                                                                              ││                                                                    │
│ Only desktops that are reporting are listed here.                            ││                                                                    │
│ 1 other had a problem when last seen: grade01                                ││                                                                    │
╰──────────────────────────────────────────────────────────────────────────────╯╰────────────────────────────────────────────────────────────────────╯
 Enter details   Tab desktops   1 servers   l log   r check now   F1 all keys
```

## Desktops page (2), 120x36

```text
 stix   Servers ✖ 5 ! 10   Desktops ✖ 2 ! 2                   laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Problems 4 ─────────────────────────────────────────────────╮╭─ Desktops 6 ─────────────────────────────────────────╮
│     KIND   DESKTOP  PROBLEM                            SINCE ││ ▶ edit01       ● reporting  17:31   1 min ago        │
│ ▶ ✖ SMART  edit02   a drive reports a SMART failure    09:10 ││   Address      10.8.0.101                            │
│   ✖ DISK   edit01   home disk 93% full                16 Dec ││   Up           0d 8h     Login  user1  17 Dec 09:02  │
│   ! UNIT   sound01  jackd.service failed               16:40 ││   Upgraded     14 Dec 2026                           │
│   ! CLOCK  edit02   clock 9 min behind the hub's       17:20 ││                                                      │
│                                                              ││   edit02       ● reporting  17:30   2 min ago        │
│                                                              ││   Address      10.8.0.102                            │
│                                                              ││   Up           2d 7h     Login  user2  17 Dec 08:44  │
│                                                              ││   Upgraded     14 Dec 2026   ! updates waiting       │
│                                                              ││                                                      │
│                                                              ││   sound01      ● reporting  17:26   6 min ago        │
│                                                              ││   Address      10.8.0.105  192.168.1.71              │
│                                                              ││   Up           0d 8h     Login  admin  17 Dec 14:20  │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││   grade01      ○ last seen 14 Dec 18:05  ! 1 problem │
│                                                              ││   Address      10.8.0.110                            │
│                                                              ││   Up           —         Login  user2  14 Dec 08:15  │
│                                                              ││   Upgraded     2 Dec 2026                            │
│                                                              ││                                                      │
│                                                              ││   render03     ○ last seen 11 Nov 09:12    ! 36 days │
│                                                              ││   Address      10.8.0.113                            │
│                                                              ││   Up           —         Login  user3  10 Nov 09:30  │
│                                                              ││   Upgraded     8 Nov 2026                            │
│                                                              ││                                                      │
│                                                              ││   cut04        ○ never reported                      │
│                                                              ││   Address      —                                     │
│                                                              ││   Up           —         Login  —                    │
│                                                              ││   Upgraded     —                                     │
│ Only desktops that are reporting are listed here.            ││                                                      │
│ 1 other had a problem when last seen: grade01                ││                                                      │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 Enter details   Tab desktops   1 servers   l log   r check now   F1 all keys
```

## Desktops page, further down, 120x36

```text
 stix   Servers ✖ 5 ! 10   Desktops ✖ 2 ! 2                   laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Problems 4 ─────────────────────────────────────────────────╮╭─ Desktops 6 ─────────────────────────────────────────╮
│     KIND   DESKTOP  PROBLEM                            SINCE ││   edit01       ● reporting  17:31   1 min ago        │
│ ▶ ✖ SMART  edit02   a drive reports a SMART failure    09:10 ││   Address      10.8.0.101                            │
│   ✖ DISK   edit01   home disk 93% full                16 Dec ││   Up           0d 8h     Login  user1  17 Dec 09:02  │
│   ! UNIT   sound01  jackd.service failed               16:40 ││   Upgraded     14 Dec 2026                           │
│   ! CLOCK  edit02   clock 9 min behind the hub's       17:20 ││                                                      │
│                                                              ││   edit02       ● reporting  17:30   2 min ago        │
│                                                              ││   Address      10.8.0.102                            │
│                                                              ││   Up           2d 7h     Login  user2  17 Dec 08:44  │
│                                                              ││   Upgraded     14 Dec 2026   ! updates waiting       │
│                                                              ││                                                      │
│                                                              ││   sound01      ● reporting  17:26   6 min ago        │
│                                                              ││   Address      10.8.0.105  192.168.1.71              │
│                                                              ││   Up           0d 8h     Login  admin  17 Dec 14:20  │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││ ▶ grade01      ○ last seen 14 Dec 18:05  ! 1 problem │
│                                                              ││   Address      10.8.0.110                            │
│                                                              ││   Up           —         Login  user2  14 Dec 08:15  │
│                                                              ││   Upgraded     2 Dec 2026                            │
│                                                              ││                                                      │
│                                                              ││   render03     ○ last seen 11 Nov 09:12    ! 36 days │
│                                                              ││   Address      10.8.0.113                            │
│                                                              ││   Up           —         Login  user3  10 Nov 09:30  │
│                                                              ││   Upgraded     8 Nov 2026                            │
│                                                              ││                                                      │
│                                                              ││   cut04        ○ never reported                      │
│                                                              ││   Address      —                                     │
│                                                              ││   Up           —         Login  —                    │
│                                                              ││   Upgraded     —                                     │
│ Only desktops that are reporting are listed here.            ││                                                      │
│ 1 other had a problem when last seen: grade01                ││                                                      │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 Enter details   p ping   Tab problems   1 servers   l log   r check now   F1 all keys
```

## Detail of a desktop that doesn't report, 120x36

```text
 stix   Desktops > grade01                                    laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ State ──────────────────────────────────────────────────╮╭─ Logins ─────────────────────────────────────────────────╮
│ State           ○ last seen 14 Dec 18:05                 ││ Last login      user2   14 Dec 2026 08:15                │
│ Last report     14 Dec 2026 18:05   2 days ago           ││ Failed logins   0 in the last hour                       │
│ Hostname        grade01                                  ││ fail2ban        — not installed                          │
│ Uptime          0d 8h                                    │╰──────────────────────────────────────────────────────────╯
│ Addresses       10.8.0.110                               │╭─ Recent sudo ────────────────────────────────────────────╮
╰──────────────────────────────────────────────────────────╯│ none                                                     │
╭─ Resources ──────────────────────────────────────────────╮╰──────────────────────────────────────────────────────────╯
│ Load            0.76   1 core                            │╭─ Problems when last seen 14 Dec 2026 18:05 ──────────────╮
│ Load %          76 %                                     ││   KIND  PROBLEM                                    SINCE │
│ Memory used     22 %                                     ││ ✖ ZFS   a ZFS pool is not healthy      14 Dec 2026 11:30 │
│ Root disk       26 %                                     ││                                                          │
│ GPU             — none fitted                            ││                                                          │
╰──────────────────────────────────────────────────────────╯│                                                          │
╭─ Health ─────────────────────────────────────────────────╮│                                                          │
│ ZFS             ✖ not healthy                            ││                                                          │
│ Failed units    none                                     ││                                                          │
│ SMART           — not checked: no disk smartctl can read ││                                                          │
│ Updates         last 2 Dec 2026   none waiting           ││                                                          │
╰──────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────────╯













 Esc back   p ping   r check now   F1 all keys
```

## Detail of a desktop that reports, 120x36

```text
 stix   Desktops > sound01                                    laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ State ──────────────────────────────────────────────────╮╭─ Logins ─────────────────────────────────────────────────╮
│ State           ● reporting                              ││ Last login      admin   17 Dec 2026 14:20   over ssh     │
│ Last report     17 Dec 2026 17:26   6 min ago            ││ Failed logins   0 in the last hour                       │
│ Hostname        sound01                                  ││ fail2ban        2 addresses banned                       │
│ Uptime          0d 8h                                    │╰──────────────────────────────────────────────────────────╯
│ Addresses       10.8.0.105   192.168.1.71                │╭─ Recent sudo ────────────────────────────────────────────╮
╰──────────────────────────────────────────────────────────╯│ none                                                     │
╭─ Resources ──────────────────────────────────────────────╮╰──────────────────────────────────────────────────────────╯
│ Load            0.76   1 core                            │╭─ Problems 1 ─────────────────────────────────────────────╮
│ Load %          76 %                                     ││   KIND  PROBLEM                                    SINCE │
│ Memory used     22 %                                     ││ ! UNIT  jackd.service failed           17 Dec 2026 16:40 │
│ Root disk       26 %                                     ││                                                          │
│ GPU             — none fitted                            ││                                                          │
╰──────────────────────────────────────────────────────────╯│                                                          │
╭─ Health ─────────────────────────────────────────────────╮│                                                          │
│ ZFS             — not used                               ││                                                          │
│ Failed units    ! jackd.service   cups.service ignored   ││                                                          │
│ SMART           — not checked: no disk smartctl can read ││                                                          │
│ Updates         last 14 Dec 2026   none waiting          ││                                                          │
╰──────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────────╯
╭─ Web pages ───────────────────────────────────────────────────────────────────────────── reported 17 Dec 2026 17:26 ─╮
│ CUPS  http://localhost:631  this machine only                                                                        │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯










 Esc back   p ping   r check now   F1 all keys
```

## Desktops page without problems, 120x36

```text
 stix   Servers ✖ 5 ! 10   Desktops ✓ no problems             laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Problems 0 ─────────────────────────────────────────────────╮╭─ Desktops 6 ─────────────────────────────────────────╮
│ ✓ Nothing needs attention                                    ││ ▶ edit01       ● reporting  17:31   1 min ago        │
│                                                              ││   Address      10.8.0.101                            │
│   3 of 6 desktops reported in the last 15 minutes.           ││   Up           0d 8h     Login  user1  17 Dec 09:02  │
│   Resolved problems are in the log.                          ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││   edit02       ● reporting  17:30   2 min ago        │
│                                                              ││   Address      10.8.0.102                            │
│                                                              ││   Up           2d 7h     Login  user2  17 Dec 08:44  │
│                                                              ││   Upgraded     14 Dec 2026   ! updates waiting       │
│                                                              ││                                                      │
│                                                              ││   sound01      ● reporting  17:26   6 min ago        │
│                                                              ││   Address      10.8.0.105  192.168.1.71              │
│                                                              ││   Up           0d 8h     Login  admin  17 Dec 14:20  │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││   grade01      ○ last seen 14 Dec 18:05              │
│                                                              ││   Address      10.8.0.110                            │
│                                                              ││   Up           —         Login  user2  14 Dec 08:15  │
│                                                              ││   Upgraded     2 Dec 2026                            │
│                                                              ││                                                      │
│                                                              ││   render03     ○ last seen 11 Nov 09:12    ! 36 days │
│                                                              ││   Address      10.8.0.113                            │
│                                                              ││   Up           —         Login  user3  10 Nov 09:30  │
│                                                              ││   Upgraded     8 Nov 2026                            │
│                                                              ││                                                      │
│                                                              ││   cut04        ○ never reported                      │
│                                                              ││   Address      —                                     │
│                                                              ││   Up           —         Login  —                    │
│                                                              ││   Upgraded     —                                     │
│                                                              ││                                                      │
│ Only desktops that are reporting are listed here.            ││                                                      │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 Tab desktops   1 servers   l log   r check now   F1 all keys
```

## Desktops page while only a silent one had a problem, 120x36

```text
 stix   Servers ✖ 5 ! 10   Desktops ○ 1 silent with a problem   lapto…   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Problems 0 ─────────────────────────────────────────────────╮╭─ Desktops 6 ─────────────────────────────────────────╮
│ No problems on desktops that are reporting.                  ││ ▶ edit01       ● reporting  17:31   1 min ago        │
│                                                              ││   Address      10.8.0.101                            │
│ 3 of 6 desktops reported in the last 15 minutes.             ││   Up           0d 8h     Login  user1  17 Dec 09:02  │
│ Resolved problems are in the log.                            ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││   edit02       ● reporting  17:30   2 min ago        │
│                                                              ││   Address      10.8.0.102                            │
│                                                              ││   Up           2d 7h     Login  user2  17 Dec 08:44  │
│                                                              ││   Upgraded     14 Dec 2026   ! updates waiting       │
│                                                              ││                                                      │
│                                                              ││   sound01      ● reporting  17:26   6 min ago        │
│                                                              ││   Address      10.8.0.105  192.168.1.71              │
│                                                              ││   Up           0d 8h     Login  admin  17 Dec 14:20  │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││   grade01      ○ last seen 14 Dec 18:05  ! 1 problem │
│                                                              ││   Address      10.8.0.110                            │
│                                                              ││   Up           —         Login  user2  14 Dec 08:15  │
│                                                              ││   Upgraded     2 Dec 2026                            │
│                                                              ││                                                      │
│                                                              ││   render03     ○ last seen 11 Nov 09:12    ! 36 days │
│                                                              ││   Address      10.8.0.113                            │
│                                                              ││   Up           —         Login  user3  10 Nov 09:30  │
│                                                              ││   Upgraded     8 Nov 2026                            │
│                                                              ││                                                      │
│                                                              ││   cut04        ○ never reported                      │
│                                                              ││   Address      —                                     │
│                                                              ││   Up           —         Login  —                    │
│                                                              ││   Upgraded     —                                     │
│ Only desktops that are reporting are listed here.            ││                                                      │
│ 1 other had a problem when last seen: grade01                ││                                                      │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 Tab desktops   1 servers   l log   r check now   F1 all keys
```

## Desktops page while none is reporting, 120x36

```text
 stix   Servers ✖ 5 ! 10   Desktops — none reporting          laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Problems 0 ─────────────────────────────────────────────────╮╭─ Desktops 3 ─────────────────────────────────────────╮
│ No desktop is reporting now.                                 ││ ▶ grade01      ○ last seen 14 Dec 18:05  ! 1 problem │
│                                                              ││   Address      10.8.0.110                            │
│                                                              ││   Up           —         Login  user2  14 Dec 08:15  │
│                                                              ││   Upgraded     2 Dec 2026                            │
│                                                              ││                                                      │
│                                                              ││   render03     ○ last seen 11 Nov 09:12    ! 36 days │
│                                                              ││   Address      10.8.0.113                            │
│                                                              ││   Up           —         Login  user3  10 Nov 09:30  │
│                                                              ││   Upgraded     8 Nov 2026                            │
│                                                              ││                                                      │
│                                                              ││   cut04        ○ never reported                      │
│                                                              ││   Address      —                                     │
│                                                              ││   Up           —         Login  —                    │
│                                                              ││   Upgraded     —                                     │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│ Only desktops that are reporting are listed here.            ││                                                      │
│ 1 other had a problem when last seen: grade01                ││                                                      │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 Tab desktops   1 servers   l log   r check now   F1 all keys
```

## Dashboard of a client that reads desktops too, 120x36

```text
 stix   Servers ✖ 5 ! 10   Desktops ✖ 2 ! 2                   laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Hub ────────────────────────────────────────────────────────╮╭─ Servers 9 ──────────────────────────────────────────╮
│ hub01 file     ✓ fresh   1 min ago                           ││ ▶ hub01        ✓ fresh    17:31   1 min ago          │
│ Hub problems   none                                          ││   Address      10.8.0.1                              │
╰──────────────────────────────────────────────────────────────╯│   Up           41d 2h    Login  admin  17 Dec 09:05  │
╭─ Problems 15 ────────────────────────────────────────────────╮│   Upgraded     14 Dec 2026                           │
│     KIND      SERVER    PROBLEM                        SINCE ││                                                      │
│ ▶ ✖ OFFLINE   backup02  no vitals for 15 h            16 Dec ││   gw02         ✓ fresh    17:30   2 min ago          │
│   ✖ OFFLINE   nas01     no vitals for 47 min           16:58 ││   Address      10.8.0.20  203.0.113.7                │
│   ✖ ZFS       store01   a ZFS pool is not healthy      16:50 ││   Up           62d 9h    Login  admin  17 Dec 16:10  │
│   ✖ SMART     store01   a drive reports a SMART failu… 16:50 ││   Upgraded     14 Dec 2026                           │
│   ✖ DISK      media01   root disk 93% full            <16:40 ││                                                      │
│   ! MISSING   web03     no file on the hub             17:00 ││   store01      ✓ fresh    17:30   2 min ago          │
│   ! STALE     pve02     no vitals for 26 min           17:22 ││   Address      10.8.0.12  192.168.1.50               │
│   ! UNIT      media01   jellyfin.service failed       <16:40 ││   Up           14d 3h    Login  admin  17 Dec 14:22  │
│   ! MAGVAULT  store01   pool-02 drive EXAMPLE0001 fai… 17:10 ││   Upgraded     14 Dec 2026   ! updates waiting       │
│   ! LOGINS    gw02      14 failed SSH logins in the l… 17:05 ││                                                      │
│   ! FAIL2BAN  gw02      3 addresses banned             17:05 ││   build01      ✓ fresh    17:29   3 min ago          │
│   ! CLOCK     build01   clock 7 min ahead of the hub's 17:00 ││   Address      10.8.0.31                             │
│   ! CPU       build01   load 19.5 on 8 cores           17:00 ││   Up           5d 1h     Login  ci     17 Dec 17:02  │
│   ! MEM       build01   memory 93% used                17:00 ││   Upgraded     14 Dec 2026                           │
│   ! GPU       ai01      GPU 91% busy                   17:00 ││                                                      │
│                                                              ││   media01      ✓ fresh    17:29   3 min ago          │
│                                                              ││   Address      10.8.0.40  192.168.1.60               │
│                                                              ││   Up           41d 2h    Login  admin  16 Dec 21:48  │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││                                                      │
│                                                              ││   ai01         ✓ fresh    17:28   4 min ago          │
│                                                              ││   Address      10.8.0.55                             │
│                                                              ││   Up           3d 20h    Login  admin  17 Dec 13:40  │
│                                                              ││   Upgraded     14 Dec 2026                           │
│                                                              ││   4 more below                                       │
│ Current problems only. Resolved ones are in the log.         ││                                                      │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 Enter details   Tab servers   2 desktops   l log   r check now   F1 all keys
```

## Desktops page before any desktop has reported, 120x36

```text
 stix   Servers ✖ 5 ! 10   Desktops — none yet                laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Problems 0 ─────────────────────────────────────────────────╮╭─ Desktops 0 ─────────────────────────────────────────╮
│ No desktop has reported yet.                                 ││ No desktop has reported yet.                         │
│                                                              ││ On a desktop: sudo stix setup desktop --hub ADDR     │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
│                                                              ││                                                      │
╰──────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
 Tab desktops   1 servers   l log   r check now   F1 all keys
```

## Dashboard in a terminal without colours, 120x36

```text
 stix   Servers ✖ 5 ! 10                                      laptop-1   ● hub reachable   ✓ checked 17:32   next 17:42

╭─ Hub ────────────────────────────────────────────────────────╮╭─ Servers 9 ──────────────────────────────────────────╮
│ hub01 file     ✓ fresh   1 min ago                           ││ ▶ hub01        ✓ fresh    17:31   1 min ago          │
│ Hub problems   none                                          ││   Address      10.8.0.1                              │
╰──────────────────────────────────────────────────────────────╯│   Up           41d 2h    Login  admin  17 Dec 09:05  │
╔═ Problems 15 ════════════════════════════════════════════════╗│   Upgraded     14 Dec 2026                           │
║     KIND      SERVER    PROBLEM                        SINCE ║│                                                      │
║ ▶ ✖ OFFLINE   backup02  no vitals for 15 h            16 Dec ║│   gw02         ✓ fresh    17:30   2 min ago          │
║   ✖ OFFLINE   nas01     no vitals for 47 min           16:58 ║│   Address      10.8.0.20  203.0.113.7                │
║   ✖ ZFS       store01   a ZFS pool is not healthy      16:50 ║│   Up           62d 9h    Login  admin  17 Dec 16:10  │
║   ✖ SMART     store01   a drive reports a SMART failu… 16:50 ║│   Upgraded     14 Dec 2026                           │
║   ✖ DISK      media01   root disk 93% full            <16:40 ║│                                                      │
║   ! MISSING   web03     no file on the hub             17:00 ║│   store01      ✓ fresh    17:30   2 min ago          │
║   ! STALE     pve02     no vitals for 26 min           17:22 ║│   Address      10.8.0.12  192.168.1.50               │
║   ! UNIT      media01   jellyfin.service failed       <16:40 ║│   Up           14d 3h    Login  admin  17 Dec 14:22  │
║   ! MAGVAULT  store01   pool-02 drive EXAMPLE0001 fai… 17:10 ║│   Upgraded     14 Dec 2026   ! updates waiting       │
║   ! LOGINS    gw02      14 failed SSH logins in the l… 17:05 ║│                                                      │
║   ! FAIL2BAN  gw02      3 addresses banned             17:05 ║│   build01      ✓ fresh    17:29   3 min ago          │
║   ! CLOCK     build01   clock 7 min ahead of the hub's 17:00 ║│   Address      10.8.0.31                             │
║   ! CPU       build01   load 19.5 on 8 cores           17:00 ║│   Up           5d 1h     Login  ci     17 Dec 17:02  │
║   ! MEM       build01   memory 93% used                17:00 ║│   Upgraded     14 Dec 2026                           │
║   ! GPU       ai01      GPU 91% busy                   17:00 ║│                                                      │
║                                                              ║│   media01      ✓ fresh    17:29   3 min ago          │
║                                                              ║│   Address      10.8.0.40  192.168.1.60               │
║                                                              ║│   Up           41d 2h    Login  admin  16 Dec 21:48  │
║                                                              ║│   Upgraded     14 Dec 2026                           │
║                                                              ║│                                                      │
║                                                              ║│   ai01         ✓ fresh    17:28   4 min ago          │
║                                                              ║│   Address      10.8.0.55                             │
║                                                              ║│   Up           3d 20h    Login  admin  17 Dec 13:40  │
║                                                              ║│   Upgraded     14 Dec 2026                           │
║                                                              ║│   4 more below                                       │
║ Current problems only. Resolved ones are in the log.         ║│                                                      │
╚══════════════════════════════════════════════════════════════╝╰──────────────────────────────────────────────────────╯
 Enter details   Tab servers   l log   r check now   F1 all keys   q quit
```

## Terminal too small

```text
The terminal is 100×12; stix needs at least 120×36. Make the window larger, or press q to quit.











```

## Splash, 120x36, while the hub is asked

```text







                                                         ⣀
                                                         ⣿
                                                        ⢰⢿⡀
                                                        ⣸⠈⡇
                                                        ⡏ ⡇
                                                       ⢠⠇ ⢻
                                                       ⢸  ⢸            ⣀⣀
                                             ⣀⣀        ⡟  ⠘⡇        ⢀⣴⠟⠋⠙⠻⣦⡀
                                          ⣀⣴⠾⠋⠙⠳⣦⣀    ⢠⡇   ⡇     ⣀⣠⡶⠟⠁    ⠈⠻⢶⣄⣀
                             ⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛⠋⠁    ⠈⠙⠛⠛⠛⢷⣸    ⢻  ⡟⠛⠛⠋⠉          ⠉⠙⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛
                                                     ⠈⠛    ⢸ ⢸⠃
                                                      ⠘    ⠸⡆⡞
                                                            ⣷⠇
                                                            ⠿

                                               V I T A L S T A T I S T I X
                                              Exception-only server monitor

                                   ✓ settings     ✓ saved copies     ● asking the hub
                                        ━━━━━━━━━━━━━━━━━━━━━━━━━━──────────────

                                          X.Y.Z   ·   Painted Dog TV (Pty) Ltd







```

## Splash, 150x42

```text










                                                                        ⣀
                                                                        ⣿
                                                                       ⢰⢿⡀
                                                                       ⣸⠈⡇
                                                                       ⡏ ⡇
                                                                      ⢠⠇ ⢻
                                                                      ⢸  ⢸            ⣀⣀
                                                            ⣀⣀        ⡟  ⠘⡇        ⢀⣴⠟⠋⠙⠻⣦⡀
                                                         ⣀⣴⠾⠋⠙⠳⣦⣀    ⢠⡇   ⡇     ⣀⣠⡶⠟⠁    ⠈⠻⢶⣄⣀
                                            ⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛⠋⠁    ⠈⠙⠛⠛⠛⢷⣸    ⢻  ⡟⠛⠛⠋⠉          ⠉⠙⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛⠛
                                                                    ⠈⠛    ⢸ ⢸⠃
                                                                     ⠘    ⠸⡆⡞
                                                                           ⣷⠇
                                                                           ⠿

                                                              V I T A L S T A T I S T I X
                                                             Exception-only server monitor

                                                  ✓ settings     ✓ saved copies     ● asking the hub
                                                       ━━━━━━━━━━━━━━━━━━━━━━━━━━──────────────

                                                         X.Y.Z   ·   Painted Dog TV (Pty) Ltd










```

## Splash on the Linux console, 120x36

```text







                                                         █
                                                        ▄█
                                                        █▀█
                                                        █ █
                                                       ▄█ █
                                                       █  █
                                                       █  ▀█        ▄▄▀▀▀▀█▄
                                          ▄▄█▀▀█▄▄    ▄█   █      ▄█▀      ▀█▄
                             ▀▀▀▀▀▀▀▀▀▀▀▀▀▀      ▀▀▀▀██    █  █▀▀▀▀          ▀▀▀▀▀▀▀▀▀▀▀▀▀▀
                                                      ▀    █ █▀
                                                      ▀    ▀██
                                                            █▀
                                                            ▀

                                               V I T A L S T A T I S T I X
                                              Exception-only server monitor

                                   ✓ settings     ✓ saved copies     ● asking the hub
                                        ━━━━━━━━━━━━━━━━━━━━━━━━━━──────────────

                                          X.Y.Z   ·   Painted Dog TV (Pty) Ltd








```

## Splash without UTF-8, 120x36

```text

















                                               V I T A L S T A T I S T I X
                                              Exception-only server monitor

















```
