#!/usr/bin/env bash
# Übernimmt einen Commit per Fast-Forward in den Zielbranch und setzt den Tag, beides in einem atomaren Push.
#   promote.sh <quell-sha> <zielbranch> <tag> <nachricht>
# Kein Force-Push, kein Überschreiben von Tags. Danach wird geprüft, dass Branch und Tag exakt auf dem Commit liegen.
set -euo pipefail
sha="${1:?}"; target="${2:?}"; tag="${3:?}"; msg="${4:?}"
die() { echo "::error::$*"; exit 1; }

git config user.name  "${GIT_AUTHOR_NAME:-github-actions[bot]}"
git config user.email "${GIT_AUTHOR_EMAIL:-41898282+github-actions[bot]@users.noreply.github.com}"

remote_head="$(git ls-remote --heads origin "refs/heads/$target" | cut -f1)"
if [ -n "$remote_head" ] && [ "$remote_head" != "$sha" ]; then
  git fetch -q origin "refs/heads/$target"
  git merge-base --is-ancestor "$remote_head" "$sha" || die "$target ist inzwischen weitergelaufen und kein Vorgänger von ${sha:0:9}. Abbruch ohne Änderung."
fi

if git ls-remote --tags origin "refs/tags/$tag" | grep -q .; then
  git fetch -q origin "refs/tags/$tag:refs/tags/$tag" 2>/dev/null || true
  [ "$(git rev-list -n1 "$tag")" = "$sha" ] || die "Der Tag $tag existiert bereits auf einem anderen Commit. Tags werden nie überschrieben."
  echo "Tag $tag liegt bereits auf ${sha:0:9}."
  push_tag=()
else
  git tag -a "$tag" "$sha" -m "$msg"
  push_tag=("refs/tags/$tag")
fi

git push --atomic origin "$sha:refs/heads/$target" "${push_tag[@]}" || die "Push abgelehnt. Mögliche Ursachen: Branch-Schutz auf $target (Bypass für den Release-Akteur erlauben) oder parallele Änderung. Es wurde nichts überschrieben."

now="$(git ls-remote origin "refs/heads/$target" | cut -f1)"
[ "$now" = "$sha" ] || die "$target zeigt auf $now statt auf $sha."
tagc="$(git ls-remote origin "refs/tags/$tag^{}" | cut -f1)"
[ "$tagc" = "$sha" ] || die "Tag $tag zeigt auf '$tagc' statt auf $sha."
echo "OK: $target und $tag liegen exakt auf ${sha:0:9}."
