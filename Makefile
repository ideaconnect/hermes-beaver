# Build locally, deploy to the host named in secrets/deploy.env (gitignored).
-include secrets/deploy.env

BIN   := target/release/hermes-beaver
STAGE := /tmp/hermes-beaver-deploy
SSH   := ssh -o BatchMode=yes

.PHONY: build test lint demo demo-web deploy check-env desktop desktop-test desktop-rpm

build:
	cargo build --release

test:
	cargo test

lint:
	cargo fmt --check
	cargo clippy --all-targets -- -D warnings

# The desktop app (desktop/, a crate of its own; needs the WebKitGTK headers on Linux).
desktop:
	cd desktop && cargo build --release

desktop-test:
	cd desktop && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test

# The desktop app's RPM for Fedora, built in a Fedora container (desktop/fedora/), into
# desktop/dist/. FEDORA: the oldest release it must install on.
FEDORA ?= 44
desktop-rpm:
	docker build -t hermes-beaver-desktop-fedora$(FEDORA) --build-arg FEDORA=$(FEDORA) \
		-f desktop/fedora/Containerfile desktop/fedora
	mkdir -p desktop/dist
	docker run --rm -v "$(CURDIR)":/src:ro -v "$(CURDIR)/desktop/dist":/out \
		-v hermes-beaver-desktop-fedora$(FEDORA):/build -e OUT_OWNER=$$(id -u):$$(id -g) \
		hermes-beaver-desktop-fedora$(FEDORA)

demo:
	cargo run --release -- demo

# The web view on made-up data: open http://127.0.0.1:8788/
demo-web:
	cargo run --release -- web --demo

check-env:
	@test -n "$(DEPLOY_HOST)" -a -n "$(DEPLOY_USER)" || { echo "Missing secrets/deploy.env: cp -r secrets.example secrets"; exit 1; }

deploy: check-env build
	$(SSH) $(DEPLOY_HOST) "rm -rf $(STAGE) && mkdir -m 700 $(STAGE)"
	scp -q $(BIN) deploy/* $(DEPLOY_HOST):$(STAGE)/
	@if [ -f secrets/config.toml ]; then scp -q secrets/config.toml $(DEPLOY_HOST):$(STAGE)/config.toml; fi
	@if [ -f secrets/sway.conf ]; then scp -q secrets/sway.conf $(DEPLOY_HOST):$(STAGE)/sway-host.conf; fi
	@if [ -d secrets/avatars ]; then scp -q -r secrets/avatars $(DEPLOY_HOST):$(STAGE)/avatars; fi
	$(SSH) $(DEPLOY_HOST) "DEPLOY_USER=$(DEPLOY_USER) DEPLOY_KIOSK=$(or $(DEPLOY_KIOSK),yes) bash $(STAGE)/install.sh $(STAGE) && rm -rf $(STAGE)"
