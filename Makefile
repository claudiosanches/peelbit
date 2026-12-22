.DEFAULT_GOAL := help

.PHONY: help all build build-release check fmt fmt-check clippy lint test audit deny ci \
        run list examples demo install uninstall install-skill install-cargo uninstall-cargo \
        version release publish-check publish clean

CARGO   ?= cargo
PREFIX  ?= $(HOME)/.local
DESTDIR ?=

# Config for `make run`. Empty means peelbit.toml or peelbit.lua in this folder.
CONFIG ?=

EXAMPLES := $(wildcard examples/*.toml examples/*.lua)
BIN      := target/release/peelbit

VERSION ?= $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)

# ── Help ──────────────────────────────────────────────────────────────────────

help: ## List available targets
	@grep -E '^[a-z-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-16s %s\n", $$1, $$2}'

# ── Build ─────────────────────────────────────────────────────────────────────

all: build

build: ## Build in debug mode
	$(CARGO) build --workspace

build-release: ## Build in release mode
	$(CARGO) build --release -p peelbit

check: ## Type-check without producing binaries
	$(CARGO) check --workspace --all-targets

# ── Format ────────────────────────────────────────────────────────────────────

fmt: ## Format Rust code
	$(CARGO) fmt --all

fmt-check: ## Check Rust formatting
	$(CARGO) fmt --all --check

# ── Lint ──────────────────────────────────────────────────────────────────────

clippy: ## Run Clippy across all targets
	$(CARGO) clippy --workspace --all-targets -- -D warnings

lint: fmt-check clippy ## Run formatting check and Clippy

# ── Test ──────────────────────────────────────────────────────────────────────

test: ## Run tests
	$(CARGO) test --workspace

# ── Dependency checks ─────────────────────────────────────────────────────────

audit: ## Audit dependencies for security advisories
	cargo audit

deny: ## Check advisories, licenses, bans and sources with cargo-deny
	cargo deny check

# ── CI gate ───────────────────────────────────────────────────────────────────

ci: lint test ## Run full CI check (lint, test)

# ── Labels ────────────────────────────────────────────────────────────────────

run: ## Render CONFIG (default: peelbit.toml or peelbit.lua)
	$(CARGO) run --release --quiet -p peelbit -- $(CONFIG)

list: ## List label presets and pixel icons
	$(CARGO) run --release --quiet -p peelbit -- --list

examples: build-release ## Render every example into out/<name>
	@for f in $(EXAMPLES); do \
	    name=$$(basename $${f%.*}); \
	    echo "$$f -> out/$$name"; \
	    $(BIN) "$$f" -o "out/$$name" >/dev/null || exit 1; \
	done

demo: build-release ## Regenerate the preview images in demo/ for every example
	@for f in $(EXAMPLES) demo/codes.toml; do \
	    name=$$(basename $${f%.*}); \
	    echo "$$f -> demo/$$name.png"; \
	    $(BIN) "$$f" -o "target/demo/$$name" >/dev/null || exit 1; \
	    cp "target/demo/$$name/preview.png" "demo/$$name.png"; \
	done

# ── Install / Uninstall ───────────────────────────────────────────────────────

SHARE := $(DESTDIR)$(PREFIX)/share

install: build-release ## Install peelbit, its man page and completions into PREFIX (default ~/.local)
	install -Dm755 $(BIN) "$(DESTDIR)$(PREFIX)/bin/peelbit"
	mkdir -p target/share
	$(BIN) --man > target/share/peelbit.1
	$(BIN) --completions bash > target/share/peelbit.bash
	$(BIN) --completions zsh > target/share/_peelbit
	$(BIN) --completions fish > target/share/peelbit.fish
	install -Dm644 target/share/peelbit.1 "$(SHARE)/man/man1/peelbit.1"
	install -Dm644 target/share/peelbit.bash "$(SHARE)/bash-completion/completions/peelbit"
	install -Dm644 target/share/_peelbit "$(SHARE)/zsh/site-functions/_peelbit"
	install -Dm644 target/share/peelbit.fish "$(SHARE)/fish/vendor_completions.d/peelbit.fish"

uninstall: ## Remove what install put into PREFIX
	rm -f "$(DESTDIR)$(PREFIX)/bin/peelbit" "$(SHARE)/man/man1/peelbit.1" \
	    "$(SHARE)/bash-completion/completions/peelbit" "$(SHARE)/zsh/site-functions/_peelbit" \
	    "$(SHARE)/fish/vendor_completions.d/peelbit.fish"

# Where install-skill puts the skill for Claude Code.
SKILL_DIR ?= $(HOME)/.claude/skills/labels

install-skill: ## Install the AI assistant skill into SKILL_DIR (default ~/.claude/skills/labels)
	install -Dm644 crates/peelbit/assets/skill.md "$(SKILL_DIR)/SKILL.md"

install-cargo: ## Install peelbit with cargo into ~/.cargo/bin
	$(CARGO) install --locked --path crates/peelbit

uninstall-cargo: ## Remove the cargo-installed peelbit
	$(CARGO) uninstall peelbit

# ── Misc ──────────────────────────────────────────────────────────────────────

version: ## Print the package version
	@echo $(VERSION)

release: ## Release VERSION (default: Cargo.toml's): date the changelog, set the version, commit and tag
	scripts/release.sh $(VERSION)

publish-check: ## Check that every crate packages and builds for crates.io, without uploading
	$(CARGO) publish --workspace --dry-run

publish: ## Publish every crate to crates.io from the release tag (after make release and cargo login)
	@[ "$$(git describe --exact-match --tags HEAD 2>/dev/null)" = "v$(VERSION)" ] || \
		{ echo "publish: HEAD is not tagged v$(VERSION), run make release first" >&2; exit 1; }
	$(CARGO) publish --workspace

clean: ## Remove build artifacts and rendered labels
	$(CARGO) clean
	rm -rf out
