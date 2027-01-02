# Changelog

What changed in each release, for people running stix. The package's own history is in
`debian/changelog`.

## Unreleased

Servers that are switched off on purpose
Update the hub for the commands, and the computers you watch from to see it.
- New: on the hub, `sudo stix hub pause NAME` says that a server is switched off on purpose, `sudo stix
  hub resume NAME` ends that, and `sudo stix hub paused` lists all. Set it first, then shut the server
  down within the hour: a report after that hour ends the pause by itself.
- A paused server shows "paused" and since when, and not STALE, OFFLINE or MISSING, with the problems it
  had at its last report on its page. `stix status` counts it apart. The problem log gets a PAUSED line.
- `stix hub forget` ends a pause too.
- An older stix on a client still shows OFFLINE. Going back to an older version on the hub and running
  `sudo stix setup hub` there deletes the list of paused servers.

Watching
These need the new version on the server.
- A server with ZFS shows a lower memory use than before, and no longer a false MEM warning: the cache
  that ZFS can give back isn't counted as in use.
- A graphics card that stix has no tool to read isn't called "none fitted" any more: the server's page
  says "not checked: no supported GPU tool", with the card's maker or model. Update the computer you
  watch from too.
- A failing drive that was replaced, then plugged in again while still failing, starts failing anew:
  when it is taken out again, only a drive that comes after that counts as its replacement. Before, the
  server could show as healthy although that drive was never replaced.

Problems
- When a report's name on the hub is a folder, UNREADABLE says so and to move it away there, and OFFLINE
  keeps saying it. Update the computer you watch from to see these words.

Dashboard
- "r check now" is always in the bottom line. With a server or a desktop selected it could be left out.
  The width of the window decides now, not a number of keys, so the other keys that work there show too.
- After the computer has slept past the time of a check, the dashboard checks as soon as it wakes up.
  Before, it could show old data for a long time, with a "next" time that had passed.
- When that check can't reach the hub, as before the network is up, the screen stays as it was and stix
  tries once more a minute later; r checks at once. The failure is shown and logged only if that try
  fails too.
- The About page (F1, then a) has the logo again.

## 0.1.6 — desktops, web pages, a new look, and readings that say "unknown" (December 2026)

This is 0.1.6: desktops, the web pages of your servers, a new look, and readings that say "unknown"
where they used to say "fine".

Updating
- Nothing has to be set up again, and machines with 0.1.5 and with this version work together. Update
  the clients first, then the servers and the hub: a client with 0.1.5 shows the new SMART warnings
  (see "Drives") as a SMART failure.
- What is new about a server, such as its web pages, shows once that server is updated.
- From 0.1.4 or older `sudo apt-get upgrade` holds stix back, because `smartmontools` comes along: see
  "Updating" under 0.1.5, which counts for you too. From 0.1.5 it doesn't.
- If a script reads the output of `stix status`: the problems have a new order (see "Using it").
- Before you go back to 0.1.5 or older, take the `desktop_user=` and `expect_desktop=` lines out of your
  client config (see "Desktops"), or stix doesn't start. A desktop can't go back: 0.1.5 doesn't know
  that role.
- If a machine stops reporting after the upgrade, check `/etc/default/stix` on it (see "Setting up").

Desktops (new)
- `sudo stix setup desktop --hub ADDR` sets up a computer that people work at. It reports like a server,
  but to an account of its own on the hub, `vitals-desktops`: a desktop's key can't read or write a
  server's file, nor a server's key a desktop's.
- A hub that is set up already works on as it is. When you want desktops: run `sudo stix setup hub` on
  it again, which adds the second account and leaves the first alone, then `stix setup client` again on
  each client that is to see them.
- The dashboard has a page for them: `2` opens it and `1` the servers again, also from the log. It lists
  the problems of the desktops that are reporting, and every desktop with when it was last seen.
  "! 1 problem" marks one that had a problem then, "! 36 days" one that nobody has seen for 30 days or
  more, and "never reported" one that you expect (`expect_desktop=NAME`). While none is reporting it
  says so, and not that there are no problems. Nor is there a green tick while a desktop that is off had
  a problem when it was last seen: "○ 1 silent with a problem". A client that reads no desktops looks as
  before.
- What was wrong with a desktop that is off comes from its last report, so a computer that never saw it
  report shows that too.
- `stix status --desktops` prints the desktops' problems, with exit codes like those of `stix status`,
  which stays about the servers. A desktop that is off or away is no problem. What was wrong with it
  stays open in the problem log until it reports again. CPU, MEM, GPU, LOGINS and FAIL2BAN don't count
  on a desktop. `stix web` lists the desktops' web pages too.
- Nothing about the servers waits for the desktops. When the hub doesn't answer for the desktops, stix
  gives up on them after 15 seconds and tries again at the next check, and another `stix status` or
  dashboard shows its servers meanwhile.
- However often desktops come and go, they take at most half of a problem log that is shortened.
- A desktop that can't reach the hub sends no mail and tries again 10 minutes later. Any other failure,
  such as a refused key, is still told. After a day without a report delivered its own journal says so
  (`journalctl -t stix`), once a day.
- A desktop's last login is the last person at its login screen. Only when there is no record of one is
  it the last login of any kind, and one over SSH is marked as such in the report.
- `/etc/stix/ignored_units` on a desktop names failed services that are no problem there, one a line
  (F1, Files and places). The report still names them.
- `stix hub forget NAME` removes a desktop too. When a server and a desktop have the same name it asks
  for `--server` or `--desktop`.

Web pages (new)
- Every server reports which programs on it have a web page, and at which address: Forgejo, Jellyfin,
  Syncthing, CUPS and Open WebUI. The page of a server (Enter) shows them, and `stix web` prints them
  for all servers or for one. It is a list to look things up in, never a problem, and stix never opens
  an address. An admin can add, correct and hide entries in `/etc/stix/web_addresses` on the server
  (F1, Files and places). An address is shown when the server has it itself, and Syncthing with the
  name of its account. Everyone who can read the reports sees the names and addresses, but nothing else
  from the programs' settings.

Drives
- A SAS drive that says it is going to fail is a SMART problem now. Only the words of other drives were
  understood before.
- New warning (!) for a SAS drive that only warns, of its temperature for example: "a drive reports a
  warning: specified temperature exceeded". When it goes on to fail, the same problem turns serious.
- A drive that was failing and then gives no answer is still a SMART failure, where it could look
  "healthy". When the server doesn't see it any more, that is a warning (!), "a drive that was failing
  is gone", until it is back and well, a new drive is there, or 30 days have passed. Each failing drive
  needs a new one of its own. If you took it out on purpose, `sudo /usr/lib/stix/collect_vitals.sh
  --forget-drives` on that server ends it. The server's page says so too.
- A failing drive that 0.1.5 saw isn't lost with the update. When every drive gives a good verdict it
  becomes "a drive that was failing is gone". While one gives none, as a USB stick does, it stays a
  SMART failure for 30 days, and from then on the warning "a listed drive may be failing", for as long
  as that drive is there. Look at your drives, and if none is failing, end it with the command that the
  server's page shows: `sudo /usr/lib/stix/collect_vitals.sh --forget-drives`.

Watching
These need the new version on the server.
- A reading that could not be taken is "unknown", where it said that all was well. Failed units and sudo
  use said "none" when their tool failed, failed logins 0, fail2ban "none banned", updates "none
  waiting", and the addresses were empty. So too SMART when a drive that could be read before can't be
  any more (it is asked again in the next run, not a day later), logins and sudo use when a journal file
  that could have newer ones can't be read, fail2ban when its answer isn't whole, and the GPU when a
  card doesn't tell its use any more. A server without a journal, or without systemd, shows "unknown"
  there from now on.
- A tool that fails for about 20 minutes is a CHECK, "zpool gave no answer", like one that hangs. So is
  a fail2ban that isn't running, unless it is switched off, and an app whose health can't be read. A
  tool that has nothing to check is none, such as the ZFS tools in a container, or a graphics tool whose
  driver isn't loaded or whose card doesn't tell its use.
- On Ubuntu 26.10 one dead network mount held up the report and left the root disk's figure unknown.
  The root disk stays watched now.
- On a full disk the collector says one clear line, "can't write ...: disk full", also when a tool gives
  no answer in the same run, and leaves its notes on the drives as they were.
- A machine with one core has "1 core" in its CPU line, where it said "1 cores".

Problems and the log
- A problem no longer goes away because its reading is unknown. It stays, counts, and says so: "reading
  unknown since 14:20". Only a report that all is well ends it, or that there is nothing to check any
  more, such as after a tool was removed.
- The log no longer says that the problems of a server are resolved when it goes offline. They aren't
  listed while it is, and show again when it reports, unless they are solved.
- CPU, MEM and GPU no longer say "for 30 min", which was often wrong: they show after 20 minutes. The
  dashboard and the log say since when. `stix status`, and so a mail from cron, no longer says how long.
  A problem that is open during the update stays the same one.
- "<15:46" beside a problem means what "before 15:46" did: it was there at 15:46 already, and stix can't
  tell how long.
- FAIL2BAN has the time at which it began from the server's own reports, as the others do.
- A problem log that can't be read or written no longer hides the problems. They are shown, and then
  "could not read the problem log: ..." or "could not write the problem log: ...". The dashboard says
  that the check is done, but for that.

Using it
- The dashboard has new colours on a dark ground: values are bright, labels and times grey, and
  the pane in use has a blue border. Every state has a mark in front of its word, such as
  `✓ fresh`, `! stale` or `✖ offline`, so it reads the same without colours. It uses as many
  colours as the terminal has, and none when `NO_COLOR` is set.
- Problems is a table with heads, and shows since when in every window size. Servers has its
  figures in columns that line up, without the lines of `=`, and says how many servers are
  above and below. An offline server no longer says how long it has been up. Ages are in words:
  `3 min ago`, `2 days ago`.
- When nothing is wrong, the dashboard says so, and how many servers reported in the last
  15 minutes.
- When the hub can't be reached or a check fails, the Hub box says why in whole sentences, that
  the last reports are still shown, and where the help says what to do.
- A server's page has its readings, logins, sudo use, apps and problems in panes of their own. A
  reading that is a problem has that problem's mark and colour, long texts go on in the next
  line, and all addresses, failed services and app records show. If they don't fit, the last
  line says how many lines there are below.
- When a server is offline, can't be read or was left out of a check, its readings are all grey,
  under a line such as "as of its last report, 27 Dec 2026 16:45". The state of one that can't be
  read is "unreadable", with the time its newest file arrived, and no longer "fresh"; the
  Servers pane and the Hub box say the same.
- The problem log is a table with heads that stay when it scrolls, and long lines are no longer
  cut. An exported log is unchanged. A second export within the same minute no longer fails: its
  file has `-2` after the time.
- In the help every key stands out. Lines of ping are whole in a narrow window.
- "updates waiting" is yellow, not red, because it is no problem.
- The dashboard writes dates as `27 Dec 2026`. The log file, an exported log and `stix status`
  are unchanged.
- Serious problems (✖) come before those that need a look (!), on every screen, in `stix status`
  and so in a mail from cron. Before, MISSING and STALE stood above ZFS, for example. The problem
  log is written in the same order as before.
- When something is in the way of stix's own lock file, "could not check" says what: "it is a
  folder, not a file; move it away", or "it is no file, and stix can't remove it, because another
  program locks its folder". Before, it said "Is a directory (os error 21)" for the first.
- Every page has the same top line: where you are, with the number of serious problems and of
  warnings on the dashboard, this computer's name, whether the hub can be reached, and when stix
  last checked and checks next. After a check that failed it shows the time of the last good one.
  The boxes with the time and the version are gone; the version is in About.
- The bottom line shows only the keys that do something right now. F1 still lists them all. A
  message takes its place until the next key, on every page.
- The first start after you log in opens with the name of stix and what it is doing, for about 3
  seconds. The first check runs meanwhile. Any key skips it and does nothing else.
- Ctrl-C quits from everywhere, as `q` does on the dashboard. Before, it did nothing there, and on
  the log page it asked whether to clear the log. In a window that is too small `q` now quits
  whatever is open, as the message there says, and every other key but Ctrl-C is ignored.
- When something else ends the dashboard, such as `kill` or closing the terminal's window, it now
  gives the terminal back as it was and stops the copying first. Before, the shell showed nothing
  of what you typed until `reset`.
- `stix status` that is ended by Ctrl-C or `kill` stops its copying too. Before, that could go on
  for up to 90 seconds. Its output and exit codes are the same.
- The dashboard could say "a check is running; press c again in a moment" when none was. It no longer
  does.
- The About screen has no logo any more; `stix about` keeps it.

Setting up
- `sudo stix setup hub` now checks the hub's own ssh settings at the end. It ends with an error, with
  everything in place, when they keep one of the two accounts out, such as `AllowUsers`, or let it do
  more than copy files into its folder, or have no `Subsystem sftp` line, which copying needs. It names
  the setting. It ends with an error too when it can't read what sshd says about an account, and so
  can't tell. Other settings that differ from stix's own are a warning. Where sshd listens on several
  ports, port 22 has to let them in, because stix uses that one.
- `stix setup client` run again leaves your `expect=` lines and comments where they are, and changes
  only `hub=`, `user=` and `desktop_user=`.
- A key is a server's, a desktop's or a client's. `stix hub add-key` refuses one that the hub has as
  another kind, and gives the command that takes it out there.
- `stix hub forget` takes a name such as `node-red` when `--server` or `--desktop` is added.
- `setup desktop` refuses on a server, and `setup node` on a desktop: they change nothing, and name the
  steps to change over.
- An `/etc/default/stix` that 0.1.5 reported with still works. One whose role can't be read, such as
  with `export` in front, is no longer passed over in silence: the collector says what is wrong, also in
  the journal, and setup changes nothing. Nor does it when the file names no role at all on a machine
  that has the key of a server or a desktop: it shows the file. The collector says the same then, and no
  longer to run setup. A missing or bad `STIX_HUB_HOST` is told like the others, and goes to the journal
  too. A folder or something else in the place of that file, one that isn't text and one that can't be
  read each have a message of their own.
- A folder with the name of the hub's own report is an error on the hub. The report went into it, and
  nothing said so.

Package
- `stix setup node` says how to switch off the service that comes with smartmontools, where it is
  certain that no disk has SMART and that service has failed.

## 0.1.5 — missing servers, tools that hang, and since when (December 2026)

Updating
- Update the clients first, then the servers and the hub. What is new in a report, such as CHECK
  and the `/home` disk, comes only from updated servers. Machines with the old and the new
  version work together, but an older client doesn't show what is new in a report. Most of all,
  it says nothing about a tool that hangs on an updated server (see CHECK below), where it used
  to show that server as OFFLINE.
- `sudo apt-get upgrade` holds this version back, because it never adds a new package, and
  `smartmontools` comes along now (see Package below). `sudo apt upgrade`,
  `sudo apt-get dist-upgrade` and `sudo apt install stix` install both.
- MISSING, CHECK and the home disk are new problems, so `stix status` can exit with 1, and cron
  can send mail, where 0.1.4 was silent.
- Before you remove a server, see the line about `stix hub forget` under Watching.
- Nothing has to be set up again.
- stix 0.1.4 and older refuse a client config with an `expect=` line (see MISSING below), and
  then don't start. Update a client before you add such lines, and take them out before you go
  back to an older version.
- Going back to 0.1.4 is safe for the problem log.
- If a script reads the output of `stix status`: it has a new last line (see "Using it").

Watching
- New problem MISSING: list the servers you expect in `~/.config/stix/config`, one
  `expect=NAME` line each, and stix says when one has no file on the hub. Without such lines
  nothing changes. `stix setup client` run again keeps these lines and your comments. In the
  Servers pane such a server has a row of its own after the others, in yellow; it isn't counted.
- The time beside a problem is when it began, not when stix first looked: it comes from the
  server's own reports of the last two hours, so a client that was off all night no longer says
  "since" this morning. "before 15:46" means that it was there at 15:46 already, and stix can't
  tell how long. This goes for ZFS, SMART, DISK, UNIT, LOGINS, CPU, MEM and GPU. In the log, a
  line can now have an earlier time than the one above it.
- New problem CHECK: a tool on a server that didn't answer within 20 seconds is named, for
  example `zpool did not answer in 20 s`. A hung tool no longer holds up the whole report and
  makes the server look OFFLINE: only what that tool checks is unknown. A tool that can't be
  stopped, for example because of a dead disk, isn't started again until the old one is gone.
- A failing drive is reported even when another drive in the same server hangs.
- A run of the collector that is stopped by hand (Ctrl-C) takes the tool it was running with it.
- An app's health file on a dead network folder can no longer hold up the report either.
- DISK also watches `/home` where it is a local disk of its own (`home disk 93% full`).
- LOGINS also counts attempts that only tried a key, and every password tried for a user who
  doesn't exist, not only the first. The number can be higher than before on the same server.
  Where sshd logs at `LogLevel VERBOSE` it can also be lower: keys refused before one that fits
  no longer count.
- A server removed with `stix hub forget` that still runs its collector adds six failed logins
  an hour on the hub, so the hub shows LOGINS. It stops when that server's cron job is stopped
  or the server is set up again.
- On systems without the `last` command, such as a standard Ubuntu 26.04, the last login also
  covers logins at the machine itself, not only SSH. The `syncstix` account is left out.
  When the last login can't be read it is `unknown`, not `none`.
- A domain name such as `DOM\user` is shown whole as the last login.
- A server whose report is dated in the future no longer counts as fresh: it is stale, with
  a CLOCK line, and OFFLINE when that date hasn't changed for 35 minutes.
- When the hub's clock can't be read, a HUB line says that ages use this computer's clock.
- On a slow connection a check uses what did arrive, and one HUB line says how many servers
  were not copied. Those go first next time, and keep the state last shown for up to half an
  hour. With over 500 files on the hub, servers already known go first.
- When a folder in the client's cache keeps stix from noting how long it has missed a server, a
  HUB line says so (`old reports may look new`) and which folder to move away. The same goes for
  what it keeps about one server (`problems of web01 may not show`); that no longer stops the
  check for all the others. When its report can't be kept, its problems stay as shown last for
  half an hour, and then it is UNREADABLE.
- A reading is `unknown`, never `none`, when the tool's answer didn't arrive whole. Finding the
  reason for a failed write has the same 20-second limit, so it can't hold up the reports.
- A disk, memory or GPU percentage that isn't a whole number from 0 to 100 is shown as unknown.
- A failed unit named `-` is logged once, not at every check.
- The path of an app's health file can be at most 1,024 characters; with a longer one the app
  is shown as unknown.

Using it
- `l` opens the log as well as `L`.
- Half a key sequence, such as Alt and `[` together, or a key that the dashboard doesn't know no
  longer stops the clock, the running check and the next checks until another key is pressed.
- When its terminal is gone, stix ends in every case; before, it could go on and use a whole CPU.
- When there are problems, `stix status` has a new last line that counts them and the servers,
  such as `2 problems (3 servers)`. It is left out while the hub can't be reached. With one
  server it now says `1 server`, also in `no problems (1 server)`, where it said `1 servers`.
  The exit codes are the same.
- A server's details say "not checked" when nothing watches its drives (before: "not present"),
  and keep long app names apart from their state.
- `stix setup client` stops at a line in the config that it doesn't know, says which line, and
  changes nothing. Before, it dropped the line.
- The client's config can be a link to a file of your own: setup writes that file and keeps the
  link. `stix status` and the dashboard also take a link to a file of root's, for a config that is
  managed centrally; setup leaves such a file alone. A link to nothing or to any other user's
  file is refused, and the message names the target. A pipe, a device, a folder with files in it
  or a config over 1 MB is refused at once, by `stix status` too.
- Every check now ends. Before, two things could hold one up without a limit: another stix on the
  same computer that hangs in its check, and something that the copying had started and that
  lives on. For the first, `stix status` and the Hub box now say
  "could not check: another stix hangs" and name the process, after about two minutes.
- While another stix checks, the dashboard says "waiting for another stix", not "refreshing".
- Quitting the dashboard during a check also ends the copying. Before, starting stix again at once
  could say "could not check: clearing …".
- If a check stops because of a fault in stix, the Hub box says where and why, and the next
  check runs as usual. Before, the dashboard could say "refreshing" for ever.
- The Hub box also shows what a HUB line says, below the problems of the hub's own machine, and
  "+2 more" counts what doesn't fit.
- A message in the dashboard's bottom line goes away at the next key or check.
- The About screen is centred, and it and `stix about` no longer have a Family line.

Security
- The client's copies of the reports and its problem log can be read only by the user who runs
  stix. Existing ones are closed to others at the next check.
- A file over 64 KB on the hub is no longer downloaded, and at most 500 files are. Such a file
  makes only that server UNREADABLE; all others stay current.
- Failed logins are counted only from the SSH server's own log records, so other users on
  that server can't add false ones.

Package
- `smartmontools` is now a recommended package, so apt installs it with stix and drives are
  checked. To do without: `sudo apt install --no-install-recommends stix`; the server's details
  then say "not checked".
- It brings a service of its own, which stix doesn't use. On a server with real drives its
  service also runs by itself and can mail root about a failing drive. On a real machine
  without SMART disks that service fails, and stix shows it as UNIT. Switch it off there:
  `sudo systemctl disable --now smartmontools`, then
  `sudo systemctl reset-failed smartmontools`.

## 0.1.4 — smaller findings from the 0.1.3 test run (December 2026)

- CPU, MEM and GPU "for 30 min" are judged by the reports' own times, not their count:
  running the collector by hand three times in a minute no longer looks like half an hour.
- A full disk gives one plain line from the collector (`can't write …: disk full`) instead of
  a raw `printf: write error`.
- `setup hub` on a hub whose key list was lost says so, and that every server and client
  must register again.
- When registering a key fails, setup says who refused: the login (a key-only hub) or the
  hub's own command (for example a hub that isn't set up yet), with the right next step.
- A config path that is an empty folder is replaced by setup; a folder with files in it is
  refused by name. No `.stix-tmp` file is left behind, and the client's error names the file.
- After a damaged last line in the problem log, the next entry starts on a new line.

## 0.1.3 — fixes from the second security and maintenance audit (December 2026)

Security
- The hub writes its own file through the root-owned folder above `files/`, so a stolen key
  can no longer race root into changing permissions on a system file.
- The hub's `vitals` account can no longer delete, rename or link files, or make folders.
  Run `sudo stix setup hub` on the hub to apply this. (A testbed build that also blocked
  `fsetstat` corrupted shorter reports; scp needs it to cut a file to length. Not released.)
- One odd entry on the hub (a folder named `x.vitals`, an unreadable file) no longer blinds
  every client: that server shows UNREADABLE and everything else stays current.
- A hand-made file can no longer flood clients: the collector's limits (apps, records, failed
  units, servers) apply on the client too, and the problem log is kept under 1 MB, keeping
  every open problem.
- Invisible and right-to-left Unicode characters are stripped from server text; connections
  to the hub trust only stix's own host key and offer only stix's key.

Correctness
- A missing folder on the hub is a HUB problem ("folder can't be read"), never
  "no problems (0 servers)".
- A client with a wrong clock shows every server's real state, plus one line saying its own
  clock is off. Ages are measured by the hub's clock.
- The dashboard and a cron `stix status` running at the same time no longer corrupt each
  other: one check at a time.
- `setup hub` refuses on a machine that is a node.
- `hub forget` refuses key labels, says which key it removed, and finishes cleanly after a
  rename. Client keys are labelled with the user too, so two users on one machine keep both.
- A damaged problem log is reported, never treated as empty and logged again on every check.
- App names ending in `-problems` are refused (they would hide themselves).
- Smaller: no dead line when scrolling to the end; captured tool output is capped; the setup
  test fetch is a real check.

Package
- Depends on `iproute2`; built from 81 crates instead of 163; the install hint shows only on
  a fresh install; the source installer refuses to run over the package.

## 0.1.2 — fixes from the 0.1.1 install test (December 2026)

- `setup node` refuses to run on the hub. On 0.1.1 it turned the hub into a node and made its
  key list unreadable, so every server and client was refused. If that happened, run
  `sudo stix setup hub` on the hub to put it right.
- `apt remove` no longer leaves a cron job that runs a missing collector every 10 minutes.
- `hub add-key` takes only `node-<host>` and `client-<host>` labels, as setup prints them, and
  `hub forget` also finds older keys added without `node-`. It now fails when it finds no key.
- No more crash when the output is cut short (`stix about | head`), the disk is full, or the
  dashboard is started without a terminal.
- Clearer messages: a missing admin name, why the hub can't be reached during setup,
  `hub forget` with an unknown name, and `stix setup` or `stix hub` on their own.
- The package keeps `help.txt` readable (not gzipped) and ships `app-health.md`; the README
  points to what is installed.

## 0.1.1 — fixes from the first install (December 2026)

- Setting up against a hub that accepts only SSH keys: when the login fails, setup now says
  everything else is done and prints the one line to run on the hub, on its own line so it
  copies cleanly. The help explains `--no-ssh` for such hubs.
- A server whose settings were purged and stix installed again no longer stops quietly: the
  collector and the package both say to run `sudo stix setup node` again.
- `stix <command> --help` shows the usage.
- Servers pane: "last upgrade: <date> · updates waiting" instead of the confusing
  "unknown (updates available)".
- The ping window covers the Servers pane, so nothing shows through beside it.
- The package now installs the README, the changelog, the help text and the app-health
  examples in `/usr/share/doc/stix/`.

## 0.1.0 — first release (December 2026)

The first release, for Ubuntu 26.04 (resolute).

**Watching**
- Every server sends a vitals file to the hub every 10 minutes: load, memory, root disk,
  ZFS, SMART (daily), failed services, logins, sudo use (who and when), updates, GPU,
  fail2ban, uptime, addresses and the machine id, plus 12 samples of history.
- Servers are fresh (under 15 minutes), stale (15 to 35) or offline (over 35), by the hub's
  clock.
- Problems: HUB, OFFLINE, STALE, UNREADABLE, DUPLICATE, ZFS, SMART, DISK, UNIT, APPS, APP,
  LOGINS, FAIL2BAN, CLOCK, CPU, MEM and GPU. Busy CPU, memory or GPU counts only after half an
  hour; a broken file keeps the last good copy; an unreachable hub changes nothing it can't
  know.
- App health: any program can report its own problems with a small file (`docs/app-health.md`).

**Using it**
- `stix`: the dashboard. Problems, servers, the hub, details, the problem log (clear, export),
  ping, a full help page (F1) and an About page.
- `stix status`: the same answer as text, with exit codes for scripts and cron.
- `stix setup hub|node|client`, `stix hub add-key`, `stix hub forget`: setting machines up and
  retiring them. stix never handles a password.

**Security**
- The hub's `vitals` account can only copy files in one folder: SFTP only, chrooted, no
  forwarding, and a key list it can't change. Reviewed in an independent audit; every
  finding is fixed or recorded.
