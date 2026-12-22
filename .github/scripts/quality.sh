#!/usr/bin/env bash
# Qualitätsprüfungen vor jedem Release: PHP-Syntax, Versions-/Changelog-Konsistenz, Workflow-YAML, Systemtest mit frischer Datenbank.
# Erwartet eine leere MySQL/MariaDB-Datenbank (Umgebung: DB_HOST, DB_PORT, DB_NAME, DB_USER, DB_PASS).
set -euo pipefail
die() { echo "::error::$*"; exit 1; }

echo "== PHP-Syntax"
find app bin lib public -name '*.php' -print0 | xargs -0 -n1 -P4 php -l >/dev/null

echo "== Versionsdateien"
v="$(tr -d '[:space:]' < VERSION)"; v="${v#[vV]}"
[[ "$v" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "VERSION ist ungültig: '$v'"
grep -qE "^## ${v//./\\.} " docs/CHANGELOG.md || die "Kein Changelog-Eintrag für $v"
first="$(grep -m1 -E '^## [0-9]' docs/CHANGELOG.md | awk '{print $2}')"
[ "$first" = "$v" ] || die "Der neueste Changelog-Eintrag ($first) entspricht nicht VERSION ($v)."
if [ -f composer.json ]; then php -r 'json_decode(file_get_contents("composer.json"), false, 512, JSON_THROW_ON_ERROR);'; fi

echo "== Desktop-Programme"
# Die Programme werden nicht hier gebaut, sondern mit desktop/build.sh erzeugt und eingecheckt.
r=desktop/release
for f in VylarisChat-Setup.exe VylarisChat-windows-x86_64.exe VylarisChat-linux-x86_64 SHA256SUMS VERSION SOURCE; do
  [ -s "$r/$f" ] || die "$r/$f fehlt. Bitte desktop/build.sh ausführen und desktop/release/ committen."
done
[ "$(tr -d '[:space:]vV' < "$r/VERSION")" = "$v" ] || die "Die Programme in $r gehören nicht zu Version $v. Bitte desktop/build.sh ausführen."
(cd "$r" && sha256sum --quiet -c SHA256SUMS) || die "Die Prüfsummen in $r/SHA256SUMS stimmen nicht."
[ "$(cat "$r/SOURCE")" = "$(desktop/source-hash.sh)" ] || die "Die Programme in $r sind älter als der Quellcode. Bitte desktop/build.sh ausführen."

echo "== Workflow-YAML"
python3 - <<'PY'
import glob, sys
try:
    import yaml
except ImportError:
    print("PyYAML fehlt, YAML-Prüfung übersprungen"); sys.exit(0)
for f in glob.glob('.github/workflows/*.yml') + glob.glob('.github/actions/*/action.yml'):
    yaml.safe_load(open(f))
    print("ok", f)
PY

echo "== Systemtest"
mkdir -p storage/{cache,logs,sessions,uploads,backups} config
mysql_args=(-h"${DB_HOST:-127.0.0.1}" -P"${DB_PORT:-3306}" -u"${DB_USER:?}" -p"${DB_PASS:-}")
for i in $(seq 1 30); do mysqladmin "${mysql_args[@]}" ping >/dev/null 2>&1 && break; sleep 2; done
cat > config/config.php <<PHP
<?php
return array (
  'app' => array ('key' => '$(head -c32 /dev/urandom | base64)', 'url' => 'http://localhost', 'force_https' => false, 'trust_proxy' => false, 'installed_at' => '$(date -u +%FT%T+00:00)', 'version' => '$v'),
  'db' => array ('host' => '${DB_HOST:-127.0.0.1}', 'port' => ${DB_PORT:-3306}, 'name' => '${DB_NAME:?}', 'user' => '${DB_USER}', 'pass' => '${DB_PASS:-}'),
  'paths' => array ('storage' => NULL),
);
PHP
echo ci > storage/installed.lock
php bin/migrate.php
# Der Systemtest erwartet eine eingerichtete Installation: zwei Administratoren und ein Mitglied anlegen.
php -r '
require getcwd() . "/app/bootstrap.php";
foreach ([["ci-admin-1@example.org", "CI Admin Eins", "admin"], ["ci-admin-2@example.org", "CI Admin Zwei", "admin"], ["ci-member@example.org", "CI Mitglied", "member"]] as [$mail, $name, $role]) {
    $r = App\Services\Auth::register($mail, $name, "Ci-Pruefung-2026-Xy!", $role, true);
    if (!$r["ok"]) { fwrite(STDERR, "Testkonto: " . $r["error"] . "\n"); exit(1); }
}'
php bin/selftest.php
echo "Qualitätsprüfung bestanden."
