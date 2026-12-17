#!/usr/bin/env bash
# Installs or removes the Speak n Spell and Speak n Spell Classic CLAP and/or VST3 plugins on
# macOS or Linux.
#
# Default folders (CLAP: include/clap/entry.h, VST3: Steinberg "Plug-in Locations"):
#               system (default, uses sudo)        user (--user)
#   macOS CLAP  /Library/Audio/Plug-Ins/CLAP        ~/Library/Audio/Plug-Ins/CLAP
#   macOS VST3  /Library/Audio/Plug-Ins/VST3        ~/Library/Audio/Plug-Ins/VST3
#   Linux CLAP  /usr/lib/clap                       ~/.clap
#   Linux VST3  /usr/lib/vst3                       ~/.vst3
#
# Usage: ./install.sh [--plugin all|classic|speak-n-spell] [--format both|clap|vst3] [--user]
#                     [--clap-dir DIR] [--vst3-dir DIR] [--uninstall] [--dry-run]
set -euo pipefail

PLUGIN=all
FORMAT=both
USER_INSTALL=0
CLAP_DIR=""
VST3_DIR=""
UNINSTALL=0
DRY_RUN=0

usage() { sed -n '2,14p' "$0" | sed 's/^# \{0,1\}//'; exit "${1:-0}"; }

while [ $# -gt 0 ]; do
  case "$1" in
    --plugin) PLUGIN="${2:-}"; shift 2 ;;
    --format) FORMAT="${2:-}"; shift 2 ;;
    --user) USER_INSTALL=1; shift ;;
    --clap-dir) CLAP_DIR="${2:-}"; shift 2 ;;
    --vst3-dir) VST3_DIR="${2:-}"; shift 2 ;;
    --uninstall) UNINSTALL=1; shift ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help) usage 0 ;;
    *) echo "Unknown option: $1" >&2; usage 1 ;;
  esac
done
case "$FORMAT" in both|clap|vst3) ;; *) echo "--format must be both, clap or vst3" >&2; exit 1 ;; esac
case "$PLUGIN" in
  all) names=("Speak n Spell Classic" "Speak n Spell") ;;
  classic) names=("Speak n Spell Classic") ;;
  speak-n-spell) names=("Speak n Spell") ;;
  *) echo "--plugin must be all, classic or speak-n-spell" >&2; exit 1 ;;
esac

case "$(uname -s)" in
  Darwin)
    if [ "$USER_INSTALL" = 1 ]; then base="$HOME/Library/Audio/Plug-Ins"; else base="/Library/Audio/Plug-Ins"; fi
    default_clap="$base/CLAP"; default_vst3="$base/VST3" ;;
  Linux)
    if [ "$USER_INSTALL" = 1 ]; then default_clap="$HOME/.clap"; default_vst3="$HOME/.vst3"
    else default_clap="/usr/lib/clap"; default_vst3="/usr/lib/vst3"; fi ;;
  *)
    default_clap=""; default_vst3=""
    if { [ "$FORMAT" != vst3 ] && [ -z "$CLAP_DIR" ]; } || { [ "$FORMAT" != clap ] && [ -z "$VST3_DIR" ]; }; then
      echo "Unsupported OS '$(uname -s)'. On Windows use install.ps1, or pass --clap-dir/--vst3-dir." >&2
      exit 1
    fi ;;
esac
CLAP_DIR="${CLAP_DIR:-$default_clap}"
VST3_DIR="${VST3_DIR:-$default_vst3}"

items=()
for name in "${names[@]}"; do
  if [ "$FORMAT" != vst3 ]; then items+=("$CLAP_DIR|$name.clap"); fi
  if [ "$FORMAT" != clap ]; then items+=("$VST3_DIR|$name.vst3"); fi
done

label="${names[0]}"; if [ "${#names[@]}" -gt 1 ]; then label="$label and ${names[1]}"; fi
if [ "$UNINSTALL" = 1 ]; then echo "Removing $label"; else echo "Installing $label"; fi
for it in "${items[@]}"; do echo "  ${it%%|*}/${it#*|}"; done
if [ "$DRY_RUN" = 1 ]; then echo "Dry run: nothing changed."; exit 0; fi

here="$(cd "$(dirname "$0")" && pwd)"
src=""
for d in "$here" "$here/target/bundled"; do
  for it in "${items[@]}"; do
    if [ -e "$d/${it#*|}" ]; then src="$d"; break 2; fi
  done
done
if [ "$UNINSTALL" = 0 ] && [ -z "$src" ]; then
  echo "Could not find the plugins. Build them first: cargo xtask bundle -p speak_n_spell_classic -p speak_n_spell --release" >&2
  exit 1
fi

# Use sudo only where the folder (or its nearest existing parent) is not writable.
run_in() {
  local dir="$1"; shift
  local probe="$dir"
  while [ ! -e "$probe" ]; do probe="$(dirname "$probe")"; done
  if [ -w "$probe" ]; then "$@"; else sudo "$@"; fi
}

failed=0
for it in "${items[@]}"; do
  dir="${it%%|*}"; item="${it#*|}"; dest="$dir/$item"
  if [ "$UNINSTALL" = 1 ]; then
    if run_in "$dir" rm -rf "$dest"; then echo "  removed  $dest"; else echo "  FAILED   $dest" >&2; failed=1; fi
    continue
  fi
  if [ ! -e "$src/$item" ]; then echo "  skipped  $item (not built)" >&2; failed=1; continue; fi
  if run_in "$dir" mkdir -p "$dir" && run_in "$dir" rm -rf "$dest" && run_in "$dir" cp -R "$src/$item" "$dest"; then
    if [ "$(uname -s)" = Darwin ]; then
      # Unsigned downloads are quarantined by Gatekeeper; clear the flag on the installed copy.
      run_in "$dir" xattr -dr com.apple.quarantine "$dest" 2>/dev/null || true
    fi
    echo "  ok       $dest"
  else
    echo "  FAILED   $dest" >&2; failed=1
  fi
done
[ "$failed" = 0 ] || exit 1
if [ "$UNINSTALL" = 0 ]; then echo; echo "Done. Rescan plugins in your DAW."; fi
