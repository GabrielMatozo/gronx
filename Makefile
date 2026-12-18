# gronx — Makefile for install helpers (completions, man page, wrapper scripts).
#
# The binary itself is installed with `cargo install`. These targets install
# the companion files (shell completions, man page, wrappers) that ship in the
# repo but are not part of the cargo binary.

PREFIX ?= /usr/local
DESTDIR ?=
SBINDIR ?= $(PREFIX)/bin

completion_dir_bash     ?= $(PREFIX)/share/bash-completion/completions
completion_dir_zsh      ?= $(PREFIX)/share/zsh/site-functions
completion_dir_fish     ?= $(PREFIX)/share/fish/vendor_completions.d
completion_dir_powershell?= $(PREFIX)/share/powershell/Scripts
completion_dir_elvish   ?= $(PREFIX)/share/elvish/lib
man_dir                 ?= $(PREFIX)/share/man/man1

.PHONY: install-man install-completions install-wrappers install

# Regenerate the man page from the built binary (requires the `man` feature).
man/gronx.1:
	@command -v cargo >/dev/null 2>&1 || { echo "cargo not found" >&2; exit 1; }
	@cargo build --features completions,man 2>/dev/null
	@mkdir -p man
	@./target/debug/gronx --generate-man > "$@"

install-man: man/gronx.1
	install -Dm644 man/gronx.1 $(DESTDIR)$(man_dir)/gronx.1
	@echo "installed man page -> $(DESTDIR)$(man_dir)/gronx.1"

install-completions:
	install -Dm644 completions/gronx.bash $(DESTDIR)$(completion_dir_bash)/gronx
	install -Dm644 completions/_gronx      $(DESTDIR)$(completion_dir_zsh)/_gronx
	install -Dm644 completions/gronx.fish  $(DESTDIR)$(completion_dir_fish)/gronx.fish
	install -Dm644 completions/gronx.ps1   $(DESTDIR)$(completion_dir_powershell)/gronx.ps1
	install -Dm644 completions/gronx.elv   $(DESTDIR)$(completion_dir_elvish)/gronx.elv
	@echo "installed completions -> $(DESTDIR)$(PREFIX)/share/{bash-completion,zsh,fish,powershell,elvish}"

install-wrappers:
	install -d $(DESTDIR)$(SBINDIR)
	install -m755 scripts/gronx-to-csv scripts/gronx-to-yaml scripts/gronx-to-toml \
		scripts/gronx-diff scripts/gronx-validate scripts/gronx-jq \
		$(DESTDIR)$(SBINDIR)/
	@echo "installed wrappers -> $(DESTDIR)$(SBINDIR)"

install: install-man install-completions install-wrappers
	@echo "gronx companion files installed."
