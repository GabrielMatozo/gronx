#!/usr/bin/env bash
# install-shell-support.sh — install gronx shell completions and the man page.
#
# Detects the current shell (or the one given via SHELL=...) and copies the
# pre-generated completion files from ../completions into the location each
# shell reads at startup. If run as root it uses the system-wide path;
# otherwise it installs to the user-local directory.
#
# Usage:
#   ./scripts/install-shell-support.sh            # auto-detect shell
#   SHELL=zsh ./scripts/install-shell-support.sh  # install a specific shell
#   ./scripts/install-shell-support.sh --man      # only install the man page
#   ./scripts/install-shell-support.sh --all      # completions + man (default)
#
# Options:
#   -h, --help    show this help and exit
#   --man         install only the man page
#   --completions install only shell completions
#   --user        force user-local install (default for non-root)
#   --system      force system-wide install (default for root)
#
# Exit: 0 on success, 1 on failure, 2 on unsupported shell.
set -euo pipefail

repo_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
completions_dir="$repo_dir/completions"
man_page="$repo_dir/man/gronx.1"

# Preferred install roots (overridable via env).
XDG_DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"

usage() {
    sed -n '2,22p' "$0" | sed 's/^# \{0,1\}//'
    exit "${1:-0}"
}

mode="all"
install_root=""
case "${1:-}" in
    -h|--help) usage 0 ;;
    --man) mode="man" ;;
    --completions) mode="completions" ;;
    --user) install_root="user" ;;
    --system) install_root="system" ;;
esac
if [ -z "$install_root" ]; then
    if [ "$(id -u)" -eq 0 ]; then install_root="system"; else install_root="user"; fi
fi

# Resolve the shell to install for: SHELL env wins, else $SHELL, else getent.
shell="$(basename "${SHELL:-}")"
if [ -z "$shell" ]; then
    if command -v getent >/dev/null 2>&1; then
        shell="$(basename "$(getent passwd "$(id -u)" | cut -d: -f7)")"
    else
        shell="bash"
    fi
fi

install_completions() {
    local sh="$1"
    local dest
    case "$sh" in
        bash)
            if [ "$install_root" = "system" ]; then
                dest="${BASH_COMPLETION_DIR:-/usr/share/bash-completion/completions}"
            else
                dest="$XDG_DATA_HOME/bash-completion/completions"
            fi
            install -Dm644 "$completions_dir/gronx.bash" "$dest/gronx"
            ;;
        zsh)
            if [ "$install_root" = "system" ]; then
                dest="/usr/local/share/zsh/site-functions"
            else
                dest="$XDG_DATA_HOME/zsh/site-functions"
            fi
            install -Dm644 "$completions_dir/_gronx" "$dest/_gronx"
            ;;
        fish)
            if [ "$install_root" = "system" ]; then
                dest="/usr/share/fish/vendor_completions.d"
            else
                dest="$XDG_DATA_HOME/fish/vendor_completions.d"
            fi
            install -Dm644 "$completions_dir/gronx.fish" "$dest/gronx.fish"
            ;;
        powershell|pwsh)
            if [ "$install_root" = "system" ]; then
                dest="/usr/local/share/powershell/Scripts"
            else
                dest="$XDG_DATA_HOME/powershell/Scripts"
            fi
            install -Dm644 "$completions_dir/gronx.ps1" "$dest/gronx.ps1"
            echo "  powershell: add to your profile:" >&2
            echo "    Import-Module '$dest/gronx.ps1'" >&2
            ;;
        elvish)
            if [ "$install_root" = "system" ]; then
                dest="/usr/share/elvish/lib"
            else
                dest="${XDG_CONFIG_HOME:-$HOME/.config}/elvish/lib"
            fi
            install -Dm644 "$completions_dir/gronx.elv" "$dest/gronx.elv"
            ;;
        *)
            echo "install-shell-support: unsupported shell '$sh'" >&2
            exit 2
            ;;
    esac
    echo "  installed completions for $sh -> $dest"
}

install_man() {
    local dest
    if [ "$install_root" = "system" ]; then
        dest="/usr/share/man/man1"
    else
        dest="$XDG_DATA_HOME/man/man1"
    fi
    if [ -n "${MANPATH:-}" ]; then dest="$MANPATH/man1"; fi
    install -Dm644 "$man_page" "$dest/gronx.1"
    echo "  installed man page -> $dest/gronx.1"
}

echo "gronx install-shell-support ($install_root):"

if [ "$mode" = "all" ] || [ "$mode" = "completions" ]; then
    install_completions "$shell"
fi
if [ "$mode" = "all" ] || [ "$mode" = "man" ]; then
    install_man
fi

echo "Done."
