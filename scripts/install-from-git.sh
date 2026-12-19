#!/usr/bin/env bash
# Build stix from this git checkout and install it where the .deb will put it.
# Run as your normal user from anywhere in the checkout; it asks sudo for the
# install steps. Safe to run again after `git pull` to upgrade.
#
#   /usr/bin/stix                     the stix binary
#   /usr/lib/stix/collect_vitals.sh   the collector
#   /etc/cron.d/stix                  runs the collector every 10 minutes
#   /etc/default/stix                 created empty if missing (no role = idle)

set -euo pipefail
export LC_ALL=C

die() { echo "install-from-git: $*" >&2; exit 1; }

[ "$(id -u)" -ne 0 ] || die "run as your normal user; it uses sudo for the install steps"
# Installing over the package would change files dpkg owns (the cron file is a conffile).
if command -v dpkg >/dev/null && dpkg -S /usr/bin/stix >/dev/null 2>&1; then
  die "stix is installed from the package; run 'sudo apt remove stix' first, or keep the package"
fi
command -v cargo >/dev/null 2>&1 \
  || die "cargo is missing: sudo NEEDRESTART_MODE=l apt-get install -y cargo rustc"

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo"

cargo build --release --locked
version=$(target/release/stix --version)

sudo install -m 755 target/release/stix /usr/bin/stix
sudo install -d -m 755 /usr/lib/stix
sudo install -m 755 scripts/collect_vitals.sh /usr/lib/stix/collect_vitals.sh
sudo install -m 644 packaging/stix.cron /etc/cron.d/stix
[ -f /etc/default/stix ] || sudo install -m 644 /dev/null /etc/default/stix

echo "installed $version from $(git -C "$repo" log -1 --format=%h 2>/dev/null || echo 'this checkout')"
echo "next: sudo stix setup hub (on the hub), sudo stix setup node (servers), stix setup client (clients)"
