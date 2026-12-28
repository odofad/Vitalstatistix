# shellcheck shell=bash
# Stand-ins for the tools that a test's subject calls. Sourced by the tests; $T is their temp folder.
# Each one that runs notes its process id and when it began, so that a test that fails, or that
# somebody stops, can end those that hang, and nothing else.

# What a stand-in does first: field 22 of its stat file, counted from the last bracket.
# shellcheck disable=SC2016  # for the stand-in
STAND_IN_NOTES='read -r _s < /proc/$$/stat; _s=(${_s##*) }); echo "$$ ${_s[19]}" >> '

# make_tool FILE BODY
make_tool() { printf '#!/bin/bash\n%s"%s"\n%s\n' "$STAND_IN_NOTES" "$T/stand_ins" "$2" > "$1"; chmod +x "$1"; }

# Ends every stand-in that still runs, with its process group where it leads one.
end_tools() {
  local pid start now
  [ -f "$T/stand_ins" ] || return 0
  while read -r pid start; do
    { read -r now < "/proc/$pid/stat"; } 2>/dev/null || continue
    # shellcheck disable=SC2206  # numbers
    now=(${now##*) })
    [ "${now[19]}" = "$start" ] || continue
    kill -KILL -- "-$pid" 2>/dev/null || kill -KILL "$pid" 2>/dev/null
  done < "$T/stand_ins"
}
