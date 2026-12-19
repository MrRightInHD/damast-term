# Damast shell integration for fish (loaded automatically, nothing to adjust).
# fish has its own suggestions and highlighting, Damast only uses
# the command blocks here. fish draws the prompt itself.

status is-interactive; or exit
set -q _damast_loaded; and exit
set -g _damast_loaded 1

printf '\e]6973;shell;fish\a'

# "damast show picture.png" etc., even if Damast is not in PATH
if set -q DAMAST_BIN; and not command -q damast
    function damast
        $DAMAST_BIN $argv
    end
end

function _damast_preexec --on-event fish_preexec
    set -l encoded ""
    if command -q base64
        set encoded (printf '%s' "$argv" | base64 | string join '')
    end
    printf '\e]6973;cmd;%s\a\e]133;C\a' $encoded
end

function _damast_postexec --on-event fish_postexec
    printf '\e]133;D;%s\a' $status
end

# Wrap the prompt with marks the first time (after config.fish)
function _damast_wrap_prompt --on-event fish_prompt
    functions -e _damast_wrap_prompt
    if functions -q fish_prompt; and not functions -q _damast_orig_prompt
        functions -c fish_prompt _damast_orig_prompt
        function fish_prompt
            printf '\e]133;A\a'
            _damast_orig_prompt
            printf '\e]133;B\a'
        end
    end
end
