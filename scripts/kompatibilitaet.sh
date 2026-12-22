#!/usr/bin/env bash
# Prüft beide Spielrichtungen gegen ältere Release-Tags derselben Hauptversion.
# Braucht die lokale Tag-Historie (in CI: fetch-depth 0) und Rust Stable.
set -euo pipefail
cd "$(dirname "$0")/.."

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)"
number='(0|[1-9][0-9]*)'
release="^v$number\\.$number\\.$number(-experimental\\.([1-9][0-9]*))?$"
[[ "v$version" =~ $release ]] || { echo "Ungültige Version: $version" >&2; exit 1; }
major="${BASH_REMATCH[1]}"
minor="${BASH_REMATCH[2]}"
patch="${BASH_REMATCH[3]}"
experimental="${BASH_REMATCH[5]:-}"
first="$major.0.0"
if [[ "$major" == 0 ]]; then first=0.1.0; fi

# Dezimalzahlen ohne führende Nullen, auch jenseits der Bash-Ganzzahlgrenze.
smaller_number() {
  if (( ${#1} != ${#2} )); then
    (( ${#1} < ${#2} ))
  else
    [[ "$1" < "$2" ]]
  fi
}

older_release() {
  [[ "$1" =~ $release ]] || return 1
  [[ "${BASH_REMATCH[1]}" == "$major" ]] || return 1
  if [[ "${BASH_REMATCH[2]}" != "$minor" ]]; then
    smaller_number "${BASH_REMATCH[2]}" "$minor"
  elif [[ "${BASH_REMATCH[3]}" != "$patch" ]]; then
    smaller_number "${BASH_REMATCH[3]}" "$patch"
  else
    # Bei gleicher Basis kommt die stabile Version nach allen Vorabversionen.
    local counter="${BASH_REMATCH[5]:-}"
    [[ -n "$counter" ]] || return 1
    [[ -z "$experimental" ]] || smaller_number "$counter" "$experimental"
  fi
}

# Stabile Releases bleiben Pflicht. Bei Vorabversionen zählen die vorhandenen Tags.
expected="$(awk '/^## [0-9]+\.[0-9]+\.[0-9]+( |$)/ { print "v" $2 }' CHANGELOG.md)"
for tag in "v$first" $expected; do
  older_release "$tag" || continue
  git rev-parse --verify --quiet "refs/tags/$tag^{commit}" >/dev/null || {
    echo "Tag $tag fehlt. Bitte zuerst die Release-Tags holen." >&2
    exit 1
  }
done

tmp="$(mktemp -d)"
trap 'rm -rf -- "$tmp"' EXIT
sources=(Cargo.toml Cargo.lock crates app/src-tauri/Cargo.toml app/src-tauri/build.rs app/src-tauri/src)
target="$PWD/target"
suffix=""
if [[ "$OSTYPE" == msys* ]]; then suffix=.exe; fi

# Zwei echte Programme, jedes mit seiner eigenen Version und seinem Lockfile.
# Das Testprogramm kommt ausschließlich in die temporären Arbeitskopien.
build_peer() {
  local name="$1" dir="$tmp/$1"
  mkdir "$dir"
  if [[ "$name" == current ]]; then
    tar -cf - "${sources[@]}" | tar -xf - -C "$dir"
  else
    git archive "refs/tags/$name" "${sources[@]}" | tar -xf - -C "$dir"
  fi
  mkdir -p "$dir/crates/gametunnel-core/examples"
  cp scripts/kompatibilitaet.rs "$dir/crates/gametunnel-core/examples/kompatibilitaet.rs"
  cargo build --locked --manifest-path "$dir/Cargo.toml" --target-dir "$target" \
    --package gametunnel-core --example kompatibilitaet
  cp "$target/debug/examples/kompatibilitaet$suffix" "$tmp/$name.bin$suffix"
}

tested=0
refs="$(git -c versionsort.suffix=-experimental. tag --list "v$major.*" --sort=version:refname)"
while read -r tag; do
  older_release "$tag" || continue
  if ! git show "refs/tags/$tag:Cargo.toml" | grep -Fxq "version = \"${tag#v}\""; then
    echo "$tag hat keine passende Paketversion." >&2
    exit 1
  fi
  git merge-base --is-ancestor "refs/tags/$tag" HEAD || { echo "$tag fehlt in der Historie." >&2; exit 1; }
  if [[ "$tested" == 0 ]]; then build_peer current; fi
  build_peer "$tag"
  mkdir "$tmp/$tag-host" "$tmp/$tag-friend"
  echo "Host $tag, Freund $version"
  (cd "$tmp/$tag-host" && "../$tag.bin$suffix" "../current.bin$suffix" "${tag#v}")
  echo "Host $version, Freund $tag"
  (cd "$tmp/$tag-friend" && "../current.bin$suffix" "../$tag.bin$suffix" "$version")
  tested=$((tested + 1))
done <<< "$refs"

if [[ "$tested" == 0 ]]; then
  [[ "${version%%-*}" == "$first" ]] || { echo "Kein gültiger älterer Release-Tag gefunden." >&2; exit 1; }
  echo "Erste Version der Reihe $major.x, kein älterer Release zu prüfen."
fi
