#!/usr/bin/env zsh
# Exercise real Tab completion without accepting any viewer command.
if [[ ${ZSH_EVAL_CONTEXT-} != toplevel ]]; then
  print -u2 'Run this script directly instead of sourcing it.'
  return 1
fi

emulate -L zsh
set -eu
zmodload zsh/zpty

readonly temp_root=${${TMPDIR:-/tmp}:A}
scratch=$(mktemp -d "$temp_root/pureviewer-zsh.XXXXXXXX")
readonly scratch
[[ $scratch == "$temp_root"/pureviewer-zsh.???????? && -d $scratch && -O $scratch && ! -L $scratch ]] || exit 1
trap 'zpty -d viewer 2>/dev/null || true; rm -rf -- "$scratch"' EXIT

export HOME=$scratch
export ZDOTDIR=$HOME
export TERM=xterm
source_dir=${0:A:h:h}/completions
cd "$scratch"
mkdir "album one" completions
cp "$source_dir/_pureviewer" completions/
touch "photo one.unknown" "another file"

zpty viewer zsh -f
zpty -w viewer 'TMOUT=15
bindkey -e
fpath=("$HOME/completions" $fpath)
autoload -Uz compinit
compinit -D -i
# Report the edited line and clear it without pressing Enter.
capture() { print -r -- "<<$BUFFER>>"; BUFFER="" }
zle -N capture
bindkey "^]" capture
PS1=REA"DY"'
zpty -r viewer reply '*READY*'

check() {
  local actual
  zpty -w -n viewer "$1"$'\t\x1d'
  zpty -r viewer reply '*<<*>>*'
  actual=${${reply##*<<}%%>>*}
  if [[ ${actual% } != "$2" ]]; then
    print -u2 -r -- "Tab on [$1] gave [$actual], expected [$2]"
    exit 1
  fi
}

# Check the actual menu as well as inserted text. Keep these lists in sync
# with the accepted arguments in src/main.rs.
for cmd in pureviewer pview; do
  check "$cmd -" "$cmd -"
  for flag in -h --help --version -g --gallery -r --recursive -rg -gr \
              --include-hidden --max-depth --sort --background -0; do
    if [[ $reply != *[[:space:]]"$flag"[[:space:]]* ]]; then
      print -u2 -- "Missing $flag for $cmd"
      exit 1
    fi
  done
done
for order in original name folder newest oldest shuffle; do
  check "pview --sort ${order[1,2]}" "pview --sort $order"
done
for color in black white checkerboard transparent; do
  check "pureviewer --background ${color[1]}" "pureviewer --background $color"
done

check 'pureviewer --gal' 'pureviewer --gallery'
check 'pview -0 -g --sort name ' 'pview -0 -g --sort name -'
check 'pview --max-depth ph' 'pview --max-depth ph'
check 'pview -0 ' 'pview -0 -'
check 'pureviewer --help ph' 'pureviewer --help ph'
check 'pview --version ph' 'pview --version ph'
check "pview '-' --g" "pview '-' --g"
check "pview '--help' ph" "pview '--help' ph"
check 'pureviewer - ph' 'pureviewer - ph'
check 'pview -0 ph' 'pview -0 ph'
check 'pureviewer -rg ph' 'pureviewer -rg photo\ one.unknown'
check 'pview -gr "album one/" "ano' 'pview -gr "album one/" "another file"'
check 'pview --max-depth 2 al' 'pview --max-depth 2 album\ one/'
check 'pureviewer photo\ one.unknown --s' 'pureviewer photo\ one.unknown --sort'
for prefix in -r -gr --include-hidden '--max-depth 2' file; do
  expected="-"
  [[ $prefix == -gr ]] && expected="--"
  check "pureviewer $prefix -" "pureviewer $prefix $expected"
  if [[ $reply == *stdin* || $reply == *--help* || $reply == *--version* ]]; then
    print -u2 -- "Unexpected stdin or standalone option after $prefix"
    exit 1
  fi
done
check 'pview $(touch marker) ph' 'pview $(touch marker) photo\ one.unknown'
[[ ! -e marker ]] || exit 1
print 'zsh completion checks passed'
