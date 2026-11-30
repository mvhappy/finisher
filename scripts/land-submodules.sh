#!/usr/bin/env bash
# The submodules of a land check: each one at the gitlink commit of the superproject's HEAD tree,
# with a clean index and work tree. `git submodule update --init` can leave a submodule broken while
# `git submodule status` shows it at its pin (a work tree whose files are all staged as deleted), or
# fail to fetch a pin ("did not contain <sha>, direct fetching failed") that an explicit fetch gets.
#   bash scripts/land-submodules.sh            # update --init (shallow), then check and repair each
#   bash scripts/land-submodules.sh --verify   # check and repair only (the caller updated them)
# Repairs: a submodule that is not checked out is updated alone once more; a missing pin is fetched
# (--depth=1, else in full); a wrong HEAD or a dirty tree is reset to the pin (reset --hard, then
# clean -fd). Untracked files count as dirty: the -sys crates build into OUT_DIR, so a file the
# submodule's .gitignore does not cover was not left by a build. Ignored files stay (clean without
# -x). One line per repaired submodule; a submodule still wrong after its repair fails the check
# (exit 1), named, as a fault of the checkout or its mirrors, not of the branch.
# protocol.file.allow: a host may point the submodules at local mirrors (file:// URLs in its git
# config), which git refuses for submodules by default; the URLs are the host's own config.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
top=$(pwd -P)
g() { git -c protocol.file.allow=always "$@"; }
say() { echo "land-submodules: $*"; }
if [ "${1:-}" != --verify ]; then
  rc=0
  g submodule update -q --init --recommend-shallow --jobs 4 || rc=$?
  [ "$rc" = 0 ] || say "git submodule update exited $rc: checking each submodule"
fi

failures=()
# Whether $1 is a checkout of its own: in a directory that is not, git finds the superproject.
own_repo() { [ -d "$1" ] && [ "$(git -C "$1" rev-parse --show-toplevel 2>/dev/null)" = "$(cd "$1" && pwd -P)" ] && [ "$(cd "$1" && pwd -P)" != "$top" ]; }
has_commit() { git -C "$1" cat-file -e "$2^{commit}" 2>/dev/null; }
fetch_pin() { # path sha
  g -C "$1" fetch -q --depth=1 origin "$2" 2>/dev/null && has_commit "$1" "$2" && return 0
  g -C "$1" fetch -q origin "$2" 2>/dev/null && has_commit "$1" "$2" && return 0
  # A server that serves no commit by name: everything, the shallow history included.
  local deepen=()
  [ "$(git -C "$1" rev-parse --is-shallow-repository)" = false ] || deepen=(--unshallow)
  g -C "$1" fetch -q ${deepen[@]+"${deepen[@]}"} origin '+refs/heads/*:refs/remotes/origin/*' '+refs/tags/*:refs/tags/*' 2>/dev/null || true
  has_commit "$1" "$2"
}
# What is wrong with a checked-out submodule, empty when nothing is.
problem() { # path sha
  local head st
  head=$(git -C "$1" rev-parse -q --verify HEAD 2>/dev/null || true)
  if ! st=$(git -C "$1" status --porcelain --untracked-files=normal 2>&1); then
    echo "git status fails: $(head -n 1 <<< "$st")"; return
  fi
  if [ "$head" != "$2" ]; then echo "HEAD is ${head:-unborn}, not the pin $2"; fi
  if [ -n "$st" ]; then
    echo "$(grep -c . <<< "$st") changed or untracked paths, e.g. $(head -n 1 <<< "$st" | sed 's/^ *//')"
  fi
}
ensure() { # path
  local path=$1 sha did=() was
  sha=$(git ls-tree HEAD -- "$path" | awk '$2 == "commit" { print $3 }')
  [ -n "$sha" ] || return 0   # in .gitmodules but no gitlink at HEAD: nothing to check out
  if ! own_repo "$path"; then
    g submodule update -q --init --recommend-shallow -- "$path" 2>/dev/null || true
    if ! own_repo "$path"; then failures+=("$path: not checked out (git submodule update --init failed)"); return; fi
    did+=("checked out")
  fi
  if ! has_commit "$path" "$sha"; then
    if ! fetch_pin "$path" "$sha"; then failures+=("$path: its pin $sha is not on its origin ($(git -C "$path" remote get-url origin 2>/dev/null || echo none))"); return; fi
    did+=("fetched $sha")
  fi
  was=$(problem "$path" "$sha")
  if [ -n "$was" ]; then
    # A corrupt index stops reset itself: it goes first (reset --hard writes a new one).
    git -C "$path" reset -q --hard "$sha" 2>/dev/null || { rm -f "$(git -C "$path" rev-parse --absolute-git-dir)/index"; git -C "$path" reset -q --hard "$sha" 2>/dev/null || true; }
    git -C "$path" checkout -q --detach "$sha" 2>/dev/null || true
    git -C "$path" clean -fdq 2>/dev/null || true
    did+=("reset to the pin (was: ${was//$'\n'/; })")
  fi
  if [ ${#did[@]} -gt 0 ]; then
    was=$(problem "$path" "$sha")
    if [ -n "$was" ]; then failures+=("$path: still wrong after the repair: ${was//$'\n'/; }"); return; fi
    local d out=
    for d in "${did[@]}"; do out=${out:+$out; }$d; done
    say "$path: repaired: $out"
  fi
}

while read -r _ path; do ensure "$path" </dev/null; done < <(git config -f .gitmodules --get-regexp '^submodule\..*\.path$' || true)
if [ ${#failures[@]} -gt 0 ]; then
  for f in "${failures[@]}"; do echo "land-submodules: $f" >&2; done
  echo "land-submodules: the checkout's submodules are broken and could not be repaired: an infrastructure failure (this clone, its mirrors or the network), not the branch's fault" >&2
  exit 1
fi
