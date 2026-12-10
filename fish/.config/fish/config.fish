if status is-interactive
    # Commands to run in interactive sessions can go here
end

starship init fish | source

# True color
set -gx COLORTERM truecolor

# Local binaries
fish_add_path ~/.local/bin

# Explicit colors keep valid paths distinct from errors across terminal palettes.
set -g fish_color_param normal
set -g fish_color_valid_path 9ccfd8 --underline
set -g fish_color_error eb6f92

# Cargo
fish_add_path ~/.cargo/bin

# Go 
fish_add_path ~/go/bin

# Default to Developer only when starting from home; preserve explicit directories.
if status is-interactive && test "$PWD" = "$HOME" && test -d ~/Developer
    cd ~/Developer
end

# Python Virtual Environment Auto Activate
function __auto_venv --on-variable PWD
    set -l activated 0
    for venv_dir in .venv venv venv311
        if test -e $venv_dir/bin/activate.fish
            source $venv_dir/bin/activate.fish
            set activated 1
            break
        end
    end
    if test $activated -eq 0 && set -q VIRTUAL_ENV
        deactivate
    end
end

# Kill Java process after quit Android Studio
if type -q android-studio
    alias cleanup-as='pkill -u (whoami) java 2>/dev/null; and echo "✅ Processi Java terminati"'
end


# Rex greeting: robot-avatar fastfetch in top-level panes large enough for the logo.
# The exported flag skips shells nested inside one, e.g. nvim's :terminal.
function fish_greeting
    set -q REX_BLOCK; and not set -q __rex_greeted; or return
    test $COLUMNS -ge 80 -a $LINES -ge 20; or return
    type -q fastfetch; or return
    set -gx __rex_greeted 1
    fastfetch
end

# In a Rex pane, nvim runs through neopane: windows become Rex panes, pickers Rex floats.
# Options other than -o/-O/-p/-d, and non-terminal stdin, keep plain nvim.
# `set -U NEOPANE_OFF 1` keeps plain nvim everywhere; `set -eU NEOPANE_OFF` restores neopane.
function nvim --wraps nvim
    if set -q REX_BLOCK; and not set -q NEOPANE_OFF; and isatty stdin; and type -q neopane
        and not string match -qr -- '^-(?![oOpd]$)' $argv
        neopane $argv
    else
        command nvim $argv
    end
end

# Divider after command output
function fish_postexec --on-event fish_postexec
    set_color '#394260'
    string repeat -n (tput cols) ─
    set_color normal
end

# Added by OrbStack: command-line tools and integration
# This won't be added again if you remove it.
source ~/.orbstack/shell/init2.fish 2>/dev/null || :

# Added by Android Studio
set -gx ANDROID_HOME $HOME/Library/Android/sdk

set -gx CLAUDE_SUBSCRIPTION_DIRECTSDK_COMMAND /Users/taekwondodev/.local/bin/claude


# Added by Antigravity CLI installer
set -gx PATH "/Users/taekwondodev/.local/bin" $PATH
