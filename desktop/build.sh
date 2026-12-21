#!/usr/bin/env bash
# Baut App und Setup für Windows (64 Bit) unter Linux. Ergebnis: dist/VylarisChat-Setup-<Version>.exe
# Voraussetzungen: rustup target add x86_64-pc-windows-gnu; Paket gcc-mingw-w64-x86-64
set -euo pipefail
cd "$(dirname "$0")"
target=x86_64-pc-windows-gnu
version="$(tr -d '[:space:]' < ../VERSION)"; version="${version#v}"

cargo test --release -p vylaris-common
cargo build --release --locked --target "$target" -p vylaris-chat-desktop

mkdir -p dist/payload
cp "target/$target/release/VylarisChat.exe" dist/payload/
loader="$(find "${CARGO_HOME:-$HOME/.cargo}/registry/src" -path '*webview2-com-sys-*/x64/WebView2Loader.dll' | sort -V | tail -1)"
[ -n "$loader" ] || { echo "WebView2Loader.dll nicht gefunden"; exit 1; }
cp "$loader" dist/payload/

cargo build --release --locked --target "$target" -p vylaris-chat-setup
cp "target/$target/release/VylarisChat-Setup.exe" "dist/VylarisChat-Setup-$version.exe"
ls -l "dist/VylarisChat-Setup-$version.exe"
