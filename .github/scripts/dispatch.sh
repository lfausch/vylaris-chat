#!/usr/bin/env bash
# Startet einen Release-Workflow über die GitHub CLI, wartet auf das Ergebnis und meldet Version und Tag erst nach bestätigtem Erfolg.
#   dispatch.sh beta   [--version X.Y.Z] --checked
#   dispatch.sh stable [--version X.Y.Z] --approved
#   dispatch.sh bypass --reason "…" [--version X.Y.Z] --approved
# --checked   = Änderungen vollständig, Tests grün, alles auf canary gepusht (bestätigt der Aufrufer ausdrücklich).
# --approved  = der Benutzer hat diesen Release ausdrücklich angefordert oder freigegeben.
set -euo pipefail
die() { echo "FEHLER: $*" >&2; exit 1; }

mode="${1:-}"; shift || true
version=""; reason=""; checked=0; approved=0
while [ $# -gt 0 ]; do
  case "$1" in
    --version) version="${2:-}"; shift 2 ;;
    --reason) reason="${2:-}"; shift 2 ;;
    --checked) checked=1; shift ;;
    --approved) approved=1; shift ;;
    *) die "Unbekannte Option $1" ;;
  esac
done

command -v gh >/dev/null || die "GitHub CLI (gh) fehlt."
gh auth status >/dev/null 2>&1 || die "gh ist nicht angemeldet."
git fetch -q origin --tags

case "$mode" in
  beta)
    [ "$checked" = 1 ] || die "Beta-Release nur nach abgeschlossener Aufgabe und grünen Tests: --checked setzen."
    [ -z "$(git status --porcelain)" ] || die "Das Arbeitsverzeichnis hat nicht eingecheckte Änderungen."
    git rev-parse -q --verify refs/remotes/origin/canary >/dev/null || die "origin/canary existiert nicht."
    if git rev-parse -q --verify refs/heads/canary >/dev/null; then
      [ "$(git rev-parse canary)" = "$(git rev-parse origin/canary)" ] || die "Lokales canary und origin/canary unterscheiden sich. Zuerst pushen bzw. aktualisieren."
    fi
    wf=beta-release.yml; ref=canary; args=()
    ;;
  stable)
    [ "$approved" = 1 ] || die "Stable-Release nur auf ausdrückliche Anweisung des Benutzers: --approved setzen."
    wf=stable-release.yml; ref=beta; args=()
    ;;
  bypass)
    [ "$approved" = 1 ] || die "Beta-Bypass nur auf ausdrückliche Freigabe des Benutzers: --approved setzen."
    [ -n "$reason" ] || die "--reason fehlt."
    echo "ACHTUNG: beta wird übersprungen. Der aktuelle Stand von canary wird direkt als Stable veröffentlicht."
    wf=beta-bypass.yml; ref=canary; args=(-f confirm=BETA-UEBERSPRINGEN -f "reason=$reason")
    ;;
  *) die "Verwendung: dispatch.sh beta|stable|bypass [--version X.Y.Z] …" ;;
esac
[ -z "$version" ] || args+=(-f "version=$version")

start="$(date -u +%FT%TZ)"
gh workflow run "$wf" --ref "$ref" "${args[@]}"
echo "Workflow $wf gestartet, warte auf den Lauf …"
run=""
for _ in $(seq 1 30); do
  sleep 4
  run="$(gh run list --workflow "$wf" --event workflow_dispatch --limit 5 --json databaseId,createdAt -q "map(select(.createdAt >= \"$start\")) | first | .databaseId // empty")"
  [ -n "$run" ] && break
done
[ -n "$run" ] || die "Der gestartete Lauf wurde nicht gefunden."
gh run watch "$run" --exit-status || die "Der Lauf $run ist fehlgeschlagen: gh run view $run --log-failed"
[ "$(gh run view "$run" --json conclusion -q .conclusion)" = success ] || die "GitHub bestätigt keinen erfolgreichen Abschluss von Lauf $run."

git fetch -q origin --tags
case "$mode" in
  beta) tag="$(git tag --points-at origin/beta -l 'v*-beta.*' | sort -V | tail -1)" ;;
  *) tag="$(git tag --points-at origin/main -l 'v*' | grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' | sort -V | tail -1)" ;;
esac
[ -n "$tag" ] || die "Kein Tag auf dem Zielbranch gefunden."
gh release view "$tag" --json tagName,isPrerelease,isDraft,url -q '"Release \(.tagName): Pre-Release=\(.isPrerelease), Entwurf=\(.isDraft), \(.url)"'
echo "Veröffentlicht: $tag"
