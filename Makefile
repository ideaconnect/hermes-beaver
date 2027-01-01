# Build locally, deploy to the host named in secrets/deploy.env (gitignored).
-include secrets/deploy.env

BIN   := target/release/hermes-beaver
STAGE := /tmp/hermes-beaver-deploy
SSH   := ssh -o BatchMode=yes

.PHONY: build test lint demo demo-web deploy deploy-local check-env check-user desktop desktop-test \
	desktop-image desktop-rpm desktop-test-fedora android-apk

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

# The desktop app in a Fedora container (desktop/fedora/): any Linux host with Docker, no
# WebKitGTK headers needed. FEDORA: the oldest release the RPM must install on. The image and
# the volume hermes-beaver-desktop-fedora$(FEDORA) (Cargo's cache) are reused between runs.
FEDORA ?= 44
DESKTOP_IMAGE := hermes-beaver-desktop-fedora$(FEDORA)
DESKTOP_RUN = docker run --rm -v "$(CURDIR)":/src:ro -v $(DESKTOP_IMAGE):/build

desktop-image:
	docker build -t $(DESKTOP_IMAGE) --build-arg FEDORA=$(FEDORA) \
		-f desktop/fedora/Containerfile desktop/fedora

# The RPM, into desktop/dist/.
desktop-rpm: desktop-image
	mkdir -p desktop/dist
	$(DESKTOP_RUN) -v "$(CURDIR)/desktop/dist":/out -e OUT_OWNER=$$(id -u):$$(id -g) \
		$(DESKTOP_IMAGE) rpm

# desktop-test against Fedora's WebKitGTK, for hosts without its headers.
desktop-test-fedora: desktop-image
	$(DESKTOP_RUN) $(DESKTOP_IMAGE) test

# The Android app, a signed APK into desktop/dist/. Needs the Android SDK with an NDK, a JDK,
# the Tauri CLI and the Rust targets (README, Android app). The signing key is made once, in
# secrets/: keep a copy, because Android only updates an app signed with the same key.
# ANDROID_TARGETS: aarch64 for phones and tablets, x86_64 for the emulator.
ANDROID_TARGETS ?= aarch64
export ANDROID_HOME ?= $(HOME)/Android/Sdk
export NDK_HOME ?= $(lastword $(sort $(wildcard $(ANDROID_HOME)/ndk/*)))
APK := desktop/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk

secrets/android.jks:
	@mkdir -p secrets
	@umask 077; pass=$$(openssl rand -hex 24); echo "password=$$pass" > secrets/android.properties; \
	PASS=$$pass keytool -genkeypair -keystore $@ -storetype PKCS12 -storepass:env PASS -alias hermes-beaver \
		-keyalg RSA -keysize 3072 -validity 20000 -dname "CN=hermes-beaver"
	@echo "made the signing key $@ (password in secrets/android.properties): keep a copy of both"

android-apk: secrets/android.jks
	cd desktop && cargo tauri android build --ci --apk --target $(ANDROID_TARGETS)
	mkdir -p desktop/dist
	cp $(APK) desktop/dist/hermes-beaver.apk
	@echo "Built desktop/dist/hermes-beaver.apk; install it with: adb install -r desktop/dist/hermes-beaver.apk"

demo:
	cargo run --release -- demo

# The web view on made-up data: open http://127.0.0.1:8788/
demo-web:
	cargo run --release -- web --demo

check-env:
	@test -n "$(DEPLOY_HOST)" -a -n "$(DEPLOY_USER)" || { echo "Missing secrets/deploy.env: cp -r secrets.example/. secrets"; exit 1; }

check-user:
	@test -n "$(DEPLOY_USER)" || { echo "Missing DEPLOY_USER in secrets/deploy.env: cp -r secrets.example/. secrets"; exit 1; }

deploy: check-env build
	$(SSH) $(DEPLOY_HOST) "rm -rf $(STAGE) && mkdir -m 700 $(STAGE)"
	scp -q $(BIN) deploy/* $(DEPLOY_HOST):$(STAGE)/
	@if [ -f secrets/config.toml ]; then scp -q secrets/config.toml $(DEPLOY_HOST):$(STAGE)/config.toml; fi
	@if [ -f secrets/sway.conf ]; then scp -q secrets/sway.conf $(DEPLOY_HOST):$(STAGE)/sway-host.conf; fi
	@if [ -d secrets/avatars ]; then scp -q -r secrets/avatars $(DEPLOY_HOST):$(STAGE)/avatars; fi
	$(SSH) $(DEPLOY_HOST) "DEPLOY_USER=$(DEPLOY_USER) DEPLOY_KIOSK=$(or $(DEPLOY_KIOSK),yes) bash $(STAGE)/install.sh $(STAGE) && rm -rf $(STAGE)"

# The same as deploy, onto the machine you build on (no SSH; install.sh runs through sudo).
deploy-local: check-user build
	@set -e; stage=$$(mktemp -d); trap 'rm -rf "$$stage"' EXIT; \
	cp $(BIN) deploy/* "$$stage"/; \
	if [ -f secrets/config.toml ]; then cp secrets/config.toml "$$stage"/config.toml; fi; \
	if [ -f secrets/sway.conf ]; then cp secrets/sway.conf "$$stage"/sway-host.conf; fi; \
	if [ -d secrets/avatars ]; then cp -r secrets/avatars "$$stage"/avatars; fi; \
	sudo DEPLOY_USER=$(DEPLOY_USER) DEPLOY_KIOSK=$(or $(DEPLOY_KIOSK),yes) bash "$$stage"/install.sh "$$stage"
