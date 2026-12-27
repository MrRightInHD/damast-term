# Damast shell integration for zsh (loaded automatically, nothing to adjust)

[[ -n $_DAMAST_LOADED ]] && return
typeset -g _DAMAST_LOADED=1

printf '\e]6973;shell;zsh\a'

# "damast show picture.png" etc., even if Damast is not in PATH
if [[ -n $DAMAST_BIN ]] && (( ! $+commands[damast] )); then
  damast() { "$DAMAST_BIN" "$@" }
fi

autoload -Uz add-zsh-hook

typeset -g _damast_ran=0 _damast_status=0 _damast_names="" _damast_path="" _damast_ps1_ours=""
typeset -g _damast_orig_ps1="" _damast_orig_rps1=""

_damast_b64() {
  if (( $+commands[base64] )); then
    print -rn -- "$1" | base64 | tr -d '\n'
  fi
}

_damast_preexec() {
  _damast_ran=1
  printf '\e]6973;cmd;%s\a\e]133;C\a' "$(_damast_b64 "$1")"
}

# Runs first before every prompt: report exit code, names and PATH
_damast_precmd() {
  local ec=$?
  if (( _damast_ran )); then
    printf '\e]133;D;%s\a' $ec
    _damast_ran=0
  fi
  _damast_status=$ec

  local names="${(j: :)${(k)aliases}} ${(j: :)${(M)${(k)functions}:#[^_]*}}"
  if [[ $names != $_damast_names ]]; then
    _damast_names=$names
    printf '\e]6973;names;%s\a' "$names"
  fi
  if [[ $PATH != $_damast_path ]]; then
    _damast_path=$PATH
    printf '\e]6973;path;%s\a' "$PATH"
  fi

  # At the first prompt append the second hook at the end (after hooks from .zshrc).
  # zsh only runs it from the next prompt on, so the first prompt is redrawn once the
  # line editor starts (otherwise it would show without marks and in the theme's style)
  if (( ! ${precmd_functions[(I)_damast_prompt]} )); then
    _damast_orig_ps1=$PS1
    add-zsh-hook precmd _damast_prompt
    if autoload -Uz add-zle-hook-widget 2>/dev/null; then
      zle -N _damast_first_prompt
      add-zle-hook-widget line-init _damast_first_prompt
    fi
  fi
  return $ec
}

_damast_git_branch() {
  typeset -g _damast_branch=""
  local dir=$PWD head="" gitdir
  while true; do
    if [[ -f $dir/.git/HEAD ]]; then
      head=$(<$dir/.git/HEAD); break
    elif [[ -f $dir/.git ]]; then
      gitdir=$(<$dir/.git); gitdir=${gitdir#gitdir: }
      [[ $gitdir != /* ]] && gitdir=$dir/$gitdir
      [[ -f $gitdir/HEAD ]] && head=$(<$gitdir/HEAD)
      break
    fi
    [[ -z $dir || $dir == / ]] && break
    dir=${dir:h}
  done
  [[ -z $head ]] && return
  if [[ $head == ref:* ]]; then
    _damast_branch=${head#ref: refs/heads/}
  else
    _damast_branch=${head[1,7]}
  fi
  _damast_branch=${_damast_branch//\%/%%}
}

_damast_build_prompt() {
  local ec=$_damast_status s="" b pl=$'\xee\x82\xb0' git=$'\xee\x82\xa0' who='%n@%m'
  # DAMAST_PROMPT_HOST replaces user@host (e.g. for screenshots)
  [[ -n $DAMAST_PROMPT_HOST ]] && who=${DAMAST_PROMPT_HOST//\%/%%}
  _damast_git_branch
  b=$_damast_branch
  case $1 in
    damast)
      (( ec )) && s+="%{\e[97;41m%} ✗ $ec %{\e[31;44m%}$pl"
      s+="%{\e[30;44m%} $who %{\e[34;100m%}$pl%{\e[97;100m%} %~ "
      if [[ -n $b ]]; then
        s+="%{\e[90;45m%}$pl%{\e[30;45m%} $git $b %{\e[35;49m%}$pl"
      else
        s+="%{\e[90;49m%}$pl"
      fi
      s+="%{\e[0m%} "
      ;;
    minimal)
      s="%{\e[1;36m%}%~%{\e[0m%}"
      [[ -n $b ]] && s+=" %{\e[90m%}$b%{\e[0m%}"
      if (( ec )); then s+=" %{\e[31m%}❯%{\e[0m%} "; else s+=" %{\e[32m%}❯%{\e[0m%} "; fi
      ;;
    arrow)
      if (( ec )); then s="%{\e[1;31m%}➜ "; else s="%{\e[1;32m%}➜ "; fi
      s+=" %{\e[36m%}%1~%{\e[0m%}"
      [[ -n $b ]] && s+=" %{\e[1;34m%}git:(%{\e[31m%}$b%{\e[34m%})%{\e[0m%}"
      s+=" "
      ;;
    classic)
      s="[%{\e[32m%}$who%{\e[0m%} %{\e[34m%}%1~%{\e[0m%}"
      [[ -n $b ]] && s+=" %{\e[35m%}($b)%{\e[0m%}"
      if (( ec )); then s+="]%{\e[31m%}%#%{\e[0m%} "; else s+="]%# "; fi
      ;;
    twoline)
      s="%{\e[90m%}┌─[%{\e[32m%}$who%{\e[90m%}]─[%{\e[1;34m%}%~%{\e[0;90m%}]"
      [[ -n $b ]] && s+="─[%{\e[35m%}$git $b%{\e[90m%}]"
      (( ec )) && s+="─[%{\e[31m%}✗ $ec%{\e[90m%}]"
      if (( ec )); then s+=$'\n'"%{\e[90m%}└─%{\e[31m%}▶%{\e[0m%} "; else s+=$'\n'"%{\e[90m%}└─%{\e[32m%}▶%{\e[0m%} "; fi
      ;;
  esac
  # Window/tab title: user@host: folder
  s="%{\e]0;$who: %~\a%}$s"
  print -v PS1 -- "$s"
}

# One time only: the first prompt with Damast's marks and style
_damast_first_prompt() {
  add-zle-hook-widget -d line-init _damast_first_prompt
  _damast_prompt
  zle reset-prompt
}

# Runs last before every prompt: apply the style and mark the prompt
_damast_prompt() {
  local style=none
  [[ -n $DAMAST_STATE && -r $DAMAST_STATE/prompt ]] && style=$(<$DAMAST_STATE/prompt)
  style=${style//[[:space:]]/}
  case $style in
    damast|minimal|arrow|classic|twoline)
      # A right prompt from a theme (oh-my-zsh etc.) would mix with Damast's style and take
      # the place of Damast's "✓ 0 ms" badge: keep it aside while a Damast style is active
      [[ -n $RPROMPT ]] && _damast_orig_rps1=$RPROMPT
      RPROMPT=""
      _damast_build_prompt $style
      _damast_ps1_ours=1
      ;;
    *)
      if [[ -n $_damast_ps1_ours ]]; then
        PS1=$_damast_orig_ps1
        [[ -z $RPROMPT ]] && RPROMPT=$_damast_orig_rps1
        _damast_ps1_ours=""
      fi
      ;;
  esac
  [[ $PS1 == *'133;A'* ]] || PS1=$'%{\e]133;A\a%}'"$PS1"$'%{\e]133;B\a%}'
  # Multi-line prompt: mark the last line separately (it is redrawn while typing)
  if [[ $PS1 == *$'\n'* && $PS1 != *'133;P'* ]]; then
    PS1="${PS1%$'\n'*}"$'\n'$'%{\e]133;P\a%}'"${PS1##*$'\n'}"
  fi
}

add-zsh-hook preexec _damast_preexec
add-zsh-hook precmd _damast_precmd
