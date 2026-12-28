#!/usr/bin/env bash
# What the SSH server itself makes of the lock-down that `stix setup hub` writes: for each of the
# hub's two accounts, and for everybody else. It asks `sshd -T`, which only reads settings; nothing
# is started, and this machine's own settings are not read.
# Usage: bash tests/sshd_test.sh   (not as root)

set -uo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
[ "$(id -u)" -ne 0 ] || { echo "run as a normal user"; exit 2; }
sshd=/usr/sbin/sshd
[ -x "$sshd" ] || { echo "skipped: no $sshd here (openssh-server)"; exit 0; }

T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
fail=0
check() { if [ "$2" = "$3" ]; then :; else fail=1; printf 'FAIL %s\n  want: %q\n  got:  %q\n' "$1" "$2" "$3"; fi; }

ssh-keygen -q -t ed25519 -N '' -f "$T/host_key"
{ echo "HostKey $T/host_key"; cat "$here/../src/setup/stix.conf"; } > "$T/sshd_config"
# of ACCOUNT: the settings that hold for its connections.
of() { "$sshd" -T -f "$T/sshd_config" -C "user=$1,host=pc1,addr=10.0.0.1" 2>&1; }
# setting ACCOUNT NAME
setting() { of "$1" | awk -v name="$2" '$1 == name { sub(/^[^ ]+ /, ""); print }'; }

check "the settings are good" "" "$("$sshd" -t -f "$T/sshd_config" 2>&1)"
for pair in vitals:/var/server-status vitals-desktops:/var/desktop-status; do
  account="${pair%%:*}"
  check "$account: its folder" "${pair#*:}" "$(setting "$account" chrootdirectory)"
  check "$account: a key list that is root's" /etc/stix/authorized_keys/%u "$(setting "$account" authorizedkeysfile)"
  check "$account: only SFTP" "internal-sftp -u 0027 -P setstat,lsetstat,mkdir,rmdir,remove,symlink,hardlink,rename,posix-rename" \
    "$(setting "$account" forcecommand)"
  for no in passwordauthentication permittty allowtcpforwarding x11forwarding; do
    check "$account: $no" no "$(setting "$account" "$no")"
  done
  check "$account: nothing is forwarded" yes "$(setting "$account" disableforwarding)"
done
check "both alike, but for the folder" "$(of vitals | grep -v '^chrootdirectory')" "$(of vitals-desktops | grep -v '^chrootdirectory')"
# A name that only starts like one of them is nobody's account here.
for other in admin vitals-desktop vitals-desktops2 vitals2; do
  check "$other: not locked in" "none none" "$(setting "$other" chrootdirectory) $(setting "$other" forcecommand)"
done

# How sshd puts the lists of users and groups, which `stix setup hub` reads (src/setup/login.rs), and
# that it answers for each kind of Match line that a hub may have.
{ echo 'AllowUsers admin vitals'; echo 'AllowGroups ssh-users'; cat "$T/sshd_config"
  printf 'Match LocalPort 2222\n    PermitTTY no\nMatch LocalAddress 10.0.0.9\n    PermitTTY no\nMatch Host x Address 10.0.0.9\n    DenyUsers vitals\n'; } > "$T/more"
more() { "$sshd" -T -f "$T/more" -C 'user=vitals,host=10.0.0.1,addr=10.0.0.1,laddr=10.0.0.1,lport=22' 2>&1; }
check "a line for each user" $'allowusers admin\nallowusers vitals' "$(more | grep '^allowusers')"
check "a line for each group" "allowgroups ssh-users" "$(more | grep '^allowgroups')"
check "a list that isn't set has no line" "" "$(more | grep '^deny')"

[ "$fail" -eq 0 ] && echo "sshd_test: passed"
exit "$fail"
