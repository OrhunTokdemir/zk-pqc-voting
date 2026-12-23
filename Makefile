# SPDX-License-Identifier: MIT OR Apache-2.0
#
# `make help` lists the targets. Targets marked (ask) are confirmed first: by the target itself and, for
# AI coding tools, by .claude/settings.json.

SHELL := bash
.SHELLFLAGS := -eu -o pipefail -c
.DEFAULT_GOAL := help
MAKEFLAGS += --no-print-directory

export PATH := $(HOME)/.local/bin:$(PATH)

.PHONY: help hooks install-tools keys-dev wallets-migrate setup-ui dev db-up db-down db-reset metrics-up metrics-down doctor deploy-contracts \
        test test-rust test-node test-db test-heavy test-chain test-aggregator test-arweave e2e e2e-web e2e-admin demo panel e2e-turbo-dev e2e-sepolia e2e-arweave-mainnet estimate-sepolia turbo-dev-topup bench bench-heavy report report-paper reports-pack reports-unpack forge-test lint fmt-check clippy wasm wasm-pkg wasm-test voter-web verifier-web admin-web browser-test browser-measure deny \
        licenses check-workflows ci-local disk-check clean-debug

help: ## List the targets
	@grep -E '^[a-z][a-z0-9-]*:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{ printf "  %-17s %s\n", $$1, $$2 }'

# --- Setup ---------------------------------------------------------------------------------------------

hooks: ## Use the repo's git hooks (commit-msg; pre-commit and pre-push with gitleaks)
	git config core.hooksPath scripts/git-hooks
	@echo "git hooks: scripts/git-hooks"

install-tools: ## Install pinned gitleaks, actionlint, zizmor, cargo-deny, wasm-bindgen (SHA-256 checked, ~/.local/bin)
	scripts/install-tools

keys-dev: ## Development secrets under secrets/dev/ (mode 600; asks before replacing)
	node scripts/keys-dev.mjs

wallets-migrate: ## Move wallet keys from .env lines to 0600 files under secrets/wallets/ (asks first; prints no value)
	node scripts/wallets-migrate.mjs

setup-ui: ## Enter secrets in a local page (127.0.0.1 only; prints a one-use link); saved secrets are never shown
	node apps/setup-ui/src/main.mjs

# --- Local stack ---------------------------------------------------------------------------------------

dev: ## Postgres (Docker) + Anvil + ArLocal; Ctrl+C stops everything
	scripts/dev

db-up: ## Start Postgres only
	scripts/dev db-up

db-down: ## Stop and remove the Postgres container (data volume kept)
	scripts/dev db-down

db-reset: ## (ask) Delete the Postgres volume and initialise it again
	scripts/dev db-reset

metrics-up: ## Prometheus + Grafana (Docker, 127.0.0.1 only) over the services' /metrics
	scripts/dev metrics-up

metrics-down: ## Stop and remove Prometheus and Grafana (Prometheus's data volume kept)
	scripts/dev metrics-down

doctor: ## (ask on first run) Secret status and public addresses; never prints values
	node scripts/doctor.mjs $(if $(BALANCE),--balance,)

# ARGS, e.g. ARGS="--network sepolia". Mainnet needs --budget and --max-gas-price and is run by the owner only.
deploy-contracts: ## (ask before Sepolia; mainnet: owner only) Deploy contracts/ with forge script; budget checked
	node scripts/deploy-contracts.mjs $(ARGS)

# --- Disk ----------------------------------------------------------------------------------------------

# Cargo keeps a separate debug build for every dependency/feature set and never removes the old ones; over
# the phases target/ grew to 221 GB and a full disk broke `make ci-local` halfway (docs/decisions.md, Faz 7,
# "Disk"). The build targets below stop early when less than MIN_FREE_GB is free where target/ lives. Not
# in CI: its runners start empty and have less room than this.
MIN_FREE_GB ?= 40

disk-check: ## Stop early when less than MIN_FREE_GB (default 40) is free for target/
	@if [[ -z "$${CI:-}" ]]; then \
	  mkdir -p target; \
	  free=$$(df -Pk target | awk 'NR == 2 { print int($$4 / 1048576) }'); \
	  if (( free < $(MIN_FREE_GB) )); then \
	    echo "disk-check: only $$free GB free for target/ (need $(MIN_FREE_GB)); old debug builds pile up there." >&2; \
	    echo "  Free space with 'make clean-debug' (asks first), or lower the limit: make <target> MIN_FREE_GB=20" >&2; \
	    exit 1; \
	  fi; \
	fi

# Removes only target/debug (`cargo clean --profile dev`); release and AVX2 (x86-64-v3) builds stay.
clean-debug: ## (ask) Delete target/debug, the debug build output; the next build starts from scratch
	@[[ -t 0 ]] || { echo "clean-debug deletes target/debug; run it from a terminal to confirm" >&2; exit 1; }
	@read -r -p "This DELETES target/debug (the debug build output; rebuilt on the next build). Type 'clean' to continue: " a; \
	  [[ "$$a" == "clean" ]] || { echo "cancelled" >&2; exit 1; }
	cargo clean --profile dev

# --- Checks --------------------------------------------------------------------------------------------

test: test-rust test-node ## Rust and Node tests

test-rust: disk-check
	cargo test --workspace --locked

test-node:
	npm test

# The database tests are #[ignore]d so that `make test` needs no Docker; each runs in its own schema of the
# development database and leaves the data in `public` alone.
test-db: disk-check ## PostgreSQL tests: migrations, job queue, uniqueness, roles, e-Devlet mock, voting server, admin API and CLI (starts Postgres)
	scripts/dev db-up
	cargo test --locked -p zk-pqc-voting-db -p zk-pqc-voting-edevlet-mock \
		-p zk-pqc-voting-voting-server -p zk-pqc-voting-verifier-worker \
		-p zk-pqc-voting-admin-api -p zk-pqc-voting-admin-cli -- --ignored

# Like the database tests, the chain tests are #[ignore]d so that `make test` needs no Foundry; each starts its
# own Anvil on a free port (osaka and amsterdam rules) and deploys from Foundry's build output.
test-chain: disk-check ## Chain: write/read back on local Anvils, resume, budget and mainnet guards, fork preview (needs Foundry)
	cd contracts && forge build
	cargo test --locked -p zk-pqc-voting-chain --test anvil -p zk-pqc-voting-aggregator --test chain_cli -- --ignored

# The aggregator's queue loop on Postgres and a local Anvil: 8 fake voters' real ballot proofs aggregated
# (two groups and a merge), verified, signed, written to the chain and read back. Release build (the
# recursion circuits are unusably slow unoptimized), ~3 GB RAM, a few minutes.
test-aggregator: disk-check ## Aggregator loop: aggregate, verify, sign, Anvil write/read back, Arweave item (release; Postgres + Foundry)
	scripts/dev db-up
	cd contracts && forge build
	cargo test --locked --release -p zk-pqc-voting-aggregator --test worker -- --ignored --test-threads 1

# The writer's test starts its own ArLocal on a free port (tools/arlocal must be installed:
# npm --prefix tools/arlocal ci --allow-git=all) and works in its own schema of the voting database.
test-arweave: ## Arweave writer on Postgres + its own ArLocal: byte-identical read-back, one upload per job, tampering refused
	scripts/dev db-up
	ZKV_TEST_ARWEAVE=1 node --test --test-reporter=spec --test-reporter-destination=stdout \
		--test-reporter=./scripts/test-reporter.mjs \
		--test-reporter-destination=$${NODE_TEST_REPORT:-$${TMPDIR:-/tmp}/zkv-arweave-test-report.jsonl} \
		services/arweave-writer/test/arlocal.integration.test.mjs

# A whole election with devtool's 8 fake voters (the system is for real voters; tests and measurements use
# fake voters from one machine): Postgres, Anvil, ArLocal and every service on this machine, through the
# relay, with one voter of each injection. Public settings of .env.e2e only (.env is never opened); the
# database work happens in the `e2e` schemas. Release build; the report goes to reports/e2e/. Pass devtool
# options with ARGS, e.g. ARGS="--voters 64 --group-size 32".
e2e: disk-check ## Whole election, 8 fake voters through the relay on Anvil + ArLocal; checks + reports/e2e/report.html (PROFILE=babybear8: the BabyBear⁸ profile)
	ZKV_CONFIG=e2e E2E_PROFILE="$(PROFILE)" scripts/e2e $(ARGS)

# The same system, and one more voter who uses the voter application in a browser (the guest). ARGS=--manual
# leaves the browser to you: registration, preparation, ballot and result by hand.
e2e-web: disk-check wasm-pkg voter-web verifier-web ## make e2e plus a voter in a real browser and the verifier page (Playwright; ARGS=--manual: yourself; PROFILE=babybear8)
	ZKV_CONFIG=e2e E2E_PROFILE="$(PROFILE)" E2E_WEB_REPORTERS="$(NODE_TEST_REPORTERS)" scripts/e2e --web $(ARGS)

# One page on this computer (http://127.0.0.1:3004) that runs mock elections with development keys, Anvil and
# ArLocal, and opens the panel and the voter application of the running one. Ctrl-C stops everything.
demo: disk-check wasm-pkg voter-web verifier-web admin-web ## Mock elections from one page in the browser: be the administrator, a voter, or both
	node scripts/demo/server.mjs $(ARGS)

# The same page, panel and voter application driven by Playwright during a whole election.
e2e-admin: disk-check wasm-pkg voter-web verifier-web admin-web ## Whole mock election in a real browser, by one person who is the administration and a voter
	node --test $(NODE_TEST_REPORTERS) scripts/demo/demo.e2e.mjs

# The OWNER's own run on turbo-dev with their Solana devnet key from .env (ARWEAVE_PROFILE=turbo-dev,
# ETH_PROFILE=anvil, APP_ENV=dev, VOTING_DB_SCHEMA and EDEVLET_DB_SCHEMA not `public`). Shows the writer's
# preflight and asks for the word "turbo-dev" on a terminal. Never in CI; AI tools are denied this target.
# The owner's turbo-dev run (docs/decisions.md, "turbo-dev'de kredi alma ve harcama sınırı"): VOTERS=N makes it the
# measurement with N fake voters and its experiment report (PROFILE, BENCH_OUT as in bench); PAID=1 allows paid
# uploads up to 1.5 × the estimate shown before the question.
e2e-turbo-dev: disk-check ## (owner only) The election with its items on turbo-dev (VOTERS=N: measurement, PAID=1: paid uploads); asks first
	E2E_PROFILE="$(PROFILE)" BENCH_OUT="$(BENCH_OUT)" scripts/e2e --turbo-dev \
	  $(if $(VOTERS),--bench $(VOTERS)) $(if $(filter 1,$(PAID)),--allow-paid) $(ARGS)

# What writing an election to Sepolia takes: every write on a local copy of the network (anvil-fork), read-only
# towards the network, no key. VOTERS, PROFILE and NULLIFIERS may be lists (64,256,1024; batch,slots).
estimate-sepolia: disk-check ## Estimate an election's Sepolia writes (gas, SepoliaETH, USD, mainnet) on a local copy; sends nothing
	cd contracts && forge build
	cargo build --locked --release -p zk-pqc-voting-devtool
	target/release/devtool estimate --voters "$(or $(VOTERS),64)" --profile "$(or $(PROFILE),babybear4)" \
	  --nullifiers "$(or $(NULLIFIERS),batch)" $(ARGS)

# The OWNER's own run on Sepolia with their wallet (ETH_PROFILE=sepolia in .env; docs/decisions.md, "Sepolia
# harcama sınırı"). Shows the estimate and the wallet, then asks for the word "sepolia". VOTERS=N makes it the
# measurement with N fake voters and its report; NULLIFIERS=slots the other way of recording the N_e; TURBO=1
# (with ARWEAVE_PROFILE=turbo-dev) also puts the items on turbo-dev, PAID=1 as in e2e-turbo-dev.
e2e-sepolia: disk-check ## (owner only) The election with its result on Sepolia (VOTERS=N, NULLIFIERS=batch|slots, TURBO=1); asks first
	E2E_PROFILE="$(PROFILE)" BENCH_OUT="$(BENCH_OUT)" scripts/e2e --sepolia \
	  $(if $(filter 1,$(TURBO)),--turbo-dev) $(if $(VOTERS),--bench $(VOTERS)) \
	  $(if $(NULLIFIERS),--nullifiers $(NULLIFIERS)) $(if $(filter 1,$(PAID)),--allow-paid) $(ARGS)

# The OWNER's one run whose items go to Arweave mainnet for good, inside Turbo's free tier (docs/decisions.md, "Arweave
# ana ağı koşusu"): the result goes to Sepolia. VOTERS: at most 64, BabyBear⁴. Asks for "sepolia" and "arweave-mainnet".
e2e-arweave-mainnet: disk-check ## (owner only) PERMANENT: a mock election's items on Arweave mainnet, free tier only (VOTERS=N, at most 64); asks first
	E2E_PROFILE="$(PROFILE)" BENCH_OUT="$(BENCH_OUT)" scripts/e2e --sepolia --arweave-mainnet --bench $(or $(VOTERS),64) \
	  $(if $(NULLIFIERS),--nullifiers $(NULLIFIERS))

turbo-dev-topup: ## (owner only) Buy Turbo credits on turbo-dev with SOL=X devnet SOL (at most 1); asks first
	@[[ -n "$(SOL)" ]] || { echo "turbo-dev-topup: give the amount, e.g. make turbo-dev-topup SOL=0.3" >&2; exit 2; }
	node services/arweave-writer/src/main.mjs topup --sol "$(SOL)"

# Measurements (task 7.3): one election with fake voters on this machine, never inside a container, then the
# independent verifier from Anvil and ArLocal alone; the experiment report (run.json, spending.json,
# summary.md, CSV files, SVG charts, report.html) goes to reports/<day>-<eth>-<arweave>-<N>oy-<bb4|bb8>/
# (BENCH_OUT: another folder). Two candidates and 1 % of each injection; ARGS adds devtool options.
bench: disk-check ## Measurement: 64 fake voters (VOTERS=N) on this machine, outside Docker; report under reports/ (PROFILE=babybear8)
	ZKV_CONFIG=e2e E2E_PROFILE="$(PROFILE)" BENCH_OUT="$(BENCH_OUT)" scripts/e2e --bench $(or $(VOTERS),64) $(ARGS)

# The 1,024-voter measurement with the services built for AVX-512 (x86-64-v4; docs/decisions.md, "1.024 oyluk
# ölçümün kapsamı"); BENCH_CPU=x86-64-v3 on a CPU without it. One to two hours, several GB of memory.
bench-heavy: disk-check ## Measurement: 1,024 fake voters, AVX-512 build (BENCH_CPU=x86-64-v3 without it); report under reports/ (PROFILE=babybear8)
	@cpu="$(or $(BENCH_CPU),x86-64-v4)"; \
	if [[ "$$cpu" == x86-64-v4 ]] && ! grep -qw avx512f /proc/cpuinfo; then \
	  echo "bench-heavy: this CPU has no AVX-512; run it with BENCH_CPU=x86-64-v3" >&2; exit 1; fi; \
	RUSTFLAGS="-C target-cpu=$$cpu" ZKV_CONFIG=e2e E2E_PROFILE="$(PROFILE)" BENCH_OUT="$(BENCH_OUT)" \
	  scripts/e2e --bench 1024 $(ARGS)

# The experiment report of a run folder, again: the same folder always gives the same files.
report: ## Experiment report of a run folder (RUN=, default the last e2e/bench run) under reports/<day>-<eth>-<arweave>-<N>oy-<profile>/ (OUT=)
	cargo run --locked -q -p zk-pqc-voting-devtool -- report $(or $(RUN),data/e2e/run) $(if $(OUT),--out $(OUT))

# Markdown tables for the written report: one column per experiment folder under reports/ (make e2e's own
# reports/e2e/ left out), into data/report-paper.md. An experiment folder is one with devtool's summary.json:
# other folders may hold a run.json of another measurement (reports/2026-12-11-stark-profilleri).
report-paper: reports-unpack ## Markdown tables over the experiment reports under reports/ (REPORTS=folders) into data/report-paper.md
	@mkdir -p data
	cargo run --locked -q -p zk-pqc-voting-devtool -- report-paper --out data/report-paper.md \
	  $(or $(REPORTS),$(filter-out reports/e2e,$(patsubst %/summary.json,%,$(wildcard reports/*/summary.json))))

# The raw measurement files (single timings, samples) stay out of git; each report folder's raw.tar.gz holds them.
reports-pack: ## Pack the raw measurement files of reports/ into each folder's raw.tar.gz, and compare (before committing a report)
	node scripts/reports-raw.mjs pack

reports-unpack: ## Put the raw measurement files back from the archives (existing files are kept)
	node scripts/reports-raw.mjs unpack

forge-test: ## Foundry: format check, build and tests of contracts/
	cd contracts && forge fmt --check && forge build && forge test

test-heavy: disk-check ## Recursive aggregation and the BabyBear⁵ trial (release, minutes, ~2.5 GB RAM)
	cargo test --locked --release -p zk-pqc-voting-circuits -p zk-pqc-voting-verifier-cli -p zk-pqc-voting-verify \
	  --features zk-pqc-voting-verify/aggregation,zk-pqc-voting-verify/aws-lc -- --ignored --test-threads 1

lint: fmt-check clippy ## rustfmt, clippy, eslint
	npx --no eslint .

fmt-check:
	cargo fmt --all --check

clippy: disk-check
	cargo clippy --workspace --all-targets --locked -- -D warnings

wasm: ## Build the browser crates for wasm32 (voter proofs; OHTTP and the device's checks; the verifier)
	cargo build --locked -p zk-pqc-voting-wasm --target wasm32-unknown-unknown
	cargo build --locked -p zk-pqc-voting-ohttp -p zk-pqc-voting-api --features zk-pqc-voting-api/libcrux \
		--target wasm32-unknown-unknown
	cargo build --locked -p zk-pqc-voting-verify --features libcrux --target wasm32-unknown-unknown

WASM_OUT := target/wasm32-unknown-unknown/release/zk_pqc_voting_wasm.wasm

# RUSTFLAGS is emptied: a setting for this machine's processor (AVX2 in e2e.yml) means nothing to wasm32.
WASM_VERIFY_OUT := target/wasm32-unknown-unknown/release/zk_pqc_voting_verify_wasm.wasm

wasm-pkg: ## wasm packages: target/wasm-pkg/node (tests), target/wasm-pkg/web (with the worker), target/wasm-pkg/verify (the verifier page)
	@command -v wasm-bindgen >/dev/null || { echo "wasm-bindgen is not installed: make install-tools" >&2; exit 1; }
	RUSTFLAGS= cargo build --locked --release -p zk-pqc-voting-wasm --target wasm32-unknown-unknown
	wasm-bindgen --target nodejs --out-dir target/wasm-pkg/node $(WASM_OUT)
	echo '{ "type": "commonjs" }' > target/wasm-pkg/node/package.json
	wasm-bindgen --target web --out-dir target/wasm-pkg/web $(WASM_OUT)
	cp crates/wasm/js/*.mjs target/wasm-pkg/web/
	RUSTFLAGS= cargo build --locked --release -p zk-pqc-voting-verify-wasm --target wasm32-unknown-unknown
	wasm-bindgen --target web --out-dir target/wasm-pkg/verify $(WASM_VERIFY_OUT)

# Node test runs also write one JSON line per test for the CI job summary (scripts/test-reporter.mjs,
# scripts/test-summary.mjs); locally that goes to a file in the temporary directory (not /dev/null: the
# reporter fsyncs its destination, which /dev/null refuses), CI sets NODE_TEST_REPORT to a file.
NODE_TEST_REPORT ?= $(or $(TMPDIR),/tmp)/zkv-node-test-report.jsonl
NODE_TEST_REPORTERS = --test-reporter=spec --test-reporter-destination=stdout \
                      --test-reporter=./scripts/test-reporter.mjs --test-reporter-destination=$(NODE_TEST_REPORT)

wasm-test: wasm-pkg ## wasm build in Node: the voter's object, both proofs, the public checks; OHTTP builds
	cargo build --locked -p zk-pqc-voting-ohttp -p zk-pqc-voting-api --features zk-pqc-voting-api/libcrux \
		--target wasm32-unknown-unknown
	cargo run --locked -q -p zk-pqc-voting-wasm --example wasm_fixture > target/wasm-pkg/fixture.json
	node --test $(NODE_TEST_REPORTERS) "crates/wasm/test/*.test.mjs"

# The screens as static files in apps/voter-web/out. The settings of an installation (keys, addresses) and the
# wasm core are added by `npm run build -w apps/voter-web`; the browser tests add their own.
voter-web: ## Voter application: static files without settings (Next.js)
	cd apps/voter-web && NEXT_TELEMETRY_DISABLED=1 npx --no next build

# The verifier page as static files in apps/verifier-web/out. Its settings (the administration's key, the gateway and
# the node) and the wasm core are added by `npm run build -w apps/verifier-web`; the browser tests add their own.
verifier-web: ## Verifier page: static files without settings (Next.js)
	cd apps/verifier-web && NEXT_TELEMETRY_DISABLED=1 npx --no next build

# The panel as static files in apps/admin-web/out, with the headers it must be served under (headers.json).
# `admin-cli panel` serves them on the administration's own computer; they hold no setting and no secret.
admin-web: ## Administration panel: static files for `admin-cli panel` (Next.js)
	npm run build -w apps/admin-web

# The real panel, with the settings of admin-cli and the administration's key. It asks for the password on this
# terminal and then opens the browser.
panel: admin-web ## Open the administration panel on this computer (real elections; asks for the key's password)
	cargo build --release --locked -p zk-pqc-voting-admin-cli
	target/release/admin-cli $(ARGS) panel --open

# The web applications in a real browser (docs/TESTS.md). The voter application: the core with its worker,
# WebCrypto and IndexedDB, then the screens, against in-memory services with public test keys. The panel: its
# screens against a fake of admin-cli's local server. The verifier page: against an election's public records
# in memory (an Arweave gateway and an Ethereum node, no service). The files run one after another: in parallel,
# one file's load (the records' proofs at its start) shifted another's timing on CI. BROWSER=firefox picks
# another browser; install them once with `npx playwright install chromium firefox`.
browser-test: wasm-pkg voter-web admin-web verifier-web ## Voter application, panel, verifier, setup and demo pages in a real browser (Playwright): flow, storage, what leaves the device, screens
	cargo build --locked -p zk-pqc-voting-devtool --example voter_fixture
	cargo build --locked -p zk-pqc-voting-verify --features aws-lc --example records_fixture
	node --test --test-concurrency=1 $(NODE_TEST_REPORTERS) "apps/{voter,admin,verifier}-web/browser/*.test.mjs" "apps/setup-ui/browser/*.test.mjs" "scripts/demo/browser/*.test.mjs"

# The simd128 build goes to its own target folder: another RUSTFLAGS value would rebuild everything in
# target/wasm32-unknown-unknown each time.
WASM_SIMD_TARGET := target/wasm-simd
browser-measure: wasm-pkg ## Proof and Argon2id times in Chromium and Firefox, with and without simd128
	CARGO_TARGET_DIR=$(WASM_SIMD_TARGET) RUSTFLAGS="-C target-feature=+simd128" \
		cargo build --locked --release -p zk-pqc-voting-wasm --target wasm32-unknown-unknown
	wasm-bindgen --target web --out-dir target/wasm-pkg/web-simd \
		$(WASM_SIMD_TARGET)/wasm32-unknown-unknown/release/zk_pqc_voting_wasm.wasm
	cargo run --locked -q -p zk-pqc-voting-wasm --example wasm_fixture > target/wasm-pkg/fixture.json
	node apps/voter-web/browser/measure.mjs

# Two passes: the native targets of deny.toml, then the voter's wasm build on its own (why: deny.toml).
deny: ## cargo-deny: licenses, advisories, bans, sources (native targets, then wasm32)
	@command -v cargo-deny >/dev/null || { echo "cargo-deny is not installed: make install-tools" >&2; exit 1; }
	cargo-deny --locked check
	cargo-deny --locked --target wasm32-unknown-unknown check

licenses: ## npm license allowlist
	node scripts/licenses.mjs

check-workflows: ## Workflow rules (docs/decisions.md), actionlint, zizmor
	node scripts/check-workflows.mjs
	@command -v actionlint >/dev/null || { echo "actionlint is not installed: make install-tools" >&2; exit 1; }
	actionlint
	@command -v zizmor >/dev/null || { echo "zizmor is not installed: make install-tools" >&2; exit 1; }
	zizmor --offline --min-severity low .github

ci-local: lint test test-db wasm-test browser-test deny licenses check-workflows ## The CI checks, locally
	@command -v gitleaks >/dev/null || { echo "gitleaks is not installed: make install-tools" >&2; exit 1; }
	gitleaks git --redact --no-banner --log-level warn .
	@echo "ci-local: all checks passed"
