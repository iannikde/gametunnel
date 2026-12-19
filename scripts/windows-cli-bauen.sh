#!/bin/sh
# Baut die Kommandozeile gametunnel.exe für Windows (x86_64) auf macOS oder Linux.
# Braucht: rustup target add x86_64-pc-windows-gnu und mingw-w64 (macOS: brew install mingw-w64).
set -eu
cd "$(dirname "$0")/.."
cargo build --release --target x86_64-pc-windows-gnu -p gametunnel-cli
echo "Fertig: target/x86_64-pc-windows-gnu/release/gametunnel.exe"
