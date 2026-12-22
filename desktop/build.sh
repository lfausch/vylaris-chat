#!/usr/bin/env bash
# Baut die Programme für Windows und Linux (64 Bit) unter Linux und legt sie in release/ ab.
# release/ wird mit eingecheckt; die Release-Skripte hängen die Dateien unverändert an das GitHub-Release.
# Voraussetzungen: rustup target add x86_64-pc-windows-gnu; Paket gcc-mingw-w64-x86-64
set -euo pipefail
cd "$(dirname "$0")"
win=x86_64-pc-windows-gnu
linux=x86_64-unknown-linux-gnu
version="$(tr -d '[:space:]' < ../VERSION)"

cargo test --release -p vylaris-common -p vylaris-core
cargo build --release --locked --target "$win" -p vylaris-chat-native
cargo build --release --locked --target "$linux" -p vylaris-chat-native

mkdir -p dist/payload release
cp "target/$win/release/VylarisChatNative.exe" dist/payload/VylarisChat.exe
cargo build --release --locked --target "$win" -p vylaris-chat-setup

rm -f release/*
cp "target/$win/release/VylarisChat-Setup.exe" release/VylarisChat-Setup.exe
cp "target/$win/release/VylarisChatNative.exe" release/VylarisChat-windows-x86_64.exe
cp "target/$linux/release/VylarisChatNative" release/VylarisChat-linux-x86_64
(cd release && sha256sum VylarisChat-Setup.exe VylarisChat-windows-x86_64.exe VylarisChat-linux-x86_64 > SHA256SUMS)
echo "$version" > release/VERSION
./source-hash.sh > release/SOURCE
ls -l release
