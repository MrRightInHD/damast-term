# Damast shell integration for bash
# Loaded automatically by Damast (bash --rcfile), your own ~/.bashrc
# runs first as usual. Nothing here needs to be adjusted.

# Load system-wide and personal settings like a normal shell
if [ -z "$_DAMAST_SOURCED_SYSTEM" ]; then
  _DAMAST_SOURCED_SYSTEM=1
  [ -r /etc/bash.bashrc ] && . /etc/bash.bashrc
fi
[ -r ~/.bashrc ] && . ~/.bashrc

[[ $- == *i* ]] || return 0

# "damast show picture.png" etc., even if Damast is not in PATH
if [[ -n $DAMAST_BIN ]] && ! command -v damast >/dev/null 2>&1; then
  damast() { "$DAMAST_BIN" "$@"; }
fi
[[ -n $_DAMAST_LOADED ]] && return 0
_DAMAST_LOADED=1

# PS0 (mark at command start) exists from bash 4.4 on
if (( BASH_VERSINFO[0] < 4 || (BASH_VERSINFO[0] == 4 && BASH_VERSINFO[1] < 4) )); then
  return 0
fi

printf '\e]6973;shell;bash\a'

_damast_ran=
_damast_status=0
_damast_names=
_damast_path=
_damast_style=none
_damast_orig_ps1=$PS1
_damast_ps1_ours=

_damast_b64() {
  if command -v base64 >/dev/null 2>&1; then
    printf '%s' "$1" | base64 | tr -d '\n'
  fi
}

# Called via PS0 when a command starts (runs in a subshell)
_damast_preexec() {
  local line
  line=$(HISTTIMEFORMAT= builtin history 1)
  if [[ $line =~ ^[[:space:]]*[0-9]+[*]?[[:space:]]+(.*)$ ]]; then
    line=${BASH_REMATCH[1]}
  fi
  printf '\e]6973;cmd;%s\a\e]133;C\a' "$(_damast_b64 "$line")"
}

# Runs first before every prompt: report the exit code
_damast_precmd() {
  local ec=$?
  if [[ -n $_damast_ran ]]; then
    printf '\e]133;D;%s\a' "$ec"
    _damast_ran=
  fi
  _damast_status=$ec

  # Report aliases, functions and PATH for highlighting when they changed
  local names f
  names=$(compgen -a)
  for f in $(compgen -A function); do
    [[ $f == _* ]] || names+=" $f"
  done
  names=${names//$'\n'/ }
  if [[ $names != "$_damast_names" ]]; then
    _damast_names=$names
    printf '\e]6973;names;%s\a' "$names"
  fi
  if [[ $PATH != "$_damast_path" ]]; then
    _damast_path=$PATH
    printf '\e]6973;path;%s\a' "$PATH"
  fi
  return $ec
}

# Determine the git branch without external programs (fast, even in large repos)
_damast_git_branch() {
  _damast_branch=
  local dir=$PWD head="" gitdir
  while :; do
    if [[ -f $dir/.git/HEAD ]]; then
      read -r head < "$dir/.git/HEAD"
      break
    elif [[ -f $dir/.git ]]; then
      read -r gitdir < "$dir/.git"
      gitdir=${gitdir#gitdir: }
      [[ $gitdir != /* ]] && gitdir=$dir/$gitdir
      [[ -f $gitdir/HEAD ]] && read -r head < "$gitdir/HEAD"
      break
    fi
    [[ -z $dir || $dir == / ]] && break
    dir=${dir%/*}
  done
  [[ -z $head ]] && return
  if [[ $head == ref:* ]]; then
    _damast_branch=${head#ref: refs/heads/}
  else
    _damast_branch=${head:0:7}
  fi
  # Defuse characters that would otherwise be executed in the prompt
  _damast_branch=${_damast_branch//\\/\\\\}
  _damast_branch=${_damast_branch//\$/\\\$}
  _damast_branch=${_damast_branch//\`/\\\`}
}

# Prompt styles. Colors are the 16 base colors, so they match the theme.
_damast_build_prompt() {
  local ec=$_damast_status s="" b who='\u@\h'
  # DAMAST_PROMPT_HOST replaces user@host (e.g. for screenshots)
  [[ -n $DAMAST_PROMPT_HOST ]] && who=$DAMAST_PROMPT_HOST
  _damast_git_branch
  b=$_damast_branch
  case $_damast_style in
    damast)
      # Powerline arrow and git symbol (Damast draws them itself at full line height)
      local pl=$'\xee\x82\xb0' git=$'\xee\x82\xa0'
      if (( ec )); then
        s+='\[\e[97;41m\] ✗ '$ec' \[\e[31;44m\]'"$pl"
      fi
      s+='\[\e[30;44m\] '"$who"' \[\e[34;100m\]'"$pl"'\[\e[97;100m\] \w '
      if [[ -n $b ]]; then
        s+='\[\e[90;45m\]'"$pl"'\[\e[30;45m\] '"$git"' '"$b"' \[\e[35;49m\]'"$pl"
      else
        s+='\[\e[90;49m\]'"$pl"
      fi
      s+='\[\e[0m\] '
      ;;
    minimal)
      s='\[\e[1;36m\]\w\[\e[0m\]'
      [[ -n $b ]] && s+=' \[\e[90m\]'"$b"'\[\e[0m\]'
      if (( ec )); then s+=' \[\e[31m\]❯\[\e[0m\] '; else s+=' \[\e[32m\]❯\[\e[0m\] '; fi
      ;;
    arrow)
      if (( ec )); then s='\[\e[1;31m\]➜ '; else s='\[\e[1;32m\]➜ '; fi
      s+=' \[\e[36m\]\W\[\e[0m\]'
      [[ -n $b ]] && s+=' \[\e[1;34m\]git:(\[\e[31m\]'"$b"'\[\e[34m\])\[\e[0m\]'
      s+=' '
      ;;
    classic)
      s='[\[\e[32m\]'"$who"'\[\e[0m\] \[\e[34m\]\W\[\e[0m\]'
      [[ -n $b ]] && s+=' \[\e[35m\]('"$b"')\[\e[0m\]'
      if (( ec )); then s+=']\[\e[31m\]\$\[\e[0m\] '; else s+=']\$ '; fi
      ;;
    twoline)
      s='\[\e[90m\]┌─[\[\e[32m\]'"$who"'\[\e[90m\]]─[\[\e[1;34m\]\w\[\e[0;90m\]]'
      [[ -n $b ]] && s+='─[\[\e[35m\]'$'\xee\x82\xa0'' '"$b"'\[\e[90m\]]'
      (( ec )) && s+='─[\[\e[31m\]✗ '$ec'\[\e[90m\]]'
      if (( ec )); then s+='\n\[\e[90m\]└─\[\e[31m\]▶\[\e[0m\] '; else s+='\n\[\e[90m\]└─\[\e[32m\]▶\[\e[0m\] '; fi
      ;;
  esac
  # Window/tab title: user@host: folder
  PS1='\[\e]0;'"$who"': \w\a\]'$s
}

# Runs last before every prompt: apply the style and mark the prompt
_damast_prompt() {
  local ec=$?
  local style=none
  if [[ -n $DAMAST_STATE && -r $DAMAST_STATE/prompt ]]; then
    read -r style < "$DAMAST_STATE/prompt"
  fi
  case $style in
    damast|minimal|arrow|classic|twoline)
      _damast_style=$style
      _damast_build_prompt
      _damast_ps1_ours=1
      ;;
    *)
      _damast_style=none
      if [[ -n $_damast_ps1_ours ]]; then
        PS1=$_damast_orig_ps1
        _damast_ps1_ours=
      fi
      ;;
  esac
  if [[ $PS1 != *'133;A'* ]]; then
    PS1='\[\e]133;A\a\]'"$PS1"'\[\e]133;B\a\]'
  fi
  # Multi-line prompt: while typing, bash only redraws the last line.
  # That line gets its own mark, so that Damast finds the input.
  if [[ $PS1 != *'133;P'* ]]; then
    local marker='\[\e]133;P\a\]'
    if [[ $PS1 == *'\n'* ]]; then
      PS1="${PS1%'\n'*}"'\n'"$marker${PS1##*'\n'}"
    elif [[ $PS1 == *$'\n'* ]]; then
      PS1="${PS1%$'\n'*}"$'\n'"$marker${PS1##*$'\n'}"
    fi
  fi
  return $ec
}

# Mark the command start. The assignment in the array index sets _damast_ran in the
# current shell (PS0 itself is only printed, not executed).
PS0=$PS0'${_damast_unused[_damast_ran=1]}$(_damast_preexec)'

if (( BASH_VERSINFO[0] > 5 || (BASH_VERSINFO[0] == 5 && BASH_VERSINFO[1] >= 1) )); then
  PROMPT_COMMAND=(_damast_precmd "${PROMPT_COMMAND[@]}" _damast_prompt)
else
  PROMPT_COMMAND="_damast_precmd${PROMPT_COMMAND:+$'\n'$PROMPT_COMMAND}"$'\n'"_damast_prompt"
fi
