#!/usr/bin/env bash
# Tests for the search for web pages in scripts/collect_vitals.sh. Everything is made up: the
# programs' settings are written into a temp folder, and stand-ins answer for the system's tools.
# It reads no settings of this machine.
# Usage: bash tests/web_pages_test.sh   (not as root)

set -uo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
[ "$(id -u)" -ne 0 ] || { echo "run as a normal user"; exit 2; }
script="$here/../scripts/collect_vitals.sh"
T=$(mktemp -d)
# shellcheck source-path=SCRIPTDIR source=stand_ins.sh
. "$here/stand_ins.sh"
# What a failed test left running goes too.
trap 'end_tools; rm -rf "${T:?}"' EXIT
R="$T/root" B="$T/bin" S="$T/state"
mkdir -p "$R/etc/forgejo" "$R/etc/jellyfin" "$R/etc/cups" "$R/home/ann" "$R/home/bob" "$R/etc/stix" "$B" "$S" "$T/away"
export STIX_WEB_ROOT="$R" STIX_WEB_LIST="$R/etc/stix/web_addresses" STIX_STATE_DIR="$S"
# shellcheck source-path=SCRIPTDIR source=../scripts/collect_vitals.sh
. "$script"
set +e

pass=0 fail=0
check() {
  if [ "$2" = "$3" ]; then pass=$((pass + 1))
  else fail=$((fail + 1)); printf 'FAIL %s\n  want: %q\n  got:  %q\n' "$1" "$2" "$3"
  fi
}
moved=0
# Out of the way; nothing is deleted before the end.
away() { moved=$((moved + 1)); mv -T -- "$1" "$T/away/$moved"; }

# --- the parsers -------------------------------------------------------------

# A marker beside every address: it stands for the keys, tokens and hashes in these files.
SECRET=MARKER-c2VjcmV0
forgejo() { printf '%s\n' "APP_NAME = x" "INTERNAL_TOKEN = $SECRET" "[server]" "LFS_JWT_SECRET = $SECRET" "DOMAIN = git.example.org" \
  "ROOT_URL = https://git.example.org/" "$@" "[mailer]" "PASSWD = $SECRET" "PROTOCOL = smtps" "HTTP_PORT = 1"; }
check "forgejo: defaults" "http|0.0.0.0|3000|" "$(forgejo | parse_forgejo)"
check "forgejo: all three" "https|10.0.0.5|8443|" "$(forgejo 'PROTOCOL = https' 'HTTP_ADDR=10.0.0.5' '  HTTP_PORT : 8443 ; why' | parse_forgejo)"
check "forgejo: quoted, and CRLF" "http|::1|3001|" "$(forgejo $'HTTP_ADDR = `::1`\r' $'HTTP_PORT = "3001"\r' | parse_forgejo)"
check "forgejo: the last one counts, not a comment" "http|0.0.0.0|2|" "$(forgejo 'HTTP_PORT = 1' 'HTTP_PORT = 2' '; HTTP_PORT = 3' '#HTTP_PORT = 4' | parse_forgejo)"
for p in http+unix unix fcgi fcgi+unix HTTP gopher; do check "forgejo: PROTOCOL $p" unknown "$(forgejo "PROTOCOL = $p" | parse_forgejo)"; done
check "forgejo: a reference to another value" unknown "$(forgejo 'HTTP_ADDR = %(DOMAIN)s' | parse_forgejo)"
check "forgejo: a quote that never ends" unknown "$(forgejo "HTTP_ADDR = \`x" | parse_forgejo)"
for v in '"""10.0.0.5"""' '"10.0.0.5" x' '"' "\`x\` y"; do check "forgejo: an odd value: $v" unknown "$(forgejo "HTTP_ADDR = $v" | parse_forgejo)"; done
check "forgejo: a comment after a quoted value" "http|10.0.0.5|3000|" "$(forgejo 'HTTP_ADDR = "10.0.0.5" ; why' | parse_forgejo)"
# shellcheck disable=SC1003  # a backslash, not a quote
for v in 'LANDING = """' 'LANDING = a \' 'LANDING = `a'; do check "forgejo: a value of several lines: $v" unknown "$(forgejo "$v" 'HTTP_PORT = 1' | parse_forgejo)"; done
check "forgejo: no section" "http|0.0.0.0|3000|" "$(echo 'APP_NAME = x' | parse_forgejo)"

jellyfin() { printf '%s\n' '<?xml version="1.0" encoding="utf-8"?>' '<NetworkConfiguration xmlns:xsi="x">' "  <CertificatePassword>$SECRET</CertificatePassword>" \
  "$@" '  <PublicHttpPort>1</PublicHttpPort>' '  <PublicHttpsPort>2</PublicHttpsPort>' '</NetworkConfiguration>'; }
tls=('<EnableHttps>true</EnableHttps>' '<RequireHttps>true</RequireHttps>' '<CertificatePath>/x.pfx</CertificatePath>')
check "jellyfin: defaults" "http|*|8096|" "$(jellyfin | parse_jellyfin)"
check "jellyfin: port and path" "http|*|80|/films" "$(jellyfin '<BaseUrl>films/</BaseUrl>' '<InternalHttpPort>80</InternalHttpPort>' | parse_jellyfin)"
check "jellyfin: https" "https|*|8920|" "$(jellyfin "${tls[@]}" | parse_jellyfin)"
check "jellyfin: https that isn't required" "http|*|8096|" "$(jellyfin "${tls[0]}" "${tls[2]}" | parse_jellyfin)"
check "jellyfin: required, but switched off" "http|*|8096|" "$(jellyfin "${tls[1]}" "${tls[2]}" | parse_jellyfin)"
check "jellyfin: https without a certificate" "http|*|8096|" "$(jellyfin "${tls[0]}" "${tls[1]}" '<CertificatePath />' | parse_jellyfin)"
check "jellyfin: both ports the same" "https|*|8920|" "$(jellyfin "${tls[@]}" '<InternalHttpPort>9000</InternalHttpPort>' '<InternalHttpsPort>9000</InternalHttpsPort>' | parse_jellyfin)"
at() { local a; echo '<LocalNetworkAddresses>'; for a in "$@"; do echo "<string>$a</string>"; done; echo '</LocalNetworkAddresses>'; }
check "jellyfin: one address" "http|10.0.0.5|8096|" "$(jellyfin "$(at 10.0.0.5)" | parse_jellyfin)"
check "jellyfin: the first that others can reach" "http|10.0.0.5|8096|" "$(jellyfin "$(at 127.0.0.1 10.0.0.5 10.0.0.6)" | parse_jellyfin)"
check "jellyfin: rather one that isn't link-local" "http|fd00::5|8096|" "$(jellyfin "$(at ::1 fe80::5 fd00::5 10.0.0.6)" | parse_jellyfin)"
check "jellyfin: link-local isn't only this machine" "http|FE80::5|8096|" "$(jellyfin "$(at 127.0.0.1 FE80::5)" | parse_jellyfin)"
check "jellyfin: rather one that isn't link-local, IPv4" "http|10.0.0.6|8096|" "$(jellyfin "$(at 127.0.0.1 169.254.1.2 10.0.0.6)" | parse_jellyfin)"
check "jellyfin: only this machine" "http|127.0.0.1|8096|" "$(jellyfin "$(at 127.0.0.1)" | parse_jellyfin)"
check "jellyfin: an empty address is all" "http|*|8096|" "$(jellyfin "$(at '')" | parse_jellyfin)"
check "jellyfin: an interface's name" "http|eth0|8096|" "$(jellyfin "$(at eth0)" | parse_jellyfin)"
for p in 'a//b' '../x' 'a b' 'a?b' "$(printf 'x%.0s' $(seq 65))"; do check "jellyfin: an odd path '$p'" unknown "$(jellyfin "<BaseUrl>$p</BaseUrl>" | parse_jellyfin)"; done
check "jellyfin: cut off" unknown "$(jellyfin | head -n 4 | parse_jellyfin)"
check "jellyfin: no IPv4" unknown "$(jellyfin '<EnableIPv4>false</EnableIPv4>' | parse_jellyfin)"

syncthing() { printf '%s\n' '<configuration version="51">' '<device id="X"><address>tcp://192.0.2.1:22000</address></device>' "$@" "</configuration>"; }
gui() { printf '<gui %s>\n<address>%s</address>\n<user>ann</user>\n<password>%s</password>\n<apikey>%s</apikey>\n</gui>\n' "$1" "$2" "$SECRET" "$SECRET"; }
check "syncthing: as installed" "http|127.0.0.1|8384|" "$(syncthing "$(gui 'enabled="true" tls="false" sendBasicAuthPrompt="false"' 127.0.0.1:8384)" | parse_syncthing)"
check "syncthing: https" "https|0.0.0.0|8384|" "$(syncthing "$(gui 'enabled="true" tls="true"' 0.0.0.0:8384)" | parse_syncthing)"
check "syncthing: IPv6" "http|[::1]|8384|" "$(syncthing "$(gui "tls='false'" '[::1]:8384')" | parse_syncthing)"
check "syncthing: only a port is all addresses" "http||8384|" "$(syncthing "$(gui 'tls="false"' :8384)" | parse_syncthing)"
check "syncthing: switched off" none "$(syncthing "$(gui 'enabled="false" tls="false"' 127.0.0.1:8384)" | parse_syncthing)"
for a in 127.0.0.1 /run/st.sock unix:///run/st.sock '' '[::1]'; do check "syncthing: address '$a'" unknown "$(syncthing "$(gui 'enabled="true"' "$a")" | parse_syncthing)"; done
check "syncthing: no gui" unknown "$(syncthing | parse_syncthing)"
check "syncthing: two" unknown "$(syncthing "$(gui '' 127.0.0.1:1)" "$(gui '' 127.0.0.1:2)" | parse_syncthing)"
check "syncthing: cut off" unknown "$(syncthing "$(gui '' 127.0.0.1:1)" | head -n 4 | parse_syncthing)"

cups() { printf '%s\n' "$@" '<Location />' '  Order allow,deny' '  Listen 10.0.0.1:1' '</Location>'; }
check "cups: as installed" "http|localhost|631|" "$(cups 'Listen localhost:631' 'Listen /run/cups/cups.sock' 'DefaultEncryption Required' 'WebInterface Yes' | parse_cups)"
check "cups: no line about it" "http|localhost|631|" "$(cups 'Listen localhost:631' | parse_cups)"
for v in No no off False 0 disabled; do check "cups: WebInterface $v" none "$(cups 'Listen localhost:631' "webinterface $v" | parse_cups)"; done
check "cups: only a socket" none "$(cups 'Listen /run/cups/cups.sock' | parse_cups)"
check "cups: Port" "http|*|8631|" "$(cups 'Listen localhost:631' 'Port 8631 # all' | parse_cups)"
check "cups: SSLPort and SSLListen" "https|*|443| https|10.0.0.5|443|" "$(cups 'SSLPort 443' | parse_cups) $(cups 'SSLListen 10.0.0.5:443' | parse_cups)"
check "cups: the one that others can reach" "http|10.0.0.5|631|" "$(cups 'Listen 127.0.0.1:631' 'Listen [::1]:631' 'Listen 10.0.0.5' 'Listen 10.0.0.6:631' | parse_cups)"
check "cups: IPv6" "http|[fd00::5]|631|" "$(cups 'Listen localhost:631' 'Listen [fd00::5]:631' | parse_cups)"
check "cups: rather one that isn't link-local" "http|[fd00::5]|631|" "$(cups 'Listen [::1]:631' 'Listen [fe80::5]:631' 'Listen [fd00::5]:631' | parse_cups)"
check "cups: rather one that isn't link-local, IPv4" "http|10.0.0.5|631| http|169.254.1.2|631|" \
  "$(cups 'Listen 169.254.1.2:631' 'Listen 10.0.0.5:631' | parse_cups) $(cups 'Listen localhost:631' 'Listen 169.254.1.2:631' | parse_cups)"
check "cups: link-local isn't only this machine" "http|[FE80::5]|631|" "$(cups 'Listen localhost:631' 'Listen [FE80::5]:631' | parse_cups)"
check "cups: a name may be reachable" "http|print.example.org|631|" "$(cups 'Listen localhost:631' 'Listen print.example.org:631' | parse_cups)"

# More than WEB_FILE_MAX bytes of comment.
big() { awk 'BEGIN { for (i = 0; i < 1200; i++) print "; 34567890123456789012345678901234567890123456789012345678" }'; }
for f in forgejo jellyfin syncthing cups; do
  check "$f: empty" unknown "$("parse_$f" < /dev/null)"
  check "$f: too large" unknown "$({ "$f" 'Listen localhost:631' "$(gui '' 127.0.0.1:1)"; big; } | "parse_$f")"
  check "$f: no text" unknown "$(head -c 70000 /dev/zero | "parse_$f" 2> /dev/null)"
done

# --- web_address --------------------------------------------------------------

full() { if read_address "$1"; then echo "$ADDRESS"; else echo no; fi; }
for a in 10.8.0.12 0.0.0.0 255.255.255.255; do check "one form: $a" "$a" "$(full "$a")"; done
check "one form: IPv4 in IPv6" 10.8.0.12 "$(full ::ffff:10.8.0.12)"
for a in fd00::5 FD00:0::0005 fd00:0:0:0:0:0:0:5; do check "one form: $a" fd00:0:0:0:0:0:0:5 "$(full "$a")"; done
check "one form: ::" 0:0:0:0:0:0:0:0 "$(full ::)"
check "one form: fd00::" fd00:0:0:0:0:0:0:0 "$(full fd00::)"
for a in '' : ::: 1::2::3 1:2:3:4:5:6:7 1:2:3:4:5:6:7:8:9 1:2:3:4:5:6:7:8:: 12345::1 g::1 :1::2 1::2: ::1.2.3.4 ::ffff:fd00::1 \
  999.999.999.999 256.1.1.1 1.2.3 1.2.3.4.5 01.2.3.4 1.2.3.4x abcd '1.2.3.4 '; do check "no address: '$a'" no "$(full "$a")"; done

# This machine's addresses. `mine` sets them, the first is the one that others use.
mine() { local a; WEB_OWN="$1" WEB_MINE=(); for a in "$@"; do read_address "$a" && WEB_MINE[$ADDRESS]=yes; done; }
addr() { web_address "$1" "$2" "$3" "$4"; }
mine 10.8.0.12 192.168.1.5 fd00::5
for h in '' '*' 0.0.0.0 :: '[::]' 0:0:0:0:0:0:0:0; do check "address: all ($h)" "http://10.8.0.12:3000|" "$(addr http "$h" 3000 '')"; done
for h in 127.0.0.1 127.1.2.3 localhost; do check "address: $h" "http://$h:80|local" "$(addr http "$h" 80 '')"; done
check "address: ::1" "https://[::1]:8443/x|local" "$(addr https '[::1]' 08443 /x)"
check "address: IPv6" "http://[fd00::5]:80|" "$(addr http fd00::5 80 '')"
check "address: IPv6, written otherwise" "http://[FD00:0::0005]:80|" "$(addr http '[FD00:0::0005]' 80 '')"
check "address: another one of this machine" "http://192.168.1.5:80|" "$(addr http ::ffff:192.168.1.5 80 '')"
for h in 10.8.0.1 192.0.2.7 fd00::6 '[2001:db8::1]' ::ffff:192.0.2.7 999.999.999.999 010.8.0.12; do check "address: not of this machine: $h" "|unknown" "$(addr http "$h" 80 '')"; done
for p in x '/a b' '/a|hand' '/a?b'; do check "address: path '$p'" "|unknown" "$(addr http 10.8.0.12 80 "$p")"; done
check "address: another scheme" "|unknown" "$(addr ftp 10.8.0.12 80 '')"
mine fd00::9; check "address: own is IPv6" "http://[fd00::9]:80|" "$(addr http '*' 80 '')"
mine fe80::5 fd00::9 fea::1 169.254.1.2 169.25.4.1
for h in fe80::5 '[FE80::5]' '*' 169.254.1.2 ::ffff:169.254.1.2; do check "address: link-local ($h)" "|unknown" "$(addr http "$h" 80 '')"; done
check "address: not every 169 is link-local" "http://169.25.4.1:80|" "$(addr http 169.25.4.1 80 '')"
check "address: not every fe is link-local" "http://[fea::1]:80|" "$(addr http fea::1 80 '')"
WEB_MINE=(); check "address: own addresses not known" "|unknown |unknown http://127.0.0.1:80|local http://[::1]:80|local" \
  "$(addr http '*' 80 '') $(addr http fd00::9 80 '') $(addr http 127.0.0.1 80 '') $(addr http ::1 80 '')"
mine 10.8.0.12; WEB_OWN=""; check "address: no way to the hub" "|unknown" "$(addr http '*' 80 '')"
for h in git.example.org eth0 1.2.3 'a b' '10.0.0.1/x' "fe80::1%eth0" 'x@10.0.0.1'; do check "address: no address: $h" "|unknown" "$(addr http "$h" 80 '')"; done
for p in '' 0 65536 99999999999 x '80 81' -1; do check "address: port '$p'" "|unknown" "$(addr http 10.8.0.12 "$p" '')"; done

# --- the machine's own list ---------------------------------------------------

list() { printf '%s\n' "$@" | parse_web_list; }
check "list: add, hide, comments" $'add|Photo box|https://photos.example.org/login\nhide|CUPS\nadd|Router|http://10.0.0.1' \
  "$(list '# all of them' '' 'Photo box = https://photos.example.org/login   # upstairs' $'CUPS=hide\r' '  Router  =  http://10.0.0.1')"
check "list: IPv6 and a port" "add|x|http://[fd00::1]:8080/" "$(list 'x = http://[fd00::1]:8080/')"
check "list: the same name twice" "bad|2|name is there already" "$(list 'A = hide' 'a = http://b' | tail -n 1)"
bad() { check "list: $1 ($2)" "bad|1|$1" "$(list "$2")"; }
bad "not NAME = ADDRESS or NAME = hide" "x http://a"
bad "no name" "= http://a"
bad "name with more than one space in a row" "Photo  box = http://a"
bad "name longer than 32 characters" "$(printf 'x%.0s' $(seq 33)) = http://a"
for n in 'a|b' é $'a\e[31m' $'a\tb'; do bad "name with a character other than plain letters, digits and signs" "$n = http://a"; done
for n in "http://ann:$SECRET@10.0.0.1/?a" ann@web https://photos.example.org; do bad "name that looks like an address" "$n = http://a"; done
for a in http://999.1.1.1 http://1.2.3 http://010.0.0.1 'http://[1::2::3]' 'http://[1:2]' 'http://[::12345]' 'http://[::1.2.3.4]'; do bad "no such host or port" "x = $a"; done
for a in 'http://[::]' 'http://[1:2:3:4:5:6:7:8]:80/x' http://10.0.0.1:1 http://1a.example.org; do check "list: $a" "add|x|$a" "$(list "x = $a")"; done
for a in ftp://a a:80 //a Hide ''; do bad "address doesn't start with http:// or https://" "x = $a"; done
bad "address with a user name or password" "x = http://ann:$SECRET@a"
for a in "http://a/?token=$SECRET" 'http://a#b'; do bad "address with a part after ? or #" "x = $a"; done
bad "address longer than 200 characters" "x = http://a/$(printf 'x%.0s' $(seq 200))"
for a in http://a:0 http://a:70000 http://a:x 'http://a b' http:// 'http://[zz]' http://-a $'http://a\e[31m'; do bad "no such host or port" "x = $a"; done
for a in http://a/b=c http://a/%41 'http://a/b c'; do bad "path with a character other than letters, digits and / . _ ~ -" "x = $a"; done
check "list: 20 at most" "20 bad|21|more than 20 addresses" "$(for i in $(seq 21); do echo "p$i = http://a"; done | parse_web_list | awk '/^add/ { n++; next } { print n, $0 }')"

# The client reads the same file (src/web.rs), so that both keep to one form.
lines=0
while read -r what kind text; do
  case "$what" in
    address) line="x = $text" ;;
    name) line="$text = http://a" ;;
    *) continue ;;
  esac
  lines=$((lines + 1))
  check "the same form as the client: $what $kind: $text" "$kind" "$(case "$(list "$line")" in add*) echo good ;; bad*) echo bad ;; esac)"
done < "$here/fixtures/web_pages.txt"
check "the same form as the client: all lines read" yes "$([ "$lines" -ge 70 ] && echo yes || echo "$lines")"

# --- the whole search, with stand-ins --------------------------------------------

stub() { make_tool "$B/$1" "$2"; }
# unit NAME ACCOUNT ARGUMENTS: a service that is installed.
unit() { printf 'Id=%s\nLoadState=loaded\nUser=%s\nGroup=\nExecStart={ path=/usr/bin/x ; argv[]=/usr/bin/x %s ; ignore_errors=no }\n\n' "$1" "$2" "$3" >> "$T/units"; }
no_units() { printf 'Id=x.service\nLoadState=not-found\nUser=\nGroup=\n\n' > "$T/units"; }
stub systemctl "cat '$T/units'"
# answers: the usual stand-ins for `ip` and `getent`. What the system knows of accounts is this
# machine's own list, and two accounts for services.
answers() {
  stub ip 'case "$*" in
    "-o addr") printf "%s\n" "1: lo    inet 127.0.0.1/8 scope host lo" "2: eth0    inet 192.168.1.5/24 brd 192.168.1.255 scope global eth0" \
      "3: wg0    inet 10.8.0.12/24 scope global wg0" "3: wg0    inet 10.8.0.1/24 scope global wg0" "3: wg0    inet6 fd00::5/64 scope global" ;;
    "-o route get 10.8.0.1") echo "10.8.0.1 dev wg0 src 10.8.0.12 uid 0 \    cache" ;;
    *) exit 2 ;;
  esac'
  # Found by name or number, as getent does; 2 when one isn't there.
  stub getent "nss='$T/nss' passwd='$passwd' groups='$T/groups'
$(cat <<'EOS'
case "$1 $2" in
  "passwd --") files=("$nss" "$passwd") ;;
  "group --") files=("$groups") ;;
  "ahosts hub.example.org") echo "10.8.0.1 STREAM x"; exit ;;
  *) exit 1 ;;
esac
shift 2; rc=0
for n in "$@"; do cat "${files[@]}" | awk -F: -v n="$n" '$1 == n || $3 == n { print; found = 1; exit } END { exit !found }' || rc=2; done
exit "$rc"
EOS
)"
}
passwd="$R/etc/passwd"
printf '%s\n' 'git:x:990:991::/:/bin/sh' 'jellyfin:x:992:992::/:/bin/sh' 'toor:x:0:995::/:/bin/sh' > "$T/nss"
printf '%s\n' 'web:x:993:' 'wheel:x:0:' > "$T/groups"
answers
stub systemd-cat "printf '%s\n' \"\$*\" >> '$T/journal'"
stub snap 'exit 1'
printf '%s\n' '/dev/sda1 / ext4 rw 0 0' > "$T/mounts"
WEB_MOUNTS="$T/mounts"
cat > "$passwd" <<'EOF'
root:x:0:0::/root:/bin/sh
cron:x:999:999::/home/ann:/bin/sh
ann:x:1000:1000::/home/ann:/bin/bash
bob:x:1001:1001::/home/bob:/bin/bash
nobody:x:65534:65534::/home/ann:/bin/sh
EOF
no_units
export PATH="$B:$PATH"
: > "$T/stderr"
# web HUB IPS: what a run reports.
web() { probe_web "${1-10.8.0.1}" "${2-10.8.0.12 192.168.1.5}" 2>> "$T/stderr"; }
# entry NAME: the address and the note of one.
entry() { web | awk -F= -v name="$1" '/_name=/ { on = ($2 == name) } on && !/_name=/ { print $2 }' | paste -sd ' '; }

if type -P syncthing > /dev/null; then echo "skipped: a machine without programs (syncthing is installed here)"
else check "nothing installed: no keys" "" "$(web)"
fi
unit forgejo.service git "web --config /etc/none.ini"; unit jellyfin.service jellyfin ""; unit cups.service "" "-l"
check "settings that aren't there" $'web_1_name=Forgejo\nweb_1_addr=\nweb_1_note=unknown' "$(web | head -n 3)"
sed -i 's|/etc/none.ini|/etc/forgejo/app.ini|' "$T/units"
forgejo 'HTTP_PORT = 3000' > "$R/etc/forgejo/app.ini"
jellyfin "${tls[@]}" '<BaseUrl>tv</BaseUrl>' > "$R/etc/jellyfin/network.xml"
cups 'Listen localhost:631' > "$R/etc/cups/cupsd.conf"
mkdir -p "$R/snap/open-webui"
# shellcheck disable=SC2016  # expanded by the stand-in
stub snap '[ "$*" = "get open-webui host port" ] && printf "Key   Value\nhost  0.0.0.0\nport  8080\n"'
stub syncthing ''
mkdir -p "$R/home/ann/.local/state/syncthing"
syncthing "$(gui 'enabled="true" tls="false"' 127.0.0.1:8384)" > "$R/home/ann/.local/state/syncthing/config.xml"
all=$(web)
check "all of them" 'web_1_name=Forgejo
web_1_addr=http://10.8.0.12:3000
web_2_name=Jellyfin
web_2_addr=https://10.8.0.12:8920/tv
web_3_name=CUPS
web_3_addr=http://localhost:631
web_3_note=local
web_4_name=Open WebUI
web_4_addr=http://10.8.0.12:8080
web_5_name=Syncthing (ann)
web_5_addr=http://127.0.0.1:8384
web_5_note=local' "$all"
check "the hub's address as a name" "$all" "$(web hub.example.org)"
sed -i 's/echo "10.8.0.1 STREAM x"/printf "%s\\n" "fe80::1%eth0 STREAM x" "169.254.1.2 STREAM" "10.8.0.1 STREAM" "192.0.2.1 STREAM"/' "$B/getent"
check "the hub's name: rather an address that isn't link-local" "web_1_addr=http://10.8.0.12:3000" "$(web hub.example.org | sed -n 2p)"
stub getent 'echo "fe80::1%eth0 STREAM x"'
check "the hub's name: only a link-local address" web_1_note=unknown "$(web hub.example.org | grep 1_note)"; answers
check "on the hub: its own address" "web_1_addr=http://10.8.0.1:3000" "$(web '' '10.8.0.1 192.168.1.5' | sed -n 2p)"
check "no way to the hub: unknown, and what is local stays" $'web_1_note=unknown\nweb_2_note=unknown\nweb_3_note=local\nweb_4_note=unknown\nweb_5_note=local' "$(web 10.99.0.1 | grep note)"
check "on the hub: rather an address that isn't link-local" "web_1_addr=http://10.8.0.1:3000 web_1_note=unknown" \
  "$(web '' '169.254.1.2 10.8.0.1' | sed -n 2p) $(web '' 169.254.1.2 | grep 1_note)"
check "on the hub without an address" web_1_note=unknown "$(web '' unknown | grep 1_note)"

# A service of root's own: only where nobody else can write.
check "cups: root's own" "http://localhost:631 local" "$(entry CUPS)"
chmod g+w "$R/etc/cups"; check "cups: a folder that others can write" " unknown" "$(entry CUPS)"; chmod g-w "$R/etc/cups"
chmod o+w "$R/etc/cups/cupsd.conf"; check "cups: a file that others can write" " unknown" "$(entry CUPS)"; chmod o-w "$R/etc/cups/cupsd.conf"

# An address that this machine doesn't have, in the settings of each program: unknown. One that it
# has, and one of its own that others can't reach, stay.
cp -r "$R/etc" "$T/etc.good"; cp -r "$R/home" "$T/home.good"; cp "$B/snap" "$T/snap.good"
# listen ADDRESS: all five programs do so there.
listen() {
  forgejo "HTTP_ADDR = $1" > "$R/etc/forgejo/app.ini"
  jellyfin "$(at "$1")" > "$R/etc/jellyfin/network.xml"
  cups "Listen $([[ $1 != *:* ]] && echo "$1" || echo "[$1]"):631" > "$R/etc/cups/cupsd.conf"
  stub snap "printf 'Key   Value\nhost  $1\nport  8080\n'"
  syncthing "$(gui 'enabled="true"' "$([[ $1 != *:* ]] && echo "$1" || echo "[$1]"):8384")" > "$R/home/ann/.local/state/syncthing/config.xml"
}
values() { web | awk -F= '/_addr=/ { print $2 } /_note=/ { print $2 }' | paste -sd ' '; }
for a in 192.0.2.7 2001:db8::7 10.8.0.13 999.999.999.999; do
  listen "$a"; check "all five: $a isn't this machine's" " unknown  unknown  unknown  unknown  unknown" "$(values)"
done
listen 192.168.1.5; check "all five: an own address" \
  "http://192.168.1.5:3000 http://192.168.1.5:8096 http://192.168.1.5:631 http://192.168.1.5:8080 http://192.168.1.5:8384" "$(values)"
stub ip 'case "$*" in "-o route get 10.8.0.1") echo "10.8.0.1 dev wg0 src 10.8.0.12" ;; *) exit 1 ;; esac'
check "all five: own addresses can't be read" " unknown  unknown  unknown  unknown  unknown" "$(values)"
listen 127.0.0.1; check "all five: loopback needs no list" "$(for p in 3000 8096 631 8080 8384; do echo "http://127.0.0.1:$p local"; done | paste -sd ' ')" "$(values)"
listen 0.0.0.0; check "all five: all addresses, and none can be read" " unknown  unknown  unknown  unknown  unknown" "$(values)"
answers
stub snap 'printf "Key   Value\nhost  0.0.0.0\nport  8080|/|hand\n"'; check "open webui: a port with more behind it" " unknown" "$(entry 'Open WebUI')"
stub snap 'printf "Key   Value\nhost  0.0.0.0\nport  70000\n"'; check "open webui: no such port" " unknown" "$(entry 'Open WebUI')"
check "only the notes that there are" "web_1_note=unknown web_2_note=local web_3_note=unknown" \
  "$(printf '%s\n' 'is|a|http://a|odd' 'is|b|http://b|local' 'is|c|http://c d|local' | web_table | grep note | paste -sd ' ')"
away "$R/etc"; cp -r "$T/etc.good" "$R/etc"; away "$R/home"; cp -r "$T/home.good" "$R/home"; cp "$T/snap.good" "$B/snap"

# The files themselves: a link, a fifo, a folder, no right to read, too large, an unknown account.
ini="$R/etc/forgejo/app.ini"; cp "$ini" "$T/app.ini"
away "$ini"; ln -s "$T/app.ini" "$ini"; check "forgejo: a link" " unknown" "$(entry Forgejo)"
away "$ini"; mkfifo "$ini"; uptime_now; from=$NOW; check "forgejo: a fifo" " unknown" "$(entry Forgejo)"
uptime_now; check "forgejo: a fifo isn't waited for" yes "$([ $((NOW - from)) -lt 5 ] && echo yes || echo no)"
away "$ini"; mkdir "$ini"; check "forgejo: a folder" " unknown" "$(entry Forgejo)"
away "$ini"; cp "$T/app.ini" "$ini"; chmod 000 "$ini"; check "forgejo: not readable" " unknown" "$(entry Forgejo)"; chmod 644 "$ini"
{ cat "$T/app.ini"; big; } > "$ini"; check "forgejo: too large" " unknown" "$(entry Forgejo)"; cp "$T/app.ini" "$ini"
sed -i 's/^User=git/User=stranger/' "$T/units"; check "forgejo: an account that isn't there" " unknown" "$(entry Forgejo)"; sed -i 's/^User=stranger/User=git/' "$T/units"
sed "s/3000/3999/" "$ini" > "$R/etc/forgejo/other.ini"; cp "$T/units" "$T/units.good"
for how in "web --config=/etc/forgejo/other.ini" "web -c /etc/forgejo/other.ini" "--config /etc/forgejo/other.ini web"; do
  sed "s|web --config /etc/forgejo/app.ini|$how|" "$T/units.good" > "$T/units"
  check "forgejo: $how" http://10.8.0.12:3999 "$(entry Forgejo)"
done
sed "s|--config /etc|--config etc|" "$T/units.good" > "$T/units"; check "forgejo: a path that isn't whole" " unknown" "$(entry Forgejo)"
sed "s|web --config /etc/forgejo/app.ini|web|" "$T/units.good" > "$T/units"; check "forgejo: no --config" http://10.8.0.12:3000 "$(entry Forgejo)"
cp "$T/units.good" "$T/units"

# As root: with the account's rights, never root's. The stand-in only notes how it is called.
# shellcheck disable=SC2016  # expanded by the stand-in
stub setpriv 'printf "%s\n" "$(tr "\n" " " <<<"$*")" >> '"'$T/setpriv'"'; while [ "$1" != -- ]; do shift; done; shift; exec "$@"'
# `id` doesn't answer, so the files are a stranger's to `trusted`, and not root's.
stub id 'exit 1'
as_root() {
  : > "$T/setpriv"
  # shellcheck disable=SC2329  # called by the collector's functions
  ( is_root() { true; }; uptime_now; WEB_END=$((NOW + 10)); web_addresses 10.8.0.1 x; web_services; web_homes ) 2>> "$T/stderr" | tee -a "$T/as_root"
}
# rights PATTERN: the first two words of the calls that match.
rights() { awk -v p="$1" '$0 ~ p { print $1, $2 }' "$T/setpriv" | paste -sd ' '; }
sed -i 's/^User=jellyfin/User=stranger/' "$T/units"
out=$(as_root)
check "as root: forgejo with its account's rights, by number" 1 "$(grep -c '^--reuid=+990 --regid=+991 --clear-groups --inh-caps=-all --no-new-privs -- dd ' "$T/setpriv")"
check "as root: a home with its owner's rights, by number" "--reuid=+1000 --regid=+1000 --reuid=+1001 --regid=+1001" "$(rights ' -- sh -c ')"
check "as root: every reader leaves root's groups" "" "$(grep -v -- ' --clear-groups --inh-caps=-all --no-new-privs -- ' "$T/setpriv")"
check "as root: an unknown account is no reason to read as root" "is|Jellyfin||unknown" "$(grep '^is|Jellyfin' <<<"$out")"
check "as root: a service of root's own, a file of another" "is|CUPS||unknown" "$(grep '^is|CUPS' <<<"$out")"
cp "$T/units.good" "$T/units"
for who in root toor 0; do
  sed "s/^User=git/User=$who/" "$T/units.good" > "$T/units"
  check "as root: a unit that names $who" "is|Forgejo||unknown, " "$(as_root | grep '^is|Forgejo'), $(rights app.ini)"
done
sed 's/^User=git/User=990/' "$T/units.good" > "$T/units"; as_root > /dev/null; check "as root: an account by its number" "--reuid=+990 --regid=+991" "$(rights app.ini)"
awk '/^User=/ { git = /git/ } /^Group=/ && git { $0 = "Group=web" } { print }' "$T/units.good" > "$T/units"
as_root > /dev/null; check "as root: the unit's group" "--reuid=+990 --regid=+993" "$(rights app.ini)"
for g in wheel nogroup; do
  sed "s/^Group=web/Group=$g/" "$T/units" > "$T/units.group"; cp "$T/units" "$T/units.web"; cp "$T/units.group" "$T/units"
  check "as root: group $g" "is|Forgejo||unknown, " "$(as_root | grep '^is|Forgejo'), $(rights app.ini)"; cp "$T/units.web" "$T/units"
done
cp "$T/units.good" "$T/units"
away "$B/id"; hash -r

# Syncthing: whose settings, and which.
# cfg ACCOUNT FOLDER ADDRESS
cfg() { mkdir -p "$R/home/$1/$2/syncthing"; syncthing "$(gui 'enabled="true"' "$3")" > "$R/home/$1/$2/syncthing/config.xml"; }
cfg ann .config 127.0.0.1:1111
check "syncthing: ~/.config comes first" "http://127.0.0.1:1111 local" "$(entry 'Syncthing (ann)')"
cfg bob .local/state :2222
check "syncthing: an entry at the machine's own address shows whose it is" 1 "$(web | grep -B 1 -F 'http://10.8.0.12:2222' | grep -cF 'name=Syncthing (bob)')"
check "syncthing: two accounts" "http://127.0.0.1:1111 local, http://10.8.0.12:2222" "$(entry 'Syncthing (ann)'), $(entry 'Syncthing (bob)')"
for part in .local .local/state .local/state/syncthing .local/state/syncthing/config.xml; do
  mv "$R/home/bob/$part" "$R/home/bob/real"; ln -s "$R/home/bob/real" "$R/home/bob/$part"
  check "syncthing: never through a link ($part)" " unknown" "$(entry 'Syncthing (bob)')"
  away "$R/home/bob/$part"; mv "$R/home/bob/real" "$R/home/bob/$part"
done
away "$R/home/bob/.local/state/syncthing/config.xml"; mkfifo "$R/home/bob/.local/state/syncthing/config.xml"
check "syncthing: a fifo" " unknown" "$(entry 'Syncthing (bob)')"
away "$R/home/bob/.local"
syncthing "$(gui 'enabled="false"' 127.0.0.1:1)" > "$R/home/ann/.config/syncthing/config.xml"
check "syncthing: switched off" "" "$(web | grep Syncthing)"
cfg ann .config 127.0.0.1:1111
cp "$passwd" "$T/passwd.few"
for i in $(seq 30); do echo "user$i:x:$((2000 + i)):1::/home/user$i:/bin/sh"; cfg "user$i" .config ":$i"; done >> "$passwd"
check "20 entries at most" "20 web_20_name" "$(web | grep _name= | awk -F= '{ last = $1 } END { print NR, last }')"
: > "$T/setpriv"; stub id 'exit 1'; as_root > /dev/null; away "$B/id"; hash -r
check "20 accounts with an entry are the last looked at" 21 "$(grep -c -- ' -- sh -c ' "$T/setpriv")"
cp "$T/passwd.few" "$passwd"

# Whose name: the first line for it in this machine's list, and only when the system has the same number.
names() { web | sed -n 's/^web_[0-9]*_name=\(Syncthing.*\)/\1/p' | paste -sd ' '; }
cfg eve .config 127.0.0.1:6666; cfg cyd .config 127.0.0.1:3333
echo 'ann:x:1005:1005::/home/eve:/bin/sh' >> "$passwd"
check "a doubled name: only the first counts" "Syncthing (ann), " "$(names), $(web | grep 6666)"
cp "$T/passwd.few" "$passwd"; echo 'cyd:x:1006:1006::/home/cyd:/bin/sh' >> "$passwd"; cp "$T/nss" "$T/nss.good"
check "another account" "Syncthing (ann) Syncthing (cyd)" "$(names)"
echo 'zero:x:1008:0::/home/cyd:/bin/sh' >> "$passwd"
check "an account in root's group isn't listed" "Syncthing (ann) Syncthing (cyd)" "$(names)"
stub id 'exit 1'; as_root > /dev/null; check "as root: and isn't read" "" "$(rights /home/zero; rights +1008)"; away "$B/id"; hash -r
echo 'cyd:x:1007:1007::/home/cyd:/bin/sh' >> "$T/nss"; check "the system has another number for the name" "Syncthing (ann)" "$(names)"
cp "$T/nss.good" "$T/nss"
stub getent 'sleep 60'; check "the system doesn't say" " unknown,  unknown" "$(entry 'Syncthing (ann)'), $(entry 'Syncthing (cyd)')"; answers
{ cat "$T/passwd.few"; echo 'a.very.long.account.name1:x:1011:1::/home/cyd:/bin/sh'; echo 'a.very.long.account.name2:x:1012:1::/home/cyd:/bin/sh'
  echo 'Ann:x:1013:1::/home/cyd:/bin/sh'; echo 'a|b (x):x:1014:1::/home/cyd:/bin/sh'; } > "$passwd"
check "long, odd and alike names stay apart" "Syncthing (ann) Syncthing (a.very.long.ac~1011) Syncthing (a.very.long.ac~1012) Syncthing (Ann~1013) Syncthing (a?b??x?~1014)" "$(names)"
check "and are short enough" "" "$(web | sed -n 's/^web_[0-9]*_name=//p' | grep -E '.{33}')"

# Homes on a network or automount file system. A link where such a place is mounted shows whether
# it was touched: it leads to a home that would be found.
echo 'cyd:x:1006:1006::/home/cyd:/bin/sh' > "$passwd"
for type in nfs nfs4 cifs smb3 autofs fuse.sshfs ceph 9p; do
  { cat "$T/mounts"; echo "x /home $type rw 0 0"; } > "$T/mounts.far"; WEB_MOUNTS="$T/mounts.far"
  check "a home on $type" "" "$(names)"
done
{ cat "$T/mounts"; echo 'x /home autofs rw 0 0'; echo '/dev/sdb1 /home ext4 rw 0 0'; } > "$T/mounts.far"; check "a local disk on top" "Syncthing (cyd)" "$(names)"
mkdir -p "$R/net dir"; ln -s ../home/cyd "$R/net dir/cyd"; ln -s "../net dir/cyd" "$R/home/dee"; ln -s /home "$R/people"; ln -s loop "$R/loop"
{ cat "$T/mounts"; printf '%s\n' 'x /net\040dir/cyd nfs4 rw 0 0'; } > "$T/mounts.far"
far() { if far_away "$1"; then echo far; else echo near; fi; }
web_mounts
check "far away: the folder itself, never touched" far "$(far "/net dir/cyd")"
check "far away: through a link" far "$(far /home/dee)"
check "far away: a link with .." far "$(far '/people/../net dir/cyd/x')"
check "near: a link to a folder here" near "$(far /people/cyd)"
check "near: beside it" near "$(far '/net dir')"
check "far away: a link in circles" far "$(far /loop/x)"
WEB_MOUNTS="$T/none"; check "no list of mounts: unknown" " unknown" "$(entry Syncthing)"; WEB_MOUNTS="$T/mounts"
cp "$T/passwd.few" "$passwd"
away "$B/syncthing"; hash -r
: > "$T/setpriv"; if type -P syncthing > /dev/null; then echo "skipped: without Syncthing"
else as_root > /dev/null; check "without Syncthing no home is looked at" "" "$(rights ' -- sh -c ')"; fi
stub syncthing ''

# Open WebUI.
# shellcheck disable=SC2016  # expanded by the stand-in
stub snap '[ "$*" = "get open-webui port" ] && echo 8081'
check "open webui: the default host" "http://127.0.0.1:8081 local" "$(entry 'Open WebUI')"
stub snap 'echo "error: no" >&2; exit 1'; check "open webui: no answer" " unknown" "$(entry 'Open WebUI')"
away "$R/snap"; unit open-webui.service webui serve; check "open webui: installed some other way" " unknown" "$(entry 'Open WebUI')"

# The own list on top of what was found.
own() { printf '%s\n' "$@" > "$STIX_WEB_LIST"; }
own 'forgejo = https://git.example.org' 'CUPS = hide' 'Open WebUI = hide' 'Stage = http://10.0.0.7:8000' 'Stage admin = http://10.0.0.7:8001/admin' 'Switch = http://10.0.0.2'
check "own list" 'web_1_name=Forgejo
web_1_addr=https://git.example.org
web_1_note=hand
web_2_name=Jellyfin
web_2_addr=https://10.8.0.12:8920/tv
web_3_name=Syncthing (ann)
web_3_addr=http://127.0.0.1:1111
web_3_note=local
web_4_name=Stage
web_4_addr=http://10.0.0.7:8000
web_4_note=hand
web_5_name=Stage admin
web_5_addr=http://10.0.0.7:8001/admin
web_5_note=hand
web_6_name=Switch
web_6_addr=http://10.0.0.2
web_6_note=hand' "$(web)"
check "a good list is nothing for the journal" no "$([ -e "$T/journal" ] && echo yes || echo no)"
for i in $(seq 20); do echo "p$i = http://10.0.0.$i"; done > "$STIX_WEB_LIST"
check "20 by hand leave no room" "20 0" "$(web | awk '/_name=/ { n++ } /=Forgejo/ { f++ } END { print n, f + 0 }')"

# What is wrong in it: once in the journal for each change, with the line's number, never its text.
faults() { bash "$script" --check-web-list 2>&1; }
own 'Good = http://10.0.0.7' "Bad = http://ann:$SECRET@10.0.0.7" 'Forgejo'
check "bad lines are skipped" "Good, " "$(web | grep -o 'Good'), $(web | grep Bad)"
check "told once" "-t stix -p warning printf %s\\n $STIX_WEB_LIST: line 2: address with a user name or password; line 3: not NAME = ADDRESS or NAME = hide" "$(cat "$T/journal")"
check "for stix setup" $'line 2: address with a user name or password\nline 3: not NAME = ADDRESS or NAME = hide' "$(faults)"
own "Bad = http://ann:$SECRET@10.0.0.7"; web > /dev/null; web > /dev/null
check "told again after a change" 2 "$(wc -l < "$T/journal")"
own 'Good = http://10.0.0.7'; chmod g+w "$STIX_WEB_LIST"
check "a list that others can write is ignored" "" "$(web | grep Good)"
check "and that is told" "$STIX_WEB_LIST: $(faults)" "$(tail -n 1 "$T/journal" | sed 's/.*%s\\n //')"
check "with the reason" yes "$(case "$(faults)" in "ignored: "*writ*) echo yes ;; *) faults ;; esac)"
chmod g-w "$STIX_WEB_LIST"; check "a change of the rights counts" "http://10.0.0.7 hand" "$(entry Good)"
chmod g+w "$R/etc/stix"; check "a folder that others can write" ", ignored: in a folder that others than root can change; entries that it hides may show" "$(web | grep Good), $(faults)"; chmod g-w "$R/etc/stix"
cp "$STIX_WEB_LIST" "$T/list"; away "$STIX_WEB_LIST"; ln -s "$T/list" "$STIX_WEB_LIST"; check "a link is ignored" "" "$(web | grep Good)"
away "$STIX_WEB_LIST"; mkfifo "$STIX_WEB_LIST"; check "a fifo is ignored" "" "$(web | grep Good)"
away "$STIX_WEB_LIST"; { echo 'Good = http://10.0.0.7'; big; } > "$STIX_WEB_LIST"; check "one that is too large" "ignored: larger than 65536 bytes; entries that it hides may show" "$(faults)"
# 64 KB of names and addresses go through pipes, not through a file in the temp folder.
away "$STIX_WEB_LIST"; { echo 'Good = http://10.0.0.7'; yes 'Bad' | head -c 65000; echo; } > "$STIX_WEB_LIST"
from() { readlink /proc/self/fd/0 | sed 's/:.*//'; cat > /dev/null; }
# shellcheck disable=SC2329  # called by the collector's functions
check "a long list is read through a pipe" pipe "$(uptime_now; WEB_END=$((NOW + 5)); parse_web_list() { from; }; web_list)"
# shellcheck disable=SC2030,SC2329  # called by the collector's functions
check "a long list is told through a pipe" pipe "$(uptime_now; WEB_END=$((NOW + 5)); web_list_faults() { from >&2; }; note_web_list "$(web_list)" 2>&1)"
check "a long list: the good line counts" "http://10.0.0.7 hand" "$(entry Good)"
away "$STIX_WEB_LIST"; web > /dev/null
check "no list, no state" no "$([ -e "$S/web_list" ] && echo yes || echo no)"
own Bad; chmod 500 "$S"; lines=$(wc -l < "$T/journal"); web > /dev/null
check "nothing is told where that can't be noted" "$lines" "$(wc -l < "$T/journal")"
chmod 700 "$S"; away "$STIX_WEB_LIST"

# Time: each step has its limit, and all of it has one; what is known stays, the rest is unknown,
# and it is no CHECK.
HUNG_FILE="$T/hung"; : > "$HUNG_FILE"
own 'Good = http://10.0.0.7'
{ cat "$T/passwd.few"; echo 'cyd:x:1006:1006::/home/cyd:/bin/sh'; } > "$passwd"
cfg bob .config 127.0.0.1:2222
# A reader that is stopped. $1 is a pattern for its folder or arguments.
# shellcheck disable=SC2016  # expanded by the stand-in
stopped() { stub dd 'case "$PWD $*" in '"$1"') kill -STOP $$ ;; esac; exec /usr/bin/dd "$@"'; }
# shellcheck disable=SC2009  # to count, and by a whole path
left_over() { ps -eo args > "$T/running"; grep -cF "$B/" "$T/running"; }
# timed MOST [HUB]: a whole search into $W/out, with a trace of its steps. TIMED is "yes", or what was
# wrong: a step that began after the deadline or got more time than was left, or a search that took
# more than MOST seconds. The seconds in which the machine itself stood still don't count: `beat`,
# beside the search, starts a program and writes a small file ten times a second, and what one round
# takes over that is such time. When something is wrong, all of it is printed.
# All times are since boot: nothing here goes by a clock that can be set.
W="$T"
now() { local up; read -r up _ < /proc/uptime; printf -v "$1" %s "$((10#${up/./} * 10))"; }
beat() {
  local a b lost=0
  while [ ! -e "$W/beat.stop" ]; do
    now a
    sleep 0.1; echo "$a" > "$W/beat.new"; mv -f "$W/beat.new" "$W/beat.last"
    now b
    [ $((b - a)) -lt 300 ] || { lost=$((lost + b - a - 100)); echo "$a $b" >> "$W/beat.lost"; }
  done
  echo "$lost" > "$W/beat.sum"
}
# What the machine says of itself.
standing() {
  echo "$1: wall clock $EPOCHREALTIME, up $(cut -d ' ' -f 1 /proc/uptime) s," \
    "$(awk -v hz="$(getconf CLK_TCK)" '$1 == "cpu" { printf "I/O wait %.2f s, steal %.2f s (all processors)", $6 / hz, $9 / hz }' /proc/stat)"
}
# STALLED: a folder with stand-ins for this search only. CLOCK: so many seconds the clock is set on
# after its first steps, as bash sees it.
STALLED="" CLOCK=""
# shellcheck disable=SC2030,SC2031,SC2034,SC2329  # the collector's own, with a trace around them
traced() (
  eval "plain_$(declare -f web_run)"; eval "plain_$(declare -f guarded)"; eval "plain_$(declare -f web_services)"
  web_run() { local asked="$2" came; uptime_now; came="$NOW"; plain_web_run "$@"; }
  guarded() {
    local from to rc=0
    now from; plain_guarded "$@" || rc=$?; now to
    echo "$from $to $came $WEB_END $asked $3 $rc ${OUTCOME:-ended} $2" >> "$W/steps"
    return "$rc"
  }
  web_services() { SECONDS=$((SECONDS + ${CLOCK:-0})); plain_web_services; }
  PATH="${STALLED:+$STALLED:}$PATH"
  web "$@"
)
timed() {
  local most="$1" from to lost beater before
  shift
  : > "$W/steps"; : > "$W/beat.lost"
  [ ! -e "$W/beat.stop" ] || away "$W/beat.stop"
  before=$(standing before)
  beat & beater=$!
  now from; traced "$@" > "$W/out"; now to
  : > "$W/beat.stop"; wait "$beater"
  lost=$(< "$W/beat.sum")
  TIMED=$(awk -v took=$((to - from)) -v lost="$lost" -v most="$most" '
    $3 >= $4 { print "a step began after the deadline: " $9; bad = 1 }
    $6 > $5 || $3 + $6 > $4 { print "a step got too much time: " $9; bad = 1 }
    END {
      if (took - lost > most * 1000) { printf "%.1f s, %.1f of them the machine\n", took / 1000, lost / 1000; bad = 1 }
      if (!bad) print "yes"
    }' "$W/steps")
  [ "$TIMED" != yes ] || return 0
  echo "the search took $((to - from)) ms; the machine stood still for $lost ms of that. Its steps:"
  sort -n "$W/steps" | awk -v from="$from" '{
    printf "  at %6.2f s, limit %s s, took %5.2f s, %s, exit %s:", ($1 - from) / 1000, $6, ($2 - $1) / 1000, $8, $7
    for (i = 9; i <= NF; i++) printf " %s", $i
    print "" }'
  awk -v from="$from" '{ printf "  the machine: a round begun at %.2f s took %.2f s\n", ($1 - from) / 1000, ($2 - $1) / 1000 }' "$W/beat.lost"
  printf '  %s\n' "$before" "$(standing after)"
}
stopped '*/home/bob\ *'
took=()
for i in 1 2 3; do
  uptime_now; from=$NOW
  check "a stopped reader, run $i: only that one is unknown" "http://127.0.0.1:1111 local |  unknown | http://127.0.0.1:3333 local | http://10.0.0.7 hand" \
    "$(web > "$T/out"; for n in ann bob cyd; do awk -F= -v name="Syncthing ($n)" '/_name=/ { on = ($2 == name) } on && !/_name=/ { print $2 }' "$T/out" | paste -sd ' '; done | paste -sd '|' | sed 's/|/ | /g') | $(sed -n '/=Good/,$p' "$T/out" | sed '1d; s/.*=//' | paste -sd ' ')"
  uptime_now; took+=("$((NOW - from))")
done
# About 1.7 of its own seconds each. The first run may meet a busy machine, not all of them.
check "a stopped reader: only its own limit" yes "$(printf '%s\n' "${took[@]}" | sort -n | awk 'NR == 1 { print $1 <= 4 ? "yes" : $1 }')"
[ "$(printf '%s\n' "${took[@]}" | sort -n | tail -n 1)" -le 6 ] || echo "note: slow runs, in seconds: ${took[*]}"
check "a stopped reader: none is left" 0 "$(left_over)"
stopped '*'; timed 13
check "all readers stopped: within the limit" yes "$TIMED"
check "all readers stopped: none is left" 0 "$(left_over)"
check "all readers stopped: all are unknown" "Forgejo Jellyfin CUPS" "$(awk -F= '/_name=/ { n = $2 } /note=unknown/ { print n }' "$T/out" | head -n 3 | paste -sd ' ')"
# The time runs out with the third reader: what was read before it stays.
cp "$passwd" "$T/passwd.slow"
for i in 1 2 3; do echo "user$i:x:$((2000 + i)):1::/home/user$i:/bin/sh"; done >> "$passwd"
stopped '*/home/user*'
# shellcheck disable=SC2030  # only here
( WEB_SECONDS=3; web ) > "$T/out"
check "no time for all accounts: those that were read stay" "Syncthing (ann) local Syncthing (bob) local Syncthing (cyd) local" "$(awk -F= '/_name/ || /_note/ { print $2 }' "$T/out" | grep -A 1 -E '^Syncthing .(ann|bob|cyd)' | grep -v '^--' | paste -sd ' ')"
check "no time for all accounts: and one line says so" 1 "$(grep -c '^web_[0-9]*_name=Syncthing$' "$T/out")"
cp "$T/passwd.slow" "$passwd"
stopped '*/etc/*'
# shellcheck disable=SC2030  # only here
( WEB_SECONDS=5; web ) > "$T/out"; check "slow services: Syncthing has its turn" "http://127.0.0.1:1111 local" "$(sed -n '/=Syncthing (ann)/,+2p' "$T/out" | sed '1d; s/.*=//' | paste -sd ' ')"
stopped '-'; own 'Good = http://10.0.0.7' 'Bad'; web > /dev/null; before=$(wc -l < "$T/journal")
stopped '*web_addresses*'; web > /dev/null; web > /dev/null
check "a list that can't be read: told when it begins, though it didn't change" "1 could not be read" \
  "$(($(wc -l < "$T/journal") - before)) $(tail -n 1 "$T/journal" | grep -o 'could not be read')"
stopped '-'; web > /dev/null
check "read again without a change: nothing new to tell" 1 "$(($(wc -l < "$T/journal") - before))"
stopped '*web_addresses*'; web > /dev/null
check "and told when it begins once more" 2 "$(($(wc -l < "$T/journal") - before))"
own 'Good = http://10.0.0.7' 'Bad' 'Worse'; web > /dev/null
stopped '-'; web > /dev/null
check "a change while it couldn't be read is told once it can" "3 line 3" "$(($(wc -l < "$T/journal") - before)) $(tail -n 1 "$T/journal" | grep -o 'line 3')"
own 'Good = http://10.0.0.7'
stopped '*web_addresses*'; check "the own list can't be read: the rest goes on" "ignored: could not be read; entries that it hides may show, , http://127.0.0.1:1111 local" "$(faults), $(web | grep Good), $(entry 'Syncthing (ann)')"

# What a reader gets from the run: nothing to read, one pipe to write to.
stub dd 'ls -l "/proc/$$/fd" > "'"$T/fds"'"; exec /usr/bin/dd "$@"'
{ web > /dev/null; } 3> "$T/three" 9> "$T/nine" 12> "$T/twelve"
check "a reader's open files" "0 /dev/null 1 pipe 2 /dev/null" "$(awk '$(NF - 1) == "->" && $(NF - 2) != 255 { sub(/:.*/, "", $NF); print $(NF - 2), $NF }' "$T/fds" | paste -sd ' ')"
away "$B/dd"; hash -r
# And the search itself, which can outlive a run that is killed: what bash keeps open for the run too.
# shellcheck disable=SC2329  # called by the collector's functions
( web_search() { ls -l "/proc/$BASHPID/fd" > "$T/fds"; }; { web > /dev/null; } 2> "$T/two" 3> "$T/three" 9> "$T/nine" 12> "$T/twelve" )
check "the search's open files" "0 1 2" "$(awk '$(NF - 1) == "->" && $(NF - 2) != 255 && $NF !~ /\/fd$/ { print $(NF - 2) }' "$T/fds" | paste -sd ' ')"

stub systemctl 'sleep 60'
mkdir -p "$R/etc/systemd/system" "$R/usr/lib/systemd/system"
touch "$R/usr/lib/systemd/system/forgejo.service" "$R/usr/lib/systemd/system/cups.service" "$R/etc/systemd/system/open-webui.service"
ln -s /dev/null "$R/etc/systemd/system/cups.service"
timed 6
check "a hung service search: what is installed is unknown, the rest goes on" \
  "Forgejo unknown Open WebUI unknown Syncthing (ann) local Syncthing (bob) local Syncthing (cyd) local Good hand" "$(awk -F= '/_name/ || /_note/ { print $2 }' "$T/out" | paste -sd ' ')"
check "a hung service search: not longer than its limit" yes "$TIMED"
stub ip 'sleep 60'; stub getent 'sleep 60'; timed 13 hub.example.org
check "everything hangs: the own list stays" "Forgejo unknown Open WebUI unknown Syncthing (ann) unknown" "$(awk -F= '/_name/ || /_note/ { print $2 }' "$T/out" | head -n 6 | paste -sd ' ')"
check "everything hangs: by hand" hand "$(tail -n 1 "$T/out" | sed 's/.*=//')"
check "everything hangs: within the limit" yes "$TIMED"
# What the search starts beside its tools has no limit of its own: the one around all of it holds then.
# Each of them stalled in turn, all at the same time.
answers; stub systemctl "cat '$T/units'"
for name in forgejo jellyfin cups; do touch "$R/usr/lib/systemd/system/$name.service"; done
away "$R/etc/systemd/system/cups.service"; hash -r
stall() (
  W="$T/stall.$1"; STALLED="$B/stalled.$1"; STATE_DIR="$W/state" WEB_SECONDS=4 WEB_HOMES_SECONDS=1 WEB_ENDING_SECONDS=2
  mkdir -p "$STATE_DIR" "$STALLED"
  # shellcheck disable=SC2016  # expanded by the stand-in
  make_tool "$STALLED/$1" 'trap "" HUP TERM; : > "'"$W/ran"'"; while :; do sleep 1; done'
  # Two seconds more to end it, and to clear up.
  timed 8.5 > "$W/told"; echo "$TIMED" >> "$W/told"
  { [ -e "$W/ran" ] && echo ran; find "$STATE_DIR" -name 'out.*' | sed 's/.*/left: &/'; } > "$W/after"
)
# One home is behind a link.
ln -s home "$R/homes"; cp "$passwd" "$T/passwd.few"; sed -i 's|:/home/ann:|:/homes/ann:|' "$passwd"
helpers=(awk tr stat id readlink mktemp mv dd setsid)
pids=(); for name in "${helpers[@]}"; do stall "$name" & pids+=("$!"); done; wait "${pids[@]}"
check "a stalled helper: nothing is left running" 0 "$(left_over)"
for name in "${helpers[@]}"; do
  check "a stalled $name: the search ends in time" yes "$(cat "$T/stall.$name/told")"
  check "a stalled $name: it was in use, and no file is left half-written" ran "$(cat "$T/stall.$name/after")"
  check "a stalled $name: every program is still listed" "Forgejo Jellyfin CUPS Open Syncthing" \
    "$(sed -n 's/^web_[0-9]*_name=\([A-Za-z]*\).*/\1/p' "$T/stall.$name/out" | grep -v Good | uniq | paste -sd ' ')"
done
check "a stalled mv: what was found before it stays" "http://10.0.0.7 hand" "$(sed -n '/=Good/,$p' "$T/stall.mv/out" | sed '1d; s/.*=//' | paste -sd ' ')"
cp "$T/passwd.few" "$passwd"
# A tool that still runs when the search is ended goes with it.
stub systemctl 'trap "" HUP TERM; echo > "'"$T/ran"'"; while :; do sleep 1; done'
# On a machine that is so busy that it hadn't begun by then, once more.
for _ in 1 2 3 4 5; do ( WEB_SECONDS=4 WEB_HOMES_SECONDS=1 WEB_ENDING_SECONDS=-2; web ) > "$T/out"; [ ! -e "$T/ran" ] || break; done
check "ended while a tool runs: the tool ran, and is gone" "yes 0" "$([ -e "$T/ran" ] && echo yes || echo no) $(left_over)"
stub systemctl "cat '$T/units'"

# The clock is set while the search runs.
web > "$T/calm"; CLOCK=3600; timed 13
check "the clock is set forward: the search isn't cut short" "yes $(cat "$T/calm")" "$TIMED $(cat "$T/out")"
stopped '*'; CLOCK=-3600; timed 13; CLOCK=""
check "the clock is set back: the search ends in time" yes "$TIMED"

# A line that comes in two parts, with more than a second between them, as `read` sees it when the clock
# is set forward in the middle of one. The first line of all comes late too.
# shellcheck disable=SC2329  # called by the collector's functions
( let_go() { sleep 1.5; }
  web_search() { printf 'is|Forgejo|http://10.0.'; sleep 2.5; printf '0.5:3000|\nis|CU'; sleep 1.5; printf 'PS||unknown\nend|homes\n'; }
  web ) > "$T/out"
check "a line in two parts is one line" "Forgejo http://10.0.0.5:3000 CUPS  unknown" "$(sed 's/.*=//' "$T/out" | paste -sd ' ')"

# The time since boot reads oddly, or stands still: a limit all the same, and nothing on stderr.
uptime_reads() { ( UPTIME="$T/up"; printf '%s' "$1" > "$UPTIME"; uptime_now; [ "$NOW" -eq "$2" ] && echo yes || echo "$NOW" ) 2>&1; }
# Readings that are alike because they are close are not one that stands still, however the clock is set.
# shellcheck disable=SC2030,SC2031  # only here
jumps=$(uptime_now; first=$NOW; for _ in $(seq 400); do SECONDS=$((SECONDS + 1000)); uptime_now; [ $((NOW - first)) -lt 100 ] || echo "$((NOW - first))"; done | sort -u | head -n 3)
check "the clock is set between two close readings" "" "$jumps"
# A second may pass meanwhile.
# shellcheck disable=SC2030,SC2031  # only here
still=$(UPTIME="$T/up"; echo '50.00 1.00' > "$UPTIME"; uptime_now; SECONDS=$((SECONDS + 7)); uptime_now; echo "$NOW $UPTIME_STILL"; echo '60.00 1.00' > "$UPTIME"; uptime_now; echo "$NOW $UPTIME_STILL")
check "one that stands still goes on by the clock, until it moves" $'57 yes\n60 ' "${still/#58/57}"
check "an uptime with a leading zero" yes "$(uptime_reads '08.50 1.00' 8)"
check "an uptime with a fraction or without" "yes yes" "$(uptime_reads '1234.56 1.00' 1234) $(uptime_reads '1234' 1234)"
stopped '*'; cp "$passwd" "$T/passwd.few"
for up in '' 'text' '-5.00 1' '08.50 1.00' '99999999999999999999.00' gone; do
  # shellcheck disable=SC2030,SC2034  # used by the collector's functions
  ( UPTIME="$T/up" WEB_SECONDS=2 WEB_HOMES_SECONDS=1 WEB_ENDING_SECONDS=1
    if [ "$up" = gone ]; then UPTIME="$T/no_such_file"; else printf '%s' "$up" > "$UPTIME"; fi
    now from; web > "$T/out"; now to; echo "$((to - from))" > "$T/took" ) 2>> "$T/stderr"
  check "uptime '$up': the search ends" yes "$(awk '{ print $1 < 9000 ? "yes" : $1 }' "$T/took")"
  check "uptime '$up': what was not reached is unknown" Syncthing "$(sed -n 's/^web_[0-9]*_name=\(Syncthing\).*/\1/p' "$T/out" | sort -u)"
done
away "$B/dd"; hash -r

# A signal so early that the search hasn't told its process group yet.
stub late 'trap "" HUP TERM; while :; do sleep 1; done'
# shellcheck disable=SC2329  # called by the collector's functions
early() { let_go() { sleep 1; }; web_search() { "$B/late"; }; web > /dev/null; }
early & waiting=$!; ( trap '' PIPE; early ) & deaf=$!
sleep 0.5; kill -TERM "$waiting" "$deaf"; wait "$waiting" 2> /dev/null; rc=$?; wait "$deaf" 2> /dev/null; sleep 1.5
check "a signal before the search has begun: it doesn't begin" "143 0" "$rc $(left_over)"

# A signal between the start of the search and the first look at its group: the trap asks for the group.
# shellcheck disable=SC2329  # called by the collector's functions
asked() {
  read() {
    # Not the trap's own question, which has a time limit.
    [ "${!#} $2" != "leader -u" ] || sleep 1
    # shellcheck disable=SC2162  # the caller's own arguments
    builtin read "$@"
  }
  web_search() { "$B/late"; }
  web > /dev/null
}
asked & waiting=$!
sleep 0.5; kill -TERM "$waiting"; wait "$waiting" 2> /dev/null; rc=$?; sleep 0.5
check "a signal before the group is known: the search goes too" "143 0" "$rc $(left_over)"
# Nobody listens any more, and no signal tells the search: it doesn't begin.
# shellcheck disable=SC2329  # called by the collector's functions
unheard() { trap '' PIPE; let_go() { sleep 1; }; web_search() { : > "$T/began"; }; probe_web 10.8.0.1 10.8.0.12 > /dev/null 2>&1; }
unheard & waiting=$!
sleep 0.5; kill -KILL "$waiting"; wait "$waiting" 2> /dev/null; sleep 1.5
check "nobody listens: the search doesn't begin" no "$([ -e "$T/began" ] && echo yes || echo no)"

# What `stix setup` asks has the same limit, whatever stalls.
stub awk 'trap "" HUP TERM; for _ in {1..30}; do sleep 1; done'
now from; found=$(WEB_SECONDS=2 WEB_ENDING_SECONDS=1; check_list web_list web_list_faults "$WEB_LIST" 2>&1); rc=$?; now to
away "$B/awk"; hash -r
check "a stalled check of the own list: it says so, fails, and nothing is left" \
  "1 collect_vitals: could not check $STIX_WEB_LIST in time yes 0" "$rc $found $([ $((to - from)) -lt 9000 ] && echo yes || echo $((to - from))) $(left_over)"

# shellcheck disable=SC2034  # used by the collector's functions
( WEB_SECONDS=0; web ) > "$T/out"; check "no time at all: Syncthing is unknown" 1 "$(grep -c '^web_[0-9]*_name=Syncthing$' "$T/out")"
check "no tool is named as hung" "" "$(cat "$HUNG_FILE")"
check "nothing is left of all that" 0 "$(left_over)"

# Nothing of the secrets went anywhere, and nothing to stderr in any of the above.
printf '%s' "$all" > "$T/all"
check "no secret in what is reported or kept" "" "$(grep -rl "$SECRET" "$T/all" "$T/as_root" "$T/setpriv" "$T/journal" "$S")"
check "nothing on stderr" "" "$(cat "$T/stderr")"

printf '%d passed, %d failed\n' "$pass" "$fail"
[ "$fail" -eq 0 ]
