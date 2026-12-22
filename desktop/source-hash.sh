#!/usr/bin/env bash
# Prüfsumme über alles, was in die Programme einfliesst. Damit erkennt die Release-Prüfung veraltete Programme.
set -euo pipefail
cd "$(dirname "$0")/.."
git ls-files -z --cached --others --exclude-standard -- desktop VERSION public/assets/icons/icon-192.png ':!desktop/release' ':!desktop/**/*.md' ':!desktop/*.md' \
  | xargs -0 sha256sum | sha256sum | cut -d' ' -f1
