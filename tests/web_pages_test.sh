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
trap 'rm -rf "${T:?}"' EXIT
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
check "jellyfin: only this machine" "http|127.0.0.1|8096|" "$(jellyfin "$(at 127.0.0.1)" | parse_jellyfin)"
check "jellyfin: an empty address is all" "http|*|8096|" "$(jellyfin "$(at '')" | parse_jellyfin)"
check "jellyfin: an interface's name" "http|eth0|8096|" "$(jellyfin "$(at eth0)" | parse_jellyfin)"
for p in 'a//b' '../x' 'a b' 'a?b' "$(printf 'x%.0s' $(seq 65))"; do check "jellyfin: no path from '$p'" "http|*|8096|" "$(jellyfin "<BaseUrl>$p</BaseUrl>" | parse_jellyfin)"; done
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
check "cups: a name may be reachable" "http|print.example.org|631|" "$(cups 'Listen localhost:631' 'Listen print.example.org:631' | parse_cups)"

# More than WEB_FILE_MAX bytes of comment.
big() { awk 'BEGIN { for (i = 0; i < 1200; i++) print "; 34567890123456789012345678901234567890123456789012345678" }'; }
for f in forgejo jellyfin syncthing cups; do
  check "$f: empty" unknown "$("parse_$f" < /dev/null)"
  check "$f: too large" unknown "$({ "$f" 'Listen localhost:631' "$(gui '' 127.0.0.1:1)"; big; } | "parse_$f")"
  check "$f: no text" unknown "$(head -c 70000 /dev/zero | "parse_$f" 2> /dev/null)"
done

# --- web_address --------------------------------------------------------------

addr() { web_address "$1" "$2" "$3" "$4" 10.8.0.12; }
for h in '' '*' 0.0.0.0 :: '[::]' 0:0:0:0:0:0:0:0; do check "address: all ($h)" "http://10.8.0.12:3000|" "$(addr http "$h" 3000 '')"; done
for h in 127.0.0.1 127.1.2.3 localhost; do check "address: $h" "http://$h:80|local" "$(addr http "$h" 80 '')"; done
check "address: ::1" "https://[::1]:8443/x|local" "$(addr https '[::1]' 08443 /x)"
check "address: IPv6" "http://[fd00::5]:80|" "$(addr http fd00::5 80 '')"
check "address: own is IPv6" "http://[fd00::9]:80|" "$(web_address http '*' 80 '' fd00::9)"
check "address: own not known" "|unknown" "$(web_address http '*' 80 '' '')"
for h in git.example.org eth0 1.2.3 'a b' '10.0.0.1/x' "fe80::1%eth0" 'x@10.0.0.1'; do check "address: no address: $h" "|unknown" "$(addr http "$h" 80 '')"; done
for p in '' 0 65536 99999999999 x '80 81' -1; do check "address: port '$p'" "|unknown" "$(addr http 10.0.0.1 "$p" '')"; done

# --- the machine's own list ---------------------------------------------------

list() { printf '%s\n' "$@" | parse_web_list; }
check "list: add, hide, comments" $'add|Photo box|https://photos.example.org/login\nhide|CUPS\nadd|Router|http://10.0.0.1' \
  "$(list '# all of them' '' 'Photo box = https://photos.example.org/login   # upstairs' $'CUPS=hide\r' '  Router  =  http://10.0.0.1')"
check "list: IPv6 and a port" "add|x|http://[fd00::1]:8080/" "$(list 'x = http://[fd00::1]:8080/')"
check "list: the same name twice" "bad|2|name is there already" "$(list 'A = hide' 'a = http://b' | tail -n 1)"
bad() { check "list: $1 ($2)" "bad|1|$1" "$(list "$2")"; }
bad "not NAME = ADDRESS or NAME = hide" "x http://a"
bad "no name" "= http://a"
bad "name longer than 32 characters" "$(printf 'x%.0s' $(seq 33)) = http://a"
for n in 'a|b' é $'a\e[31m' $'a\tb'; do bad "name with a character other than plain letters, digits and signs" "$n = http://a"; done
for a in ftp://a a:80 //a Hide ''; do bad "address doesn't start with http:// or https://" "x = $a"; done
bad "address with a user name or password" "x = http://ann:$SECRET@a"
for a in "http://a/?token=$SECRET" 'http://a#b'; do bad "address with a part after ? or #" "x = $a"; done
bad "address longer than 200 characters" "x = http://a/$(printf 'x%.0s' $(seq 200))"
for a in http://a:0 http://a:70000 http://a:x 'http://a b' http:// 'http://[zz]' http://-a $'http://a\e[31m'; do bad "no such host or port" "x = $a"; done
for a in http://a/b=c http://a/%41 'http://a/b c'; do bad "path with a character other than letters, digits and / . _ ~ -" "x = $a"; done
check "list: 20 at most" "20 bad|21|more than 20 addresses" "$(for i in $(seq 21); do echo "p$i = http://a"; done | parse_web_list | awk '/^add/ { n++; next } { print n, $0 }')"

# --- the whole search, with stand-ins --------------------------------------------

stub() { printf '#!/bin/bash\n%s\n' "$2" > "$B/$1"; chmod +x "$B/$1"; }
# unit NAME ACCOUNT ARGUMENTS: a service that is installed.
unit() { printf 'Id=%s\nLoadState=loaded\nUser=%s\nGroup=\nExecStart={ path=/usr/bin/x ; argv[]=/usr/bin/x %s ; ignore_errors=no }\n\n' "$1" "$2" "$3" >> "$T/units"; }
no_units() { printf 'Id=x.service\nLoadState=not-found\nUser=\nGroup=\n\n' > "$T/units"; }
stub systemctl "cat '$T/units'"
stub ip 'case "$*" in "-o route get 10.8.0.1") echo "10.8.0.1 dev wg0 src 10.8.0.12 uid 0 \    cache" ;; *) exit 2 ;; esac'
stub getent "case \$1 in passwd) cat '$T/passwd' ;; ahosts) [ \"\$2\" != hub.example.org ] || echo '10.8.0.1 STREAM x' ;; esac"
stub systemd-cat "printf '%s\n' \"\$*\" >> '$T/journal'"
stub snap 'exit 1'
# The accounts of the services are this user, who owns all files here; root is root.
as_user() { stub id 'case "$*" in "-u -- root") echo 0 ;; -u|"-u -- git"|"-u -- jellyfin") exec /usr/bin/id -u ;; "-g -- "*) exec /usr/bin/id -g ;; *) exit 1 ;; esac'; }
as_user
cat > "$T/passwd" <<'EOF'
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
web_5_name=Syncthing
web_5_addr=http://127.0.0.1:8384
web_5_note=local' "$all"
check "the hub's address as a name" "$all" "$(web hub.example.org)"
check "on the hub: its own address" "web_1_addr=http://10.8.0.1:3000" "$(web '' '10.8.0.1 192.168.1.5' | sed -n 2p)"
check "no way to the hub: unknown, and what is local stays" $'web_1_note=unknown\nweb_2_note=unknown\nweb_3_note=local\nweb_4_note=unknown\nweb_5_note=local' "$(web 10.99.0.1 | grep note)"
check "on the hub without an address" web_1_note=unknown "$(web '' unknown | grep 1_note)"

# A service of root's own: only where nobody else can write.
check "cups: root's own" "http://localhost:631 local" "$(entry CUPS)"
chmod g+w "$R/etc/cups"; check "cups: a folder that others can write" " unknown" "$(entry CUPS)"; chmod g-w "$R/etc/cups"
chmod o+w "$R/etc/cups/cupsd.conf"; check "cups: a file that others can write" " unknown" "$(entry CUPS)"; chmod o-w "$R/etc/cups/cupsd.conf"

# The files themselves: a link, a fifo, a folder, no right to read, too large, an unknown account.
ini="$R/etc/forgejo/app.ini"; cp "$ini" "$T/app.ini"
away "$ini"; ln -s "$T/app.ini" "$ini"; check "forgejo: a link" " unknown" "$(entry Forgejo)"
away "$ini"; mkfifo "$ini"; from=$SECONDS; check "forgejo: a fifo" " unknown" "$(entry Forgejo)"
check "forgejo: a fifo isn't waited for" yes "$([ $((SECONDS - from)) -lt 5 ] && echo yes || echo no)"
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
stub id 'case "$*" in "-u -- git") echo 990 ;; "-g -- git") echo 991 ;; "-u -- root") echo 0 ;; *) exit 1 ;; esac'
# shellcheck disable=SC2329  # called by the collector's functions
( is_root() { true; }; web_services 10.8.0.1 x; web_homes 10.8.0.12 ) > "$T/as_root" 2>> "$T/stderr"
check "as root: forgejo with its account's rights" 1 "$(grep -c '^--reuid=git --regid=991 --init-groups --inh-caps=-all --no-new-privs -- dd ' "$T/setpriv")"
check "as root: a home with its owner's rights" "--reuid=ann --regid=1000 --reuid=bob --regid=1001" "$(awk '/ -- sh -c / { print $1, $2 }' "$T/setpriv" | paste -sd ' ')"
check "as root: an unknown account is no reason to read as root" "is|Jellyfin||unknown" "$(grep '^is|Jellyfin' "$T/as_root")"
# `file_facts` says the files are this user's, not root's.
check "as root: a service of root's own, a file of another" "is|CUPS||unknown" "$(grep '^is|CUPS' "$T/as_root")"
as_user

# Syncthing: whose settings, and which.
# cfg ACCOUNT FOLDER ADDRESS
cfg() { mkdir -p "$R/home/$1/$2/syncthing"; syncthing "$(gui 'enabled="true"' "$3")" > "$R/home/$1/$2/syncthing/config.xml"; }
cfg ann .config 127.0.0.1:1111
check "syncthing: ~/.config comes first" "http://127.0.0.1:1111 local" "$(entry Syncthing)"
cfg bob .local/state :2222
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
cp "$T/passwd" "$T/passwd.few"
for i in $(seq 30); do echo "user$i:x:$((2000 + i)):1::/home/user$i:/bin/sh"; cfg "user$i" .config ":$i"; done >> "$T/passwd"
check "20 entries at most" "20 web_20_name" "$(web | grep _name= | awk -F= '{ last = $1 } END { print NR, last }')"
cp "$T/passwd.few" "$T/passwd"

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
web_3_name=Syncthing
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
cp "$STIX_WEB_LIST" "$T/list"; away "$STIX_WEB_LIST"; ln -s "$T/list" "$STIX_WEB_LIST"; check "a link is ignored" "" "$(web | grep Good)"
away "$STIX_WEB_LIST"; mkfifo "$STIX_WEB_LIST"; check "a fifo is ignored" "" "$(web | grep Good)"
away "$STIX_WEB_LIST"; { echo 'Good = http://10.0.0.7'; big; } > "$STIX_WEB_LIST"; check "one that is too large" "ignored: larger than 65536 bytes" "$(faults)"
away "$STIX_WEB_LIST"; web > /dev/null
check "no list, no state" no "$([ -e "$S/web_list" ] && echo yes || echo no)"
own Bad; chmod 500 "$S"; lines=$(wc -l < "$T/journal"); web > /dev/null
check "nothing is told where that can't be noted" "$lines" "$(wc -l < "$T/journal")"
chmod 700 "$S"; away "$STIX_WEB_LIST"

# Time: one limit for all of it; what is known stays, the rest is unknown, and it is no CHECK.
HUNG_FILE="$T/hung"; : > "$HUNG_FILE"
# shellcheck disable=SC2034  # used by the collector's functions
WEB_SECONDS=2
stub getent 'sleep 60'; from=$SECONDS
check "homes that hang" "http://10.8.0.12:3000 |  unknown" "$(entry Forgejo) | $(entry Syncthing)"
stub ip 'sleep 60'
check "a hung service search" "Forgejo unknown Jellyfin unknown CUPS unknown Open WebUI unknown Syncthing unknown" \
  "$(web | awk -F= '/_name/ || /_note/ { print $2 }' | paste -sd ' ')"
check "within the limit" yes "$([ $((SECONDS - from)) -lt 30 ] && echo yes || echo no)"
check "no tool is named as hung" "" "$(cat "$HUNG_FILE")"

# Nothing of the secrets went anywhere, and nothing to stderr in any of the above.
printf '%s' "$all" > "$T/all"
check "no secret in what is reported or kept" "" "$(grep -rl "$SECRET" "$T/all" "$T/as_root" "$T/setpriv" "$T/journal" "$S")"
check "nothing on stderr" "" "$(cat "$T/stderr")"

printf '%d passed, %d failed\n' "$pass" "$fail"
[ "$fail" -eq 0 ]
