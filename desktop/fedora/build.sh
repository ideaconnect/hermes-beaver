#!/bin/sh
# Runs in the Fedora image (Containerfile) on the checkout mounted read-only at /src.
#   build.sh rpm   builds the desktop app's RPM into /out, owned by OUT_OWNER (uid:gid) when set
#   build.sh test  the desktop crate's rustfmt, clippy and tests, against Fedora's WebKitGTK
#                  (for hosts without the WebKitGTK headers that `make desktop-test` needs)
# /build keeps Cargo's downloads and build output between runs (a volume).
set -eu

mode=${1:-rpm}
case $mode in
    rpm | test) ;;
    *) echo "usage: build.sh [rpm|test]" >&2; exit 2 ;;
esac

rm -rf /build/src
mkdir -p /build/src
# Only what the app is built from (desktop/, and web/ for the icon), never a target dir:
# those hold builds against another system's libraries.
tar -C /src --exclude=target --exclude=dist -cf - desktop web | tar -C /build/src -xf -
cd /build/src/desktop

if [ "$mode" = test ]; then
    cargo fmt --check
    cargo clippy --all-targets -- -D warnings
    cargo test
    exit 0
fi

cargo tauri build --ci --bundles rpm

rpm=$(ls -t "$CARGO_TARGET_DIR"/release/bundle/rpm/*.rpm | head -n 1)
out=/out/$(basename "$rpm")
cp "$rpm" "$out"
chmod 644 "$out"
if [ -n "${OUT_OWNER:-}" ]; then chown "$OUT_OWNER" "$out"; fi

echo
rpm -qp --queryformat '%{NAME} %{VERSION}-%{RELEASE} %{ARCH}, %{SIZE} bytes installed\n' "$out"
echo "Requires:"
rpm -qpR "$out" | sed 's/^/  /'
echo "Built $out"
