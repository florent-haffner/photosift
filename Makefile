# PhotoSift — common tasks. `make help` lists them.

# rustup installed by Homebrew is keg-only: cargo is not on the shell's PATH. Its proxies are added here.
RUST_BIN := $(HOME)/.cargo/bin /opt/homebrew/opt/rustup/bin /usr/local/opt/rustup/bin
empty :=
space := $(empty) $(empty)
export PATH := $(subst $(space),:,$(RUST_BIN)):$(PATH)
CARGO ?= $(firstword $(wildcard $(addsuffix /cargo,$(RUST_BIN))) cargo)
FEATURES ?=

.DEFAULT_GOAL := help
.PHONY: help run check fmt fmt-check lint test test-gpu bundle install release-macos model status calibrate samples \
        screenshots ci push clean

help: ## List the tasks
	@awk 'BEGIN {FS = ":.*##"} /^[a-zA-Z_-]+:.*##/ {printf "  \033[36m%-12s\033[0m %s\n", $$1, $$2}' $(MAKEFILE_LIST)

run: ## Start the desktop app (release build)
	$(CARGO) run --release -p photosift-app $(if $(FEATURES),--features $(FEATURES))

check: fmt-check lint test ## Formatting, clippy without warnings, tests (no Claude call, no model download)

fmt: ## Format the Rust code
	$(CARGO) fmt --all

fmt-check:
	$(CARGO) fmt --all --check

lint:
	$(CARGO) clippy --workspace --all-targets -- -D warnings
	$(CARGO) clippy -p photosift-core --all-targets --no-default-features -- -D warnings

test:
	$(CARGO) test --workspace

test-gpu: model ## Also check SigLIP on this machine's GPU against the reference model
	$(CARGO) test --release -p photosift-core --features webgpu -- --ignored siglip

bundle: ## Installers of this system in target/release/packages (.app + .dmg / .deb + AppImage / setup .exe)
	PATH="$(PATH)" scripts/package.sh $(FEATURES)

install: bundle ## macOS: copy PhotoSift.app to /Applications (elsewhere: run the installer from target/release/packages)
ifeq ($(shell uname),Darwin)
	ditto target/release/packages/PhotoSift.app /Applications/PhotoSift.app
	@echo "PhotoSift.app is in /Applications"
else
	@echo "Installers are in target/release/packages/"
endif

release-macos: ## macOS: build the .dmg of a tag (TAG=, default: the version), upload and publish with UPLOAD=1
	scripts/release_macos.sh $(TAG) $(if $(UPLOAD),--upload)

model: ## Download the local image model (SigLIP fp16, ~190 MB, once)
	$(CARGO) run --release -p photosift-cli -- model

status: ## Claude sign-in, local model, GPU, ffmpeg
	$(CARGO) run --release -p photosift-cli -- status

calibrate: ## Measure the local pre-sorting against Claude: make calibrate DIR=~/Pictures/... [N=1500]
	$(CARGO) run --release -p photosift-cli -- calibrate "$(DIR)" --sample $(or $(N),1500)

samples: ## Download a freely licensed test library into ./samples (Openverse + raw.pixls.us)
	python3 scripts/fetch_samples.py

screenshots: ## Regenerate docs/screenshots from a real cleanup of ./samples (the app captures its own window)
	$(CARGO) build --release -p photosift-cli -p photosift-app
	scripts/screenshots.sh

ci: ## Run the GitHub CI on the current branch (checks + installers for Linux and Windows), then `gh run watch`
	gh workflow run ci.yml --ref $$(git branch --show-current)

push: ## Push the current branch
	git push -u origin $$(git branch --show-current)

clean: ## Remove the build outputs (target/); photos, catalogs and backups are not touched
	$(CARGO) clean
