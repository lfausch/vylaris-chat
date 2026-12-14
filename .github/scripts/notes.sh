#!/usr/bin/env bash
# Erstellt die Release-Notizen.
#   notes.sh <modus> <tag> <sha> <base> <quellbranch> <zielbranch> <ausgabedatei>      (Begründung des Bypass: Umgebungsvariable RELEASE_REASON)
set -euo pipefail
mode="$1"; tag="$2"; sha="$3"; base="$4"; src="$5"; dst="$6"; out="$7"

case "$mode" in
  beta) type="Beta (Pre-Release)" ;;
  stable) type="Stable" ;;
  bypass) type="Stable, direkt aus canary (Beta-Bypass)" ;;
esac

# Vergleichsbasis: bei Beta der letzte Beta-Tag derselben Version bzw. die letzte Stable-Version, sonst die letzte frühere Stable-Version.
stable_before() { git tag -l 'v*' | grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' | grep -vx "v$base" | sort -V | while read -r t; do [ "$(printf '%s\n%s\n' "${t#v}" "$base" | sort -V | head -1)" = "${t#v}" ] && echo "$t"; done | tail -1; }
prev=""
if [ "$mode" = beta ]; then
  prev="$(git tag -l "v$base-beta.*" | grep -vx "$tag" | sort -V | tail -1 || true)"
fi
[ -n "$prev" ] || prev="$(stable_before || true)"

if [ -n "$prev" ]; then range="$prev..$sha"; since="seit $prev"; else range="$sha"; since="(erste Veröffentlichung, letzte 50 Änderungen)"; fi
commits="$(git log --no-merges -n 200 --format='%h%x09%s' "$range" | { [ -n "$prev" ] && cat || head -50; })"

section() { # Titel, Muster
  local rows; rows="$(printf '%s\n' "$commits" | awk -F'\t' -v p="$2" 'tolower($2) ~ p {print "- " $2 " (" $1 ")"}')"
  [ -z "$rows" ] || printf '### %s\n\n%s\n\n' "$1" "$rows"
}
rest() {
  printf '%s\n' "$commits" | awk -F'\t' 'NF && tolower($2) !~ /breaking|!:|^(feat|feature|neu|add)|^(fix|bug|hotfix)/ {print "- " $2 " (" $1 ")"}'
}

{
  echo "## $tag"
  echo
  if [ "$mode" = bypass ]; then
    echo "> **Beta-Bypass:** Dieser Release stammt direkt aus \`canary\`. Die Beta-Stufe wurde übersprungen."
    [ -z "${RELEASE_REASON:-}" ] || echo "> Begründung: ${RELEASE_REASON}"
    echo
  fi
  echo "| | |"
  echo "|---|---|"
  echo "| Version | $base |"
  echo "| Release-Typ | $type |"
  echo "| Quellbranch | \`$src\` |"
  echo "| Zielbranch | \`$dst\` |"
  echo "| Quellcommit | \`$sha\` |"
  echo "| Release-Tag | \`$tag\` |"
  echo
  if git show "$sha:docs/CHANGELOG.md" >/dev/null 2>&1; then
    entry="$(git show "$sha:docs/CHANGELOG.md" | awk -v h="## $base " 'index($0,h)==1{f=1;next} f&&/^## /{exit} f')"
    if [ -n "${entry//[[:space:]]/}" ]; then echo "### Neu in $base"; echo; echo "$entry"; echo; fi
  fi
  echo "## Änderungen $since"
  echo
  if [ -z "$commits" ]; then
    echo "Keine neuen Commits."
  else
    section "Breaking Changes" 'breaking|!:'
    section "Neue Funktionen" '^(feat|feature|neu|add)'
    section "Fehlerbehebungen" '^(fix|bug|hotfix)'
    r="$(rest)"; [ -z "$r" ] || printf '### Verbesserungen und weitere Änderungen\n\n%s\n' "$r"
  fi
} > "$out"
echo "Notizen: $out"
