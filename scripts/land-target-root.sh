# shellcheck shell=bash
# Sourced by land-check.sh and land-presubmit-check.sh: land_target_root prints this host's root for
# cargo target dirs. LAND_PRESUBMIT_TARGET_ROOT when set (land exports the host's presubmit.env to
# its phases); else that key alone from the host's presubmit.env ($LAND_PRESUBMIT_ENV_FILE, default
# ~/.config/lanes/presubmit.env), so a by-hand run on a host whose boot volume is small (the Mac:
# its root is on another volume) builds there too; else ~/.cache/fin-targets. The file is read the
# way land reads it ([export] KEY=value, matching quotes, a leading ~/ is $HOME), never sourced:
# its other settings are land's to apply, not this script's.
land_target_root() {
  local f=${LAND_PRESUBMIT_ENV_FILE:-${XDG_CONFIG_HOME:-$HOME/.config}/lanes/presubmit.env} line v=""
  # As land: a variable the caller set wins, even empty; in the file the first line of the key does.
  if [ -n "${LAND_PRESUBMIT_TARGET_ROOT+x}" ]; then v=$LAND_PRESUBMIT_TARGET_ROOT
  elif [ -r "$f" ]; then
    while IFS= read -r line || [ -n "$line" ]; do
      line=${line%$'\r'}
      [[ $line =~ ^[[:space:]]*(export[[:space:]]+)?LAND_PRESUBMIT_TARGET_ROOT=(.*)$ ]] || continue
      v=${BASH_REMATCH[2]}; v=${v%"${v##*[![:space:]]}"}
      if [[ $v =~ ^\"(.*)\"$ ]] || [[ $v =~ ^\'(.*)\'$ ]]; then v=${BASH_REMATCH[1]}
      else v=${v%%[[:space:]]#*}; v=${v%"${v##*[![:space:]]}"}; fi
      break
    done < "$f"
    # shellcheck disable=SC2088 # a literal ~ in the file
    case $v in "~") v=$HOME ;; "~/"*) v=$HOME/${v#"~/"} ;; esac
  fi
  printf '%s\n' "${v:-$HOME/.cache/fin-targets}"
}
