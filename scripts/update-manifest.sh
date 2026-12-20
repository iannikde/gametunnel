#!/usr/bin/env bash
# Baut die Prüfung mit genau den Bibliotheken des Updaters aus Cargo.lock.
# Aufruf: scripts/update-manifest.sh --test oder scripts/update-manifest.sh release notes.md
set -euo pipefail
tmp="$(mktemp -d)"
trap 'rm -rf -- "$tmp"' EXIT

# Der Windows-Updater selbst braucht die Desktop-Laufzeit. Für die Prüfung
# auf Linux genügen diese drei Pakete, ohne eigenes Projekt oder zweites Lockfile.
cargo build --locked --target-dir "$tmp" -p minisign-verify -p base64@0.23 -p serde_json
flags=(--edition 2024 -D warnings)
# Cargo kann die Zwischendateien pro Paket oder in einem gemeinsamen Ordner ablegen.
while IFS= read -r dir; do
  flags+=(-L "dependency=$dir")
done < <(find "$tmp" -name '*.rlib' -exec dirname {} \; | sort -u)
if [[ "${1:-}" == --test ]]; then flags+=(--test); shift; fi
rustc scripts/update-manifest.rs \
  --extern minisign_verify="$tmp/debug/libminisign_verify.rlib" \
  --extern base64="$tmp/debug/libbase64.rlib" \
  --extern serde_json="$tmp/debug/libserde_json.rlib" \
  "${flags[@]}" -o "$tmp/manifest"
TMPDIR="$tmp" "$tmp/manifest" "$@"
