# SPDX-License-Identifier: MIT OR Apache-2.0
#
# `make help` lists the targets. Targets marked (ask) are confirmed first: by the target itself and, for
# AI coding tools, by .claude/settings.json.

SHELL := bash
.SHELLFLAGS := -eu -o pipefail -c
.DEFAULT_GOAL := help
MAKEFLAGS += --no-print-directory

export PATH := $(HOME)/.local/bin:$(PATH)

.PHONY: help hooks install-tools keys-dev dev db-up db-down db-reset doctor \
        test test-rust test-node lint fmt-check clippy wasm deny licenses check-workflows ci-local

help: ## List the targets
	@grep -E '^[a-z][a-z0-9-]*:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{ printf "  %-17s %s\n", $$1, $$2 }'

# --- Setup ---------------------------------------------------------------------------------------------

hooks: ## Use the repo's git hooks (commit-msg, pre-commit with gitleaks)
	git config core.hooksPath scripts/git-hooks
	@echo "git hooks: scripts/git-hooks"

install-tools: ## Install pinned gitleaks, actionlint, zizmor, cargo-deny (SHA-256 checked, ~/.local/bin)
	scripts/install-tools

keys-dev: ## Development secrets under secrets/dev/ (mode 600; asks before replacing)
	node scripts/keys-dev.mjs

# --- Local stack ---------------------------------------------------------------------------------------

dev: ## Postgres (Docker) + Anvil + ArLocal; Ctrl+C stops everything
	scripts/dev

db-up: ## Start Postgres only
	scripts/dev db-up

db-down: ## Stop and remove the Postgres container (data volume kept)
	scripts/dev db-down

db-reset: ## (ask) Delete the Postgres volume and initialise it again
	scripts/dev db-reset

doctor: ## (ask on first run) Secret status and public addresses; never prints values
	node scripts/doctor.mjs $(if $(BALANCE),--balance,)

# --- Checks --------------------------------------------------------------------------------------------

test: test-rust test-node ## Rust and Node tests

test-rust:
	cargo test --workspace --locked

test-node:
	npm test

lint: fmt-check clippy ## rustfmt, clippy, eslint
	npx --no eslint .

fmt-check:
	cargo fmt --all --check

clippy:
	cargo clippy --workspace --all-targets --locked -- -D warnings

wasm: ## Build the browser crate for wasm32
	cargo build --locked -p zk-pqc-voting-wasm --target wasm32-unknown-unknown

deny: ## cargo-deny: licenses, advisories, bans, sources
	@command -v cargo-deny >/dev/null || { echo "cargo-deny is not installed: make install-tools" >&2; exit 1; }
	cargo-deny --locked check

licenses: ## npm license allowlist
	node scripts/licenses.mjs

check-workflows: ## Workflow rules (docs/decisions.md), actionlint, zizmor
	node scripts/check-workflows.mjs
	@command -v actionlint >/dev/null || { echo "actionlint is not installed: make install-tools" >&2; exit 1; }
	actionlint
	@command -v zizmor >/dev/null || { echo "zizmor is not installed: make install-tools" >&2; exit 1; }
	zizmor --offline --min-severity low .github

ci-local: lint test wasm deny licenses check-workflows ## The CI checks, locally
	@command -v gitleaks >/dev/null || { echo "gitleaks is not installed: make install-tools" >&2; exit 1; }
	gitleaks git --redact --no-banner --log-level warn .
	@echo "ci-local: all checks passed"
