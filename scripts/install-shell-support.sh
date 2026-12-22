#!/usr/bin/env bash
# install-shell-support.sh — install gronx shell completions and the man page.
#
# Detects the current shell (or the one given via SHELL=...) and copies the
# pre-generated completion files from ../completions into the location each
# shell reads at startup. Flags can be combined in any order.
#
# Usage:
#   ./scripts/install-shell-support.sh            # auto-detect shell, user or system by uid
#   SHELL=zsh ./scripts/install-shell-support.sh  # install a specific shell
#   ./scripts/install-shell-support.sh --man      # only install the man page
#   ./scripts/install-shell-support.sh --completions --user
#   ./scripts/install-shell-support.sh --all      # completions + man (default)
#
# Options:
#   -h, --help      show this help and exit
#   --man           install only the man page
#   --completions   install only shell completions
#   --all           install completions and man page (default)
#   --user          force user-local install (default for non-root)
#   --system        force system-wide install (requires root; errors otherwise)
#
# Exit: 0 on success, 1 on failure, 2 on usage error or unsupported shell.
set -euo pipefail

repo_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
completions_dir="$repo_dir/completions"
man_page="$repo_dir/man/gronx.1"

# Preferred install roots (overridable via env).
XDG_DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"

usage() {
    cat <<'EOF'
install-shell-support.sh — install gronx shell completions and the man page.

Detects the current shell (or the one given via SHELL=...) and copies the
pre-generated completion files from completions/ into the location each
shell reads at startup. Flags may be combined in any order.

Usage:
  ./scripts/install-shell-support.sh            # completions + man (default)
  SHELL=zsh ./scripts/install-shell-support.sh  # install a specific shell
  ./scripts/install-shell-support.sh --man      # only the man page
  ./scripts/install-shell-support.sh --completions --user

Options:
  -h, --help      show this help and exit
  --man           install only the man page
  --completions   install only shell completions
  --all           install completions and man page (default)
  --user          force user-local install (default for non-root)
  --system        force system-wide install (requires root)

Exit: 0 on success, 1 on failure (incl. --system as non-root),
      2 on usage error or unsupported shell.
EOF
    exit "${1:-0}"
}

mode=""
install_root=""
while [ "$#" -gt 0 ]; do
    case "$1" in
        -h|--help) usage 0 ;;
        --man)
            if [ "$mode" = "completions" ]; then
                echo "install-shell-support: --man conflicts with --completions" >&2
                exit 2
            fi
            mode="man"
            shift
            ;;
        --completions)
            if [ "$mode" = "man" ]; then
                echo "install-shell-support: --completions conflicts with --man" >&2
                exit 2
            fi
            mode="completions"
            shift
            ;;
        --all)
            mode="all"
            shift
            ;;
        --user)
            install_root="user"
            shift
            ;;
        --system)
            install_root="system"
            shift
            ;;
        *)
            echo "install-shell-support: unknown argument '$1' (try --help)" >&2
            exit 2
            ;;
    esac
done
[ -z "$mode" ] && mode="all"

if [ -z "$install_root" ]; then
    if [ "$(id -u)" -eq 0 ]; then install_root="system"; else install_root="user"; fi
fi
if [ "$install_root" = "system" ] && [ "$(id -u)" -ne 0 ]; then
    echo "install-shell-support: --system requires running as root" >&2
    exit 1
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
            ensure_install -Dm644 "$completions_dir/gronx.bash" "$dest/gronx"
            ;;
        zsh)
            if [ "$install_root" = "system" ]; then
                dest="/usr/local/share/zsh/site-functions"
            else
                dest="$XDG_DATA_HOME/zsh/site-functions"
            fi
            ensure_install -Dm644 "$completions_dir/_gronx" "$dest/_gronx"
            ;;
        fish)
            if [ "$install_root" = "system" ]; then
                dest="/usr/share/fish/vendor_completions.d"
            else
                dest="$XDG_DATA_HOME/fish/vendor_completions.d"
            fi
            ensure_install -Dm644 "$completions_dir/gronx.fish" "$dest/gronx.fish"
            ;;
        powershell|pwsh)
            if [ "$install_root" = "system" ]; then
                dest="/usr/local/share/powershell/Scripts"
            else
                dest="$XDG_DATA_HOME/powershell/Scripts"
            fi
            ensure_install -Dm644 "$completions_dir/gronx.ps1" "$dest/gronx.ps1"
            echo "  powershell: add to your profile:" >&2
            echo "    Import-Module '$dest/gronx.ps1'" >&2
            ;;
        elvish)
            if [ "$install_root" = "system" ]; then
                dest="/usr/share/elvish/lib"
            else
                dest="${XDG_CONFIG_HOME:-$HOME/.config}/elvish/lib"
            fi
            ensure_install -Dm644 "$completions_dir/gronx.elv" "$dest/gronx.elv"
            ;;
        *)
            echo "install-shell-support: unsupported shell '$sh'" >&2
            exit 2
            ;;
    esac
    echo "  installed completions for $sh -> $dest"
}

install_man() {
    local dest man_base=""
    if [ "$install_root" = "system" ]; then
        # Use only the FIRST usable component of MANPATH (it is a ':'-separated
        # list; concatenating the whole thing would create literal ':' dirs).
        local mp
        IFS=':' read -ra mp <<< "${MANPATH:-}"
        for man_base in "${mp[@]}"; do
            if [ -n "$man_base" ] && [ "${man_base:0:1}" = "/" ]; then
                break
            fi
            man_base=""
        done
        [ -z "$man_base" ] && man_base="/usr/share/man"
        dest="$man_base/man1"
    else
        dest="$XDG_DATA_HOME/man/man1"
    fi
    ensure_install -Dm644 "$man_page" "$dest/gronx.1"
    echo "  installed man page -> $dest/gronx.1"
}

# Helper to install with -D if supported, otherwise mkdir + install
ensure_install() {
    # Try install -D first; if it fails with "invalid option -- 'D'", fall back to mkdir+install
    if install -Dm644 /dev/null /dev/null 2>/dev/null; then
        install "$@"
    else
        # Check if the error was about -D option
        if install -Dm644 /dev/null /dev/null 2>&1 | grep -q "invalid option -- 'D'"; then
            # Positional args: $1 = mode (-Dm644), $2 = source, $3 = dest.
            local src="$2" dest="$3"
            mkdir -p "$(dirname "$dest")"
            /usr/bin/install -m644 "$src" "$dest"
        else
            # Some other error, propagate it
            install "$@"
        fi
    fi
}

install_man() {
    local dest man_base=""
    if [ "$install_root" = "system" ]; then
        # Use only the FIRST usable component of MANPATH (it is a ':'-separated
        # list; concatenating the whole thing would create literal ':' dirs).
        local mp
        IFS=':' read -ra mp <<< "${MANPATH:-}"
        for man_base in "${mp[@]}"; do
            if [ -n "$man_base" ] && [ "${man_base:0:1}" = "/" ]; then
                break
            fi
            man_base=""
        done
        [ -z "$man_base" ] && man_base="/usr/share/man"
        dest="$man_base/man1"
    else
        dest="$XDG_DATA_HOME/man/man1"
    fi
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
