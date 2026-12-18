# Damast Shell-Integration für bash
# Wird von Damast automatisch geladen (bash --rcfile), die eigene ~/.bashrc
# wird ganz normal zuerst ausgeführt. Nichts hier muss angepasst werden.

# Systemweite und eigene Einstellungen wie bei einer normalen Shell laden
if [ -z "$_DAMAST_SOURCED_SYSTEM" ]; then
  _DAMAST_SOURCED_SYSTEM=1
  [ -r /etc/bash.bashrc ] && . /etc/bash.bashrc
fi
[ -r ~/.bashrc ] && . ~/.bashrc

[[ $- == *i* ]] || return 0

# "damast show bild.png" usw., auch wenn Damast nicht im PATH liegt
if [[ -n $DAMAST_BIN ]] && ! command -v damast >/dev/null 2>&1; then
  damast() { "$DAMAST_BIN" "$@"; }
fi
[[ -n $_DAMAST_LOADED ]] && return 0
_DAMAST_LOADED=1

# PS0 (Markierung beim Befehlsstart) gibt es ab bash 4.4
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

# Wird über PS0 beim Start eines Befehls aufgerufen (läuft in einer Subshell)
_damast_preexec() {
  local line
  line=$(HISTTIMEFORMAT= builtin history 1)
  if [[ $line =~ ^[[:space:]]*[0-9]+[*]?[[:space:]]+(.*)$ ]]; then
    line=${BASH_REMATCH[1]}
  fi
  printf '\e]6973;cmd;%s\a\e]133;C\a' "$(_damast_b64 "$line")"
}

# Läuft als erstes vor jedem Prompt: Exit-Code melden
_damast_precmd() {
  local ec=$?
  if [[ -n $_damast_ran ]]; then
    printf '\e]133;D;%s\a' "$ec"
    _damast_ran=
  fi
  _damast_status=$ec

  # Aliase, Funktionen und PATH für das Highlighting melden, wenn geändert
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

# Git-Zweig ohne externe Programme ermitteln (schnell, auch in großen Repos)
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
  # Zeichen entschärfen, die im Prompt sonst ausgeführt würden
  _damast_branch=${_damast_branch//\\/\\\\}
  _damast_branch=${_damast_branch//\$/\\\$}
  _damast_branch=${_damast_branch//\`/\\\`}
}

# Prompt-Stile. Farben sind die 16 Grundfarben, damit sie zum Theme passen.
_damast_build_prompt() {
  local ec=$_damast_status s="" b
  _damast_git_branch
  b=$_damast_branch
  case $_damast_style in
    damast)
      # Powerline-Pfeil und Git-Symbol (zeichnet Damast selbst in voller Zeilenhöhe)
      local pl=$'\xee\x82\xb0' git=$'\xee\x82\xa0'
      if (( ec )); then
        s+='\[\e[97;41m\] ✗ '$ec' \[\e[31;44m\]'"$pl"
      fi
      s+='\[\e[30;44m\] \u@\h \[\e[34;100m\]'"$pl"'\[\e[97;100m\] \w '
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
      s='[\[\e[32m\]\u@\h\[\e[0m\] \[\e[34m\]\W\[\e[0m\]'
      [[ -n $b ]] && s+=' \[\e[35m\]('"$b"')\[\e[0m\]'
      if (( ec )); then s+=']\[\e[31m\]\$\[\e[0m\] '; else s+=']\$ '; fi
      ;;
    twoline)
      s='\[\e[90m\]┌─[\[\e[32m\]\u@\h\[\e[90m\]]─[\[\e[1;34m\]\w\[\e[0;90m\]]'
      [[ -n $b ]] && s+='─[\[\e[35m\]'$'\xee\x82\xa0'' '"$b"'\[\e[90m\]]'
      (( ec )) && s+='─[\[\e[31m\]✗ '$ec'\[\e[90m\]]'
      if (( ec )); then s+='\n\[\e[90m\]└─\[\e[31m\]▶\[\e[0m\] '; else s+='\n\[\e[90m\]└─\[\e[32m\]▶\[\e[0m\] '; fi
      ;;
  esac
  # Fenster-/Tab-Titel: benutzer@rechner: ordner
  PS1='\[\e]0;\u@\h: \w\a\]'$s
}

# Läuft als letztes vor jedem Prompt: Stil anwenden und Prompt markieren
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
  # Mehrzeiliger Prompt: bash zeichnet beim Tippen nur die letzte Zeile neu.
  # Diese bekommt eine eigene Markierung, damit Damast die Eingabe findet.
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

# Befehlsstart markieren. Die Zuweisung im Array-Index setzt _damast_ran in der
# aktuellen Shell (PS0 selbst wird nur ausgegeben, nicht ausgeführt).
PS0=$PS0'${_damast_unused[_damast_ran=1]}$(_damast_preexec)'

if (( BASH_VERSINFO[0] > 5 || (BASH_VERSINFO[0] == 5 && BASH_VERSINFO[1] >= 1) )); then
  PROMPT_COMMAND=(_damast_precmd "${PROMPT_COMMAND[@]}" _damast_prompt)
else
  PROMPT_COMMAND="_damast_precmd${PROMPT_COMMAND:+$'\n'$PROMPT_COMMAND}"$'\n'"_damast_prompt"
fi
