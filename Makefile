.DEFAULT_GOAL := help

.PHONY: help all build build-release check fmt fmt-check clippy lint test audit ci \
        run list examples demo install uninstall install-cargo uninstall-cargo version clean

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
	$(CARGO) build

build-release: ## Build in release mode
	$(CARGO) build --release

check: ## Type-check without producing binaries
	$(CARGO) check --all-targets

# ── Format ────────────────────────────────────────────────────────────────────

fmt: ## Format Rust code
	$(CARGO) fmt --all

fmt-check: ## Check Rust formatting
	$(CARGO) fmt --all --check

# ── Lint ──────────────────────────────────────────────────────────────────────

clippy: ## Run Clippy across all targets
	$(CARGO) clippy --all-targets -- -D warnings

lint: fmt-check clippy ## Run formatting check and Clippy

# ── Test ──────────────────────────────────────────────────────────────────────

test: ## Run tests
	$(CARGO) test

# ── Dependency checks ─────────────────────────────────────────────────────────

audit: ## Audit dependencies for security advisories
	cargo audit

# ── CI gate ───────────────────────────────────────────────────────────────────

ci: lint test ## Run full CI check (lint, test)

# ── Labels ────────────────────────────────────────────────────────────────────

run: ## Render CONFIG (default: peelbit.toml or peelbit.lua)
	$(CARGO) run --release --quiet -- $(CONFIG)

list: ## List label presets and pixel icons
	$(CARGO) run --release --quiet -- --list

examples: build-release ## Render every example into out/<name>
	@for f in $(EXAMPLES); do \
	    name=$$(basename $${f%.*}); \
	    echo "$$f -> out/$$name"; \
	    $(BIN) "$$f" -o "out/$$name" >/dev/null || exit 1; \
	done

demo: build-release ## Regenerate the README demo images
	$(BIN) examples/keyboard.toml -o target/demo/keyboard >/dev/null
	$(BIN) examples/cables.toml -o target/demo/cables >/dev/null
	$(BIN) demo/codes.toml -o target/demo/codes >/dev/null
	cp target/demo/keyboard/preview.png demo/keyboard.png
	cp target/demo/cables/preview.png demo/cables.png
	cp target/demo/codes/preview.png demo/codes.png

# ── Install / Uninstall ───────────────────────────────────────────────────────

install: build-release ## Install peelbit into PREFIX/bin (default ~/.local/bin)
	install -Dm755 $(BIN) "$(DESTDIR)$(PREFIX)/bin/peelbit"

uninstall: ## Remove peelbit from PREFIX/bin
	rm -f "$(DESTDIR)$(PREFIX)/bin/peelbit"

install-cargo: ## Install peelbit with cargo into ~/.cargo/bin
	$(CARGO) install --locked --path .

uninstall-cargo: ## Remove the cargo-installed peelbit
	$(CARGO) uninstall peelbit

# ── Misc ──────────────────────────────────────────────────────────────────────

version: ## Print the package version
	@echo $(VERSION)

clean: ## Remove build artifacts and rendered labels
	$(CARGO) clean
	rm -rf out
