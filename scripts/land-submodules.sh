#!/usr/bin/env bash
# The submodules of a land check: each one at the gitlink commit of the superproject's HEAD tree,
# with a clean index and work tree. `git submodule update --init` can leave a submodule broken while
# `git submodule status` shows it at its pin (a work tree whose files are all staged as deleted), or
# fail to fetch a pin ("did not contain <sha>, direct fetching failed") that an explicit fetch gets.
#   bash scripts/land-submodules.sh [--repair]            # update --init (shallow), then check each
#   bash scripts/land-submodules.sh --verify [--repair]   # check only (the caller updated them)
# A missing pin is always fetched (--depth=1, else by name, else everything) and a submodule that is
# not checked out updated alone once more. With --repair (the queue's and the presubmit's own trees:
# land-check passes it when its caller set LAND_HEAD) a wrong HEAD or a dirty tree is reset to the pin
# (checkout --detach, reset --hard, clean -fd) and one line per repaired submodule says so; without
# it (a check by hand, in a developer's checkout) that is only reported, and a local edit stays.
# Untracked files count as dirty: the -sys crates build into OUT_DIR, so a file the submodule's
# .gitignore does not cover was not left by a build. Ignored files stay (clean without -x).
# What is still wrong fails the check (exit 1), named. That is the checkout's or its mirrors' fault,
# not the branch's, unless the branch moved that pin (LAND_BASE..HEAD): then the message says so.
# protocol.file.allow: a host may point the submodules at local mirrors (file:// URLs in its git
# config), which git refuses for submodules by default; the URLs are the host's own config.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
top=$(pwd -P)
verify=0 repair=0
for a in "$@"; do
  case $a in
    --verify) verify=1 ;;
    --repair) repair=1 ;;
    *) echo "land-submodules: unknown argument $a" >&2; exit 2 ;;
  esac
done
g() { git -c protocol.file.allow=always "$@"; }
say() { echo "land-submodules: $*"; }
last_line() { grep . <<< "$1" | tail -n 1 || true; }
if [ "$verify" = 0 ]; then
  rc=0
  g submodule update -q --init --recommend-shallow --jobs 4 </dev/null || rc=$?
  [ "$rc" = 0 ] || say "git submodule update exited $rc: checking each submodule"
fi

failures=() infra=0
# Whether $1 is a checkout of its own: in a directory that is not, git finds the superproject.
own_repo() { [ -d "$1" ] && [ "$(git -C "$1" rev-parse --show-toplevel 2>/dev/null)" = "$(cd "$1" && pwd -P)" ] && [ "$(cd "$1" && pwd -P)" != "$top" ]; }
has_commit() { git -C "$1" cat-file -e "$2^{commit}" 2>/dev/null; }
fetch_err=
fetch_pin() { # path sha; fetch_err: the last fetch error
  fetch_err=$(g -C "$1" fetch -q --depth=1 origin "$2" 2>&1) && has_commit "$1" "$2" && return 0
  fetch_err=$(g -C "$1" fetch -q origin "$2" 2>&1) && has_commit "$1" "$2" && return 0
  # A server that serves no commit by name: everything, the shallow history included (minutes on
  # libvpx or SVT-AV1, but only for a pin the two fetches above could not get).
  local deepen=()
  [ "$(git -C "$1" rev-parse --is-shallow-repository)" = false ] || deepen=(--unshallow)
  local e
  e=$(g -C "$1" fetch -q ${deepen[@]+"${deepen[@]}"} origin '+refs/heads/*:refs/remotes/origin/*' '+refs/tags/*:refs/tags/*' 2>&1) || true
  [ -z "$e" ] || fetch_err=$e
  has_commit "$1" "$2"
}
# What is wrong with a checked-out submodule, empty when nothing is.
problem() { # path sha
  local head st
  head=$(git -C "$1" rev-parse -q --verify HEAD 2>/dev/null || true)
  if ! st=$(git -C "$1" status --porcelain --untracked-files=normal 2>/dev/null); then
    echo "git status fails: $(last_line "$(git -C "$1" status --porcelain 2>&1 >/dev/null)")"; return
  fi
  if [ "$head" != "$2" ]; then echo "HEAD is ${head:-unborn}, not the pin $2"; fi
  if [ -n "$st" ]; then
    echo "$(grep -c . <<< "$st") changed or untracked paths, e.g. $(head -n 1 <<< "$st" | sed 's/^ *//')"
  fi
}
# The branch's own doing, when the range moved this pin.
fail() { # path message
  if [ -n "${LAND_BASE:-}" ] && ! git diff --quiet "$LAND_BASE" HEAD -- "$1" 2>/dev/null; then
    failures+=("$1: $2 (this range changes the pin: is that commit pushed to the submodule's origin?)")
  else
    failures+=("$1: $2"); infra=1
  fi
}
ensure() { # path sha
  local path=$1 sha=$2 did=() was out err gd d
  if ! own_repo "$path"; then
    err=$(g submodule update -q --init --recommend-shallow -- "$path" 2>&1) || true
    if ! own_repo "$path"; then fail "$path" "not checked out (git submodule update: $(last_line "$err"))"; return; fi
    did+=("checked out")
  fi
  if ! has_commit "$path" "$sha"; then
    if ! fetch_pin "$path" "$sha"; then
      fail "$path" "its pin $sha could not be fetched from $(git -C "$path" remote get-url origin 2>/dev/null || echo 'no origin')${fetch_err:+ ($(last_line "$fetch_err"))}"
      return
    fi
    did+=("fetched $sha")
  fi
  was=$(problem "$path" "$sha")
  if [ -n "$was" ] && [ "$repair" = 1 ]; then
    # Detached first, so no branch moves; a corrupt index stops checkout and reset: it goes first.
    if ! git -C "$path" checkout -q -f --detach "$sha" 2>/dev/null; then
      gd=$(git -C "$path" rev-parse --absolute-git-dir 2>/dev/null) && rm -f "$gd/index"
      git -C "$path" checkout -q -f --detach "$sha" 2>/dev/null || true
    fi
    git -C "$path" reset -q --hard "$sha" 2>/dev/null || true
    git -C "$path" clean -fdq 2>/dev/null || true
    did+=("reset to the pin (was: ${was//$'\n'/; })")
  elif [ -n "$was" ]; then
    say "$path: ${was//$'\n'/; } (left as it is: no --repair)"
    was=
  fi
  [ ${#did[@]} -gt 0 ] || return 0
  was=$(problem "$path" "$sha")
  if [ -n "$was" ] && [ "$repair" = 1 ]; then failures+=("$path: still wrong after the repair: ${was//$'\n'/; }"); infra=1; return; fi
  out=
  for d in "${did[@]}"; do out=${out:+$out; }$d; done
  say "$path: repaired: $out"
}

# The gitlinks of HEAD's tree: what the superproject pins, paths with spaces included.
while IFS=$'\t' read -r meta path; do
  read -r _ type sha <<< "$meta"
  if [ "$type" = commit ]; then ensure "$path" "$sha" </dev/null; fi
done < <(git ls-tree -r HEAD)
if [ ${#failures[@]} -gt 0 ]; then
  for f in "${failures[@]}"; do echo "land-submodules: $f" >&2; done
  if [ "$infra" = 1 ]; then
    echo "land-submodules: the checkout's submodules are broken and could not be repaired: an infrastructure failure (this clone, its mirrors or the network), not the branch's fault" >&2
  fi
  exit 1
fi
