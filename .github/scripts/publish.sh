#!/usr/bin/env bash
# Veröffentlicht das GitHub-Release zu einem vorhandenen Tag: erst als Entwurf, dann veröffentlichen.
# Ein vorhandenes veröffentlichtes Release wird nie ersetzt (idempotent). Bei Fehlern wird der Entwurf wieder entfernt.
#   publish.sh <tag> <titel> <notizdatei> <prerelease:true|false>
set -euo pipefail
tag="${1:?}"; title="${2:?}"; notes="${3:?}"; pre="${4:?}"
die() { echo "::error::$*"; exit 1; }

# Fertige Programme aus dem Repository (nicht hier gebaut); ohne sie gibt es kein Release.
assets=()
for f in VylarisChat-Setup.exe VylarisChat-windows-x86_64.exe VylarisChat-linux-x86_64 SHA256SUMS; do
  [ -s "desktop/release/$f" ] || die "desktop/release/$f fehlt."
  assets+=("desktop/release/$f")
done

if state="$(gh release view "$tag" --json isDraft,isPrerelease 2>/dev/null)"; then
  if [ "$(echo "$state" | jq -r .isDraft)" = false ]; then
    echo "Das Release $tag ist bereits veröffentlicht. Es wird nicht ersetzt."
    exit 0
  fi
  gh release delete "$tag" --yes   # nur ein verwaister Entwurf, nie ein Tag
fi

cleanup() { gh release delete "$tag" --yes >/dev/null 2>&1 || true; }
trap cleanup ERR
gh release create "$tag" "${assets[@]}" --verify-tag --draft --title "$title" --notes-file "$notes"
if [ "$pre" = true ]; then
  gh release edit "$tag" --draft=false --prerelease --latest=false
else
  gh release edit "$tag" --draft=false --prerelease=false --latest
fi
trap - ERR
[ "$(gh release view "$tag" --json isDraft -q .isDraft)" = false ] || die "Das Release $tag ist nicht veröffentlicht."
echo "Release $tag veröffentlicht."
