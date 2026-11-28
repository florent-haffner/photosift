# PhotoSift — common tasks. `make help` lists them.

# rustup installed by Homebrew is keg-only: cargo is not on the shell's PATH. Its proxies are added here.
RUST_BIN := $(HOME)/.cargo/bin /opt/homebrew/opt/rustup/bin /usr/local/opt/rustup/bin
empty :=
space := $(empty) $(empty)
export PATH := $(subst $(space),:,$(RUST_BIN)):$(PATH)
CARGO ?= $(firstword $(wildcard $(addsuffix /cargo,$(RUST_BIN))) cargo)
TAURI := npx --yes @tauri-apps/cli@2
FEATURES ?=

.DEFAULT_GOAL := help
.PHONY: help run serve check fmt fmt-check lint test test-gpu bundle install model status calibrate samples \
        screenshots ci push clean

help: ## List the tasks
	@awk 'BEGIN {FS = ":.*##"} /^[a-zA-Z_-]+:.*##/ {printf "  \033[36m%-12s\033[0m %s\n", $$1, $$2}' $(MAKEFILE_LIST)

run: ## Start the desktop app (release build)
	$(CARGO) run --release -p photosift-app $(if $(FEATURES),--features $(FEATURES))

serve: ## The interface in a browser, served from ./web without rebuilding (http://127.0.0.1:8765/?k=dev)
	PHOTOSIFT_WEB_DIR=web $(CARGO) run --release -p photosift-cli -- serve --key dev

check: fmt-check lint test ## Formatting, clippy without warnings, tests (no Claude call, no model download)

fmt: ## Format the Rust code
	$(CARGO) fmt --all

fmt-check:
	$(CARGO) fmt --all --check

lint:
	$(CARGO) clippy --workspace --all-targets -- -D warnings
	$(CARGO) clippy -p photosift-core --all-targets --no-default-features -- -D warnings
	node --check web/app.js

test:
	$(CARGO) test --workspace

test-gpu: model ## Also check SigLIP on this machine's GPU against the reference model
	$(CARGO) test --release -p photosift-core --features webgpu -- --ignored siglip

# The GPU library (WebGPU / Dawn) is added to the installers by app/bundle/<system>.json.
ifeq ($(OS),Windows_NT)
  BUNDLE_OS := windows
else ifeq ($(shell uname),Darwin)
  BUNDLE_OS := macos
else
  BUNDLE_OS := linux
endif

bundle: ## Installable app for this system (.dmg / .msi + .exe / .deb + .AppImage) in target/release/bundle
	cd app && $(TAURI) build --config bundle/$(BUNDLE_OS).json $(if $(FEATURES),--features $(FEATURES))

install: bundle ## macOS: copy PhotoSift.app to /Applications (elsewhere: run the installer from target/release/bundle)
ifeq ($(shell uname),Darwin)
	ditto target/release/bundle/macos/PhotoSift.app /Applications/PhotoSift.app
	@echo "PhotoSift.app is in /Applications"
else
	@echo "Installers are in target/release/bundle/"
endif

model: ## Download the local image model (SigLIP fp16, ~190 MB, once)
	$(CARGO) run --release -p photosift-cli -- model

status: ## Claude sign-in, local model, GPU, ffmpeg
	$(CARGO) run --release -p photosift-cli -- status

calibrate: ## Measure the local pre-sorting against Claude: make calibrate DIR=~/Pictures/... [N=1500]
	$(CARGO) run --release -p photosift-cli -- calibrate "$(DIR)" --sample $(or $(N),1500)

samples: ## Download a freely licensed test library into ./samples (Openverse + raw.pixls.us)
	python3 scripts/fetch_samples.py

screenshots: ## Regenerate docs/screenshots from a real cleanup of ./samples (Playwright + Chrome)
	$(CARGO) build --release -p photosift-cli
	uv run --no-project --with playwright --with pillow python scripts/screenshots.py

ci: ## Run the GitHub CI on the current branch (checks + installers for the three systems), then `gh run watch`
	gh workflow run ci.yml --ref $$(git branch --show-current)

push: ## Push the current branch
	git push -u origin $$(git branch --show-current)

clean: ## Remove the build outputs (target/); photos, catalogs and backups are not touched
	$(CARGO) clean
