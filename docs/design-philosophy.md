# Design philosophy

The principles stix is built around. When a change is unclear, these decide it.

## Exception-only

The dashboard shows what needs attention and nothing else. A healthy server never appears in
the Problems list. Every server is still listed in the Servers pane, so you can check on one,
but the eye goes to problems first. "Nothing to see" must mean "nothing is wrong".

## Files are the protocol

Each server writes one plain `key=value` file every 10 minutes and copies it to the hub. There
is no database, no agent and no network service of stix's own: SSH keys, cron and scp do the
work. A server exists because its file exists; a client that wants to be told when one has none
can list it (`expect=NAME`). You can `ls` and `cat` everything when stix itself is not running.

## The hub only stores

The hub is a folder. It runs the same collector as any server, plus a locked-down account
that can copy files in and out. Clients do all the judging, so a hub can be replaced by setting
up another one.

## History rides in the file

Each file carries the last 12 samples. A client is right the moment it starts, the hub keeps
no state, and the "busy for 20 minutes" rules need no database.

## Wrong is worse than missing

A check that can't run says `unknown`, never `healthy` or `0`. A broken file keeps the last good
copy and says UNREADABLE. An unreachable hub keeps showing what was last shown and logs nothing
else, because stix can't tell a dead server from a dead hub.

## Everything is a file, for other programs too

A program reports its health by keeping a small text file and registering it once
(`docs/app-health.md`). stix reads it as `nobody` and never runs the program's code.

## Small and boring

One package for every role, one account on the hub, and no crate that ratatui doesn't already
bring. Plain bash for the collector, plain Rust for the client. Features that need a second
account, a daemon or a database wait until real use proves they are needed (`docs/PLAN.md`,
"Deferred work").

## Secure by shape

The hub's account can only copy files in one folder, can't change its own keys, and sees
nothing else on the hub. stix never handles a password. Files from servers are treated as
untrusted wherever they are read. What a stolen key can still do is written down
(`docs/PLAN.md`, "Accepted risks") rather than hidden.

## Like Magvault

stix and Magvault are one family: the same rulebook layout, the same keys (Esc back, q quit,
F1 help, `a` About), the same look, the same Rust version and the same PPA.
