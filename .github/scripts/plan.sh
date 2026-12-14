#!/usr/bin/env bash
# Release-Planung: prüft Quellstand, Version und Zielbranch und schreibt die Eckdaten nach $GITHUB_OUTPUT.
#   plan.sh <beta|stable|bypass> <quell-sha> [version]
# Ändert nichts am Repository. Bricht mit verständlicher Meldung ab, sobald etwas nicht stimmt.
set -euo pipefail

mode="${1:?Modus fehlt (beta|stable|bypass)}"
sha="${2:?Quell-Commit fehlt}"
input="${3:-}"
out="${GITHUB_OUTPUT:-/dev/stdout}"

die() { echo "::error::$*"; exit 1; }
semver='^[0-9]+\.[0-9]+\.[0-9]+$'

name="$(sed -n "s/.*const NAME = '\([^']*\)'.*/\1/p" app/Services/Watermark.php 2>/dev/null | head -1 || true)"
name="${name:-$(basename "$(git rev-parse --show-toplevel)")}"

git cat-file -e "${sha}^{commit}" 2>/dev/null || die "Der Quell-Commit $sha ist nicht verfügbar."

file_ver="$(git show "$sha:VERSION" 2>/dev/null | tr -d '[:space:]' || true)"
file_ver="${file_ver#[vV]}"
[[ "$file_ver" =~ $semver ]] || die "Die Datei VERSION im Quellstand enthält keine gültige Version (erwartet vX.Y.Z, gefunden: '$file_ver')."
input="${input//[[:space:]]/}"
input="${input#[vV]}"
[ -z "$input" ] || [[ "$input" =~ $semver ]] || die "Ungültige Versionseingabe '$input' (erwartet X.Y.Z)."

stable_tags() { git tag -l 'v*' | grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' | sort -V || true; }
tag_commit() { git rev-list -n1 "$1" 2>/dev/null || true; }
reuse=false
number=""

case "$mode" in
  beta)
    target=beta
    base="$file_ver"
    [ -z "$input" ] || [ "$input" = "$base" ] || die "Die Eingabe $input weicht von VERSION ($base) im Quellstand ab. Erhöhe VERSION zuerst auf canary."
    git rev-parse -q --verify "refs/tags/v$base" >/dev/null && die "Die Version v$base ist bereits als Stable veröffentlicht. Erhöhe VERSION auf canary für die nächste Version."
    here="$(git tag --points-at "$sha" -l "v$base-beta.*" | grep -E "^v${base//./\\.}-beta\.[0-9]+$" | sort -V | tail -1 || true)"
    if [ -n "$here" ]; then
      tag="$here"; number="${tag##*-beta.}"; reuse=true
    else
      last="$(git tag -l "v$base-beta.*" | grep -E "^v${base//./\\.}-beta\.[0-9]+$" | sed 's/.*-beta\.//' | sort -n | tail -1 || true)"
      number=$(( ${last:-0} + 1 ))
      tag="v$base-beta.$number"
    fi
    title="$name v$base Beta $number"
    prerelease=true
    kind="Beta (Pre-Release)"
    ;;
  stable)
    target=main
    tag_beta="$(git tag --points-at "$sha" -l 'v*-beta.*' | grep -E '^v[0-9]+\.[0-9]+\.[0-9]+-beta\.[0-9]+$' | sort -V | tail -1 || true)"
    [ -n "$tag_beta" ] || die "Der Stand von beta ($sha) trägt keinen Beta-Tag. Stable entsteht nur aus einem veröffentlichten Beta-Stand: starte zuerst den Beta-Release."
    base="${tag_beta#v}"; base="${base%%-beta.*}"
    [ -z "$input" ] || [ "$input" = "$base" ] || die "Beta ($tag_beta) und Stable ($input) passen nicht zusammen. Der Beta-Stand gehört zu Version $base."
    [ "$file_ver" = "$base" ] || die "VERSION ($file_ver) passt nicht zum Beta-Tag $tag_beta."
    number=""
    title="$name v$base"
    prerelease=false
    kind="Stable"
    ;;
  bypass)
    target=main
    base="$file_ver"
    [ -z "$input" ] || [ "$input" = "$base" ] || die "Die Eingabe $input weicht von VERSION ($base) im Quellstand ab. Erhöhe VERSION zuerst auf canary."
    title="$name v$base"
    prerelease=false
    kind="Stable (Beta-Bypass)"
    ;;
  *) die "Unbekannter Modus '$mode'." ;;
esac

if [ "$mode" != beta ]; then
  tag="v$base"
  if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
    if [ "$(tag_commit "$tag")" = "$sha" ]; then
      reuse=true
    else
      die "Der Tag $tag existiert bereits und zeigt auf einen anderen Commit ($(tag_commit "$tag" | cut -c1-9)). Tags werden nie überschrieben."
    fi
  fi
fi

if [ "$reuse" != true ] && [ "$mode" != beta ]; then
  latest="$(stable_tags | tail -1)"; latest="${latest#v}"
  if [ -n "$latest" ] && [ "$latest" != "$base" ] && [ "$(printf '%s\n%s\n' "$latest" "$base" | sort -V | tail -1)" != "$base" ]; then
    die "Die Version $base ist nicht neuer als die letzte Stable-Version $latest."
  fi
fi
if [ "$mode" = beta ]; then
  latest="$(stable_tags | tail -1)"; latest="${latest#v}"
  if [ -n "$latest" ] && [ "$(printf '%s\n%s\n' "$latest" "$base" | sort -V | tail -1)" != "$base" ]; then
    die "Die Version $base ist nicht neuer als die letzte Stable-Version $latest. Erhöhe VERSION auf canary."
  fi
fi

git show "$sha:docs/CHANGELOG.md" 2>/dev/null | grep -qE "^## ${base//./\\.} " || die "docs/CHANGELOG.md enthält keinen Eintrag «## $base …» im Quellstand."

# Zielbranch: nur Fast-Forward, damit nach dem Release exakt der Quell-Commit darauf liegt.
if git ls-remote --exit-code --heads origin "refs/heads/$target" >/dev/null 2>&1; then
  git fetch -q origin "refs/heads/$target"
  if ! git merge-base --is-ancestor FETCH_HEAD "$sha"; then
    die "Konflikt: $target enthält Commits ($(git rev-parse --short FETCH_HEAD)), die im Quellstand ($(git rev-parse --short "$sha")) fehlen. Es wird nicht überschrieben. Bringe den Quellbranch zuerst auf den Stand von $target."
  fi
fi

{
  echo "name=$name"
  echo "base=$base"
  echo "tag=$tag"
  echo "number=$number"
  echo "target=$target"
  echo "title=$title"
  echo "prerelease=$prerelease"
  echo "kind=$kind"
  echo "reuse=$reuse"
} >> "$out"
echo "Plan: $kind $tag -> $target (Commit ${sha:0:9}, wiederverwendet: $reuse)"
