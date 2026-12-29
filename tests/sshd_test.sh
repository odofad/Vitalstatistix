#!/usr/bin/env bash
# What the SSH server itself makes of the lock-down that `stix setup hub` writes: for each of the
# hub's two accounts, and for everybody else. It asks `sshd -T`, which only reads settings. At the end it
# starts an sshd of its own, on the loopback and as this user, to see what a key can forward, and what
# copying a file needs. This machine's own settings are not read.
# Usage: bash tests/sshd_test.sh   (not as root)

set -uo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
[ "$(id -u)" -ne 0 ] || { echo "run as a normal user"; exit 2; }
sshd=/usr/sbin/sshd
[ -x "$sshd" ] || { echo "skipped: no $sshd here (openssh-server)"; exit 0; }

T=$(mktemp -d)
server=""
trap '[ -z "$server" ] || kill "$server"; rm -rf "$T"' EXIT
fail=0
check() { if [ "$2" = "$3" ]; then :; else fail=1; printf 'FAIL %s\n  want: %q\n  got:  %q\n' "$1" "$2" "$3"; fi; }

ssh-keygen -q -t ed25519 -N '' -f "$T/host_key"
{ echo "HostKey $T/host_key"; cat "$here/../src/setup/stix.conf"; } > "$T/sshd_config"
# asked FILE WHO: what sshd says of the settings there. OpenSSH 10.5 writes the names with capitals; here all are
# in lower case, as up to 10.2.
asked() { "$sshd" -T -f "$1" -C "$2" 2>&1 | awk '{ sub(/^[^ ]+/, tolower($1)); print }'; }
# of ACCOUNT: the settings that hold for its connections.
of() { asked "$T/sshd_config" "user=$1,host=pc1,addr=10.0.0.1"; }
# setting ACCOUNT NAME
setting() { of "$1" | awk -v name="$2" '$1 == name { sub(/^[^ ]+ /, ""); print }'; }

check "the settings are good" "" "$("$sshd" -t -f "$T/sshd_config" 2>&1)"
for pair in vitals:/var/server-status vitals-desktops:/var/desktop-status; do
  account="${pair%%:*}"
  check "$account: its folder" "${pair#*:}" "$(setting "$account" chrootdirectory)"
  check "$account: a key list that is root's" /etc/stix/authorized_keys/%u "$(setting "$account" authorizedkeysfile)"
  check "$account: only SFTP" "internal-sftp -u 0027 -P setstat,lsetstat,mkdir,rmdir,remove,symlink,hardlink,rename,posix-rename" \
    "$(setting "$account" forcecommand)"
  for no in passwordauthentication permittty allowtcpforwarding permittunnel x11forwarding; do
    check "$account: $no" no "$(setting "$account" "$no")"
  done
  check "$account: nothing is forwarded" yes "$(setting "$account" disableforwarding)"
done
check "a tunnel that others may have" "yes no" "$({ echo 'PermitTunnel yes'; cat "$T/sshd_config"; } > "$T/tunnel"
  for who in admin vitals; do asked "$T/tunnel" "user=$who,host=pc1,addr=10.0.0.1" | sed -n 's/^permittunnel //p'; done | paste -sd ' ')"
check "both alike, but for the folder" "$(of vitals | grep -v '^chrootdirectory')" "$(of vitals-desktops | grep -v '^chrootdirectory')"
# A name that only starts like one of them is nobody's account here.
for other in admin vitals-desktop vitals-desktops2 vitals2; do
  check "$other: not locked in" "none none" "$(setting "$other" chrootdirectory) $(setting "$other" forcecommand)"
done

# How sshd puts the lists of users and groups, which `stix setup hub` reads (src/setup/login.rs), and
# that it answers for each kind of Match line that a hub may have.
{ echo 'AllowUsers admin vitals'; echo 'AllowGroups ssh-users'; cat "$T/sshd_config"
  printf 'Match LocalPort 2222\n    PermitTTY no\nMatch LocalAddress 10.0.0.9\n    PermitTTY no\nMatch Host x Address 10.0.0.9\n    DenyUsers vitals\n'; } > "$T/more"
more() { asked "$T/more" 'user=vitals,host=10.0.0.1,addr=10.0.0.1,laddr=10.0.0.1,lport=22'; }
check "a line for each user" $'allowusers admin\nallowusers vitals' "$(more | grep '^allowusers')"
check "a line for each group" "allowgroups ssh-users" "$(more | grep '^allowgroups')"
check "a list that isn't set has no line" "" "$(more | grep '^deny')"

# What a key can forward, which needs no command: with the block of stix.conf, and with lines before it
# as in `a_hub_that_another_ssh_setting_opens` (src/setup/hub.rs), where setup ends with an error.
# As no root this sshd lets only this user in, and can't lock it into a folder.
me=$(id -un)
ssh-keygen -q -t ed25519 -N '' -f "$T/key"
block=$(sed -n "/^Match User vitals\$/,/^Match User vitals-desktops\$/p" "$here/../src/setup/stix.conf" \
  | sed "\$d; s/^Match User .*/Match User $me/; s|AuthorizedKeysFile .*|AuthorizedKeysFile $T/keys|; /ChrootDirectory/d")
free_port() { local p; for p in $(shuf -i 20000-30000 -n 20); do (exec 3<>"/dev/tcp/127.0.0.1/$p") 2>/dev/null || { echo "$p"; return; }; done; }
as_client=(-F none -i "$T/key" -o BatchMode=yes -o StrictHostKeyChecking=no -o UserKnownHostsFile="$T/known")
# serve PORT KEY_OPTIONS GLOBAL_LINES LINES: that sshd, with GLOBAL_LINES for everybody and LINES before
# stix's own in the block.
serve() {
  printf '%s%s\n' "$2" "$(cat "$T/key.pub")" > "$T/keys"
  printf 'HostKey %s\nListenAddress 127.0.0.1:%s\nPidFile none\nStrictModes no\nUsePAM no\n%bMatch User %s\n%b%s\n' \
    "$T/host_key" "$1" "$3" "$me" "$4" "$block" > "$T/own"
  "$sshd" -D -e -f "$T/own" 2> "$T/log" & server=$!
  for _ in $(seq 50); do grep -q 'Server listening' "$T/log" && break; sleep 0.1; done
}
# forwards LINES KEY_OPTIONS: "open" or "shut", for a connection back to that sshd through itself.
forwards() {
  local port to client got="" ssh
  port=$(free_port); to=$(free_port)
  serve "$port" "$2" '' "$1"
  ssh=(ssh -N "${as_client[@]}" -p "$port" -o ExitOnForwardFailure=yes -L "127.0.0.1:$to:127.0.0.1:$port")
  timeout 20 "${ssh[@]}" "$me@127.0.0.1" > /dev/null 2>&1 & client=$!
  # Its end of the tunnel opens once the key is let in.
  for _ in $(seq 100); do (exec 3<>"/dev/tcp/127.0.0.1/$to") 2>/dev/null && break; sleep 0.1; done
  # shellcheck disable=SC2016  # expanded by that bash
  got=$(timeout 5 bash -c 'exec 3<>"/dev/tcp/127.0.0.1/$1"; head -c 4 <&3' _ "$to" 2>/dev/null)
  grep -q '^Accepted publickey' "$T/log" || echo "the key wasn't let in: $(tail -n 2 "$T/log")"
  kill "$client" "$server" 2>/dev/null; wait "$client" "$server" 2>/dev/null; server=""
  if [ "$got" = "SSH-" ]; then echo open; else echo shut; fi
}
# copies GLOBAL_LINES: what comes of a file by scp, as the servers send theirs, and by sftp, as the clients
# get them.
copies() {
  local port got=""
  port=$(free_port); echo x > "$T/file"; rm -f "$T/by_scp" "$T/by_sftp"
  serve "$port" 'restrict ' "$1" ''
  timeout 20 scp "${as_client[@]}" -P "$port" "$T/file" "$me@127.0.0.1:$T/by_scp" > /dev/null 2>&1
  timeout 20 sftp "${as_client[@]}" -P "$port" -b - "$me@127.0.0.1" <<<"get $T/file $T/by_sftp" > /dev/null 2>&1
  [ "$(grep -c '^Accepted publickey' "$T/log")" -eq 2 ] || echo "the key wasn't let in: $(tail -n 2 "$T/log")"
  kill "$server" 2>/dev/null; wait "$server" 2>/dev/null; server=""
  for file in by_scp by_sftp; do [ ! -s "$T/$file" ] || got+="${got:+ }$file"; done
  echo "${got:-nothing}"
}
if [ -z "$(free_port)" ] || ! type -P ssh > /dev/null; then echo "skipped: what a key can do (no ssh or no free port)"
else
  opens='    DisableForwarding no\n    AllowTcpForwarding yes\n'
  check "as stix wrote it" shut "$(forwards '' '')"
  check "with one of the two before it" shut "$(forwards '    AllowTcpForwarding yes\n' '')"
  check "with both before it a key can forward, whatever the forced command" open "$(forwards "$opens" '')"
  check "but not a key as stix writes it down" shut "$(forwards "$opens" 'restrict ')"
  # The forced command replaces what the line runs, but without the line sshd refuses both (login.rs).
  check "no Subsystem line: nothing can be copied" nothing "$(copies '')"
  check "one with another name: nor then" nothing "$(copies 'Subsystem other internal-sftp\n')"
  for line in internal-sftp /usr/lib/openssh/sftp-server /nowhere; do
    check "Subsystem sftp $line" "by_scp by_sftp" "$(copies "Subsystem sftp $line\n")"
  done
fi

[ "$fail" -eq 0 ] && echo "sshd_test: passed"
exit "$fail"
