#!/usr/bin/env bash
# Build the public main branch from dev: dev's files without the paths in tools/dev-only.txt.
#
# main gets one new commit whose parent is the current main, so its history stays linear
# and dev's working commits are not on it. Nothing is pushed and the working tree is not
# touched; push with `git push origin main` after checking.
set -euo pipefail

die() { echo "publish-main: $*" >&2; exit 1; }

cd "$(git rev-parse --show-toplevel)"
git rev-parse -q --verify refs/heads/dev >/dev/null || die "no dev branch"
git rev-parse -q --verify refs/heads/main >/dev/null || die "no main branch"
[ -z "$(git status --porcelain)" ] || die "commit or stash your changes first"

src=$(git rev-parse --short dev)
index=$(mktemp)
trap 'rm -f "$index"' EXIT
GIT_INDEX_FILE=$index git read-tree dev
while IFS= read -r path; do
  case "$path" in ''|'#'*) continue ;; esac
  GIT_INDEX_FILE=$index git rm -r -q --cached --ignore-unmatch -- "$path"
done < <(git show dev:tools/dev-only.txt)
tree=$(GIT_INDEX_FILE=$index git write-tree)

old=$(git rev-parse main)
if [ "$tree" = "$(git rev-parse "main^{tree}")" ]; then
  echo "main already matches dev $src; nothing to do"
  exit 0
fi
new=$(git commit-tree "$tree" -p "$old" -m "Publish from dev $src")
git update-ref refs/heads/main "$new" "$old"
echo "main is now $(git rev-parse --short "$new") (from dev $src). Check it, then: git push origin main"
