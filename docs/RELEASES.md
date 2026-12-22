# Release-System

Veröffentlichungen laufen ausschliesslich über drei manuell gestartete GitHub-Actions-Workflows. Kein Push, kein Commit und kein Tag löst automatisch ein Release aus.

## Branch-Struktur

| Branch | Inhalt |
|---|---|
| `canary` | Aktive Entwicklung: neue Funktionen und Fehlerbehebungen |
| `beta` | Nur bewusst veröffentlichte Beta-Stände (jeder trägt einen Beta-Tag) |
| `main` | Nur freigegebene Stable-Stände (jeder trägt einen Stable-Tag) |

Wege: `canary` → `beta` → `main` (regulär) und `canary` → `main` (Beta-Bypass).

Die Übernahme ist immer ein **Fast-Forward**: Der Zielbranch zeigt danach exakt auf den freigegebenen Quell-Commit, es entstehen keine Merge-Commits und es wird nie ein Force-Push ausgeführt. Ist der Zielbranch dem Quellstand voraus (z. B. ein Hotfix direkt auf `main`), bricht der Workflow ab, bevor etwas geändert wird. Dann `main` bzw. `beta` zuerst in `canary` zusammenführen.

## Workflows

| Datei | Quelle → Ziel | Ergebnis |
|---|---|---|
| `.github/workflows/beta-release.yml` | `canary` → `beta` | Tag `vX.Y.Z-beta.N`, GitHub Pre-Release |
| `.github/workflows/stable-release.yml` | `beta` → `main` | Tag `vX.Y.Z`, reguläres Release |
| `.github/workflows/beta-bypass.yml` | `canary` → `main` | Tag `vX.Y.Z`, reguläres Release, in den Notizen als Bypass gekennzeichnet |
| `.github/workflows/_release.yml` | gemeinsamer Ablauf | wird nur von den drei obigen aufgerufen (`workflow_call`) |

Alle drei sind ausschliesslich per `workflow_dispatch` startbar (Actions → Workflow wählen → «Run workflow») und teilen die Concurrency-Gruppe `release-pipeline`: Zwei Release-Läufe gleichzeitig reihen sich ein, laufende werden nie abgebrochen.

Ablauf (in dieser Reihenfolge, jeder Schritt bricht bei Fehlern ab):

1. Quellbranch prüfen, vollständig auschecken (Historie und Tags), Quell-Commit festhalten.
2. Planen (`plan.sh`): Version, Tag, Zielbranch, Fast-Forward-Fähigkeit, Changelog-Eintrag.
3. Qualitätsprüfungen (`quality.sh`): PHP-Syntax, VERSION/Changelog, Workflow-YAML, Systemtest (`php bin/selftest.php`) gegen eine frische MariaDB.
4. Release-Notizen erzeugen (`notes.sh`).
5. Zielbranch und Tag in **einem atomaren Push** setzen (`promote.sh`), danach Gegenprüfung auf dem Server.
6. Release als Entwurf anlegen und veröffentlichen (`publish.sh`). Schlägt das fehl, wird der Entwurf entfernt.

### Eingaben

- Beta-Release: `version` (optional).
- Stable-Release: `version` (optional).
- Beta-Bypass: `confirm` (muss exakt `BETA-UEBERSPRINGEN` lauten), `reason` (Pflicht, erscheint in den Notizen), `version` (optional).

## Versionierung

Die Version steht in der Datei `VERSION` (Format `vX.Y.Z`, SemVer) und im neuesten Eintrag von `docs/CHANGELOG.md` (`## X.Y.Z – Titel`); beides wird bereits vom Systemtest geprüft. Das bestehende Schema wurde beibehalten.

- **Beta:** Basisversion = `VERSION` auf `canary`. Tag `vX.Y.Z-beta.N`; `N` ist die höchste vorhandene Nummer dieser Version plus 1. Ist `X.Y.Z` bereits als Stable veröffentlicht oder nicht neuer als die letzte Stable-Version, bricht der Lauf ab: zuerst `VERSION` und Changelog auf `canary` erhöhen.
- **Stable:** Die Version ergibt sich aus dem Beta-Tag auf dem aktuellen Stand von `beta`. Gibt es dort keinen Beta-Tag, ist kein gültiger Beta-Stand vorhanden und der Lauf bricht ab. Eine abweichende Eingabe wird abgelehnt; `VERSION` muss zum Beta-Tag passen.
- **Beta-Bypass:** Die Version ist `VERSION` auf `canary` (Eingabe muss übereinstimmen).
- Die Eingabe `version` ist immer nur eine Gegenprüfung: Sie ersetzt nie `VERSION`. So gibt es keine Abweichung zwischen Projektdateien, Tags und Releases.

### Bereits vorhandene Tags und Releases

- Tags werden nie überschrieben oder verschoben. Zeigt ein Tag auf einen anderen Commit, bricht der Lauf ab.
- Erneutes Starten ist sicher: Liegt der Tag bereits auf dem Quell-Commit, wird nichts neu erzeugt; ein bereits veröffentlichtes Release wird nicht ersetzt. Fehlt nur das Release (z. B. nach einem Abbruch beim Veröffentlichen), wird es nachgeholt.
- Ein Beta-Lauf ohne neuen Commit auf `canary` liefert denselben Beta-Tag zurück statt `beta.N+1`.

Die In-App-Aktualisierung (`Updater`) kennt zwei Kanäle (Administration > Update): **Stable** liest `releases/latest` (Pre-Releases zählt GitHub dort nie mit), **Beta** nimmt die höchste Version aus Stable-Releases und Pre-Releases.

## Desktop-Programme

Jedes Release enthält als Assets `VylarisChat-Setup.exe`, `VylarisChat-windows-x86_64.exe`, `VylarisChat-linux-x86_64` und `SHA256SUMS`. GitHub Actions baut sie **nicht**: Sie werden vor dem Release mit `desktop/build.sh` erzeugt und als `desktop/release/` eingecheckt. `quality.sh` bricht ab, wenn sie fehlen, nicht zu `VERSION` passen oder älter als der Quellcode sind; `publish.sh` hängt sie unverändert an. Weil Stable denselben Commit wie Beta übernimmt, erhalten beide Kanäle identische Dateien. Die Programme holen sich ihre Updates aus diesen Releases.

`/desktop` ist in `.gitattributes` als `export-ignore` markiert und damit weder im Quellarchiv noch im Web-Update enthalten. Jeder neue Stand der Programme vergrössert die Git-Historie um rund die Grösse von `desktop/release/`.

## Release-Notizen

Jede Notiz enthält eine Tabelle mit Version, Release-Typ, Quellbranch, Zielbranch, Quellcommit und Tag, den Changelog-Abschnitt der Version und die Commits seit dem letzten passenden Release (bei Beta: seit dem letzten Beta derselben Version bzw. der letzten Stable-Version; sonst seit der letzten Stable-Version). Gruppiert wird nach Commit-Anfang: `feat:`/`neu` → Neue Funktionen, `fix:`/`bug` → Fehlerbehebungen, `breaking`/`!:` → Breaking Changes, alles andere → Verbesserungen. Der Beta-Bypass trägt oben einen deutlichen Hinweis samt Begründung.

## GitHub-Einstellungen

1. **Branches anlegen:** `canary` und `beta` existieren (zunächst auf dem Stand von `main`). Standardbranch bleibt `main`.
2. **Workflow-Berechtigungen:** Settings → Actions → General → Workflow permissions → «Read and write permissions». Die Workflows fordern selbst nur `contents: write` an, und nur im Release-Job.
3. **Branch-Schutz (empfohlen)** für `main` und `beta`: Pull Requests verlangen, kein Force-Push, keine Löschung. Damit die Workflows per Fast-Forward pushen können, muss der Release-Akteur (siehe unten) die Regel umgehen dürfen («Allow specified actors to bypass»). Ohne Bypass-Recht lehnt GitHub den Push ab; der Lauf meldet das und ändert nichts. Eine PR-basierte Variante ist bewusst nicht eingebaut: Ein PR-Merge erzeugt je nach Merge-Art neue Commits und widerspricht der geforderten Commit-Identität.
4. **Tag-Schutz (empfohlen):** Rulesets für `v*`: Löschen und Verschieben verbieten.
5. **Optional, empfohlen: Secret `RELEASE_TOKEN`.** Ein Fine-grained Personal Access Token oder eine GitHub-App mit Contents (Read/Write) und, falls Release-Commits Dateien unter `.github/workflows/` ändern, Workflows (Read/Write). Gründe:
   - Der Standard-`GITHUB_TOKEN` darf keine Commits pushen, die Workflow-Dateien ändern.
   - Er lässt sich je nach Repository-Einstellungen nicht für den Bypass von Branch-Schutzregeln freigeben; ein eigener Token oder eine eigene GitHub-App kann auf die Bypass-Liste gesetzt werden.
   - Pushes mit `GITHUB_TOKEN` lösen keine weiteren Workflows aus. Das ist hier gewollt: Die Workflows hängen sich nicht gegenseitig an. Wird `RELEASE_TOKEN` verwendet, lösen Pushes auf `beta`/`main` ebenfalls nichts aus, weil kein Workflow auf Pushes oder Tags reagiert.
   Der Token gehört nur in die Repository-Secrets, nie ins Repository.
6. **Workflow-Dateien auf `main`:** GitHub zeigt Workflows nur an, wenn sie auf dem Standardbranch liegen. Änderungen an den Release-Workflows erreichen `main` mit dem nächsten Stable-Release. Gestartet wird mit `--ref` des Quellbranchs, also mit der Workflow-Version, die dort liegt.

## Fehlerbehandlung

| Meldung / Situation | Bedeutung und Lösung |
|---|---|
| «Version … bereits als Stable veröffentlicht» | `VERSION` und Changelog auf `canary` erhöhen. |
| «Konflikt: main/beta enthält Commits …» | Ziel ist dem Quellstand voraus. Zielbranch in den Quellbranch einbringen, neu starten. Es wurde nichts verändert. |
| «Stand von beta trägt keinen Beta-Tag» | Zuerst den Beta-Release ausführen. |
| «Beta (…) und Stable (…) passen nicht zusammen» | Eingabe `version` leer lassen oder korrigieren. |
| «Push abgelehnt» | Branch-Schutz: Bypass für den Release-Akteur erlauben oder `RELEASE_TOKEN` setzen. |
| Qualitätsprüfung rot | Nichts wurde veröffentlicht. Fehler beheben, neu starten. |
| Abbruch nach dem Push, vor dem Release | Neu starten: Branch und Tag sind bereits korrekt, das Release wird nachgeholt. |

## Claude-Integration

Die Regeln für Claude stehen zusätzlich in `CLAUDE.md`. Gestartet wird über `.github/scripts/dispatch.sh` (benötigt eine angemeldete GitHub CLI mit Berechtigung, Workflows zu starten):

- **Beta-Release:** Claude darf ihn nach einer abgeschlossenen, zusammengehörenden Aufgabe gezielt starten, wenn die Änderungen vollständig sind, alle Tests grün sind und `canary` gepusht ist: `.github/scripts/dispatch.sh beta --checked`. Das Skript wartet auf den Lauf, prüft, dass GitHub Erfolg bestätigt, und gibt Version und Tag aus. Vorher wird kein Erfolg gemeldet. Kein Release nach jedem Push, kleinen Fix oder bei unfertigem Stand.
- **Stable-Release:** nur wenn der Benutzer ihn ausdrücklich anfordert: `dispatch.sh stable --approved`. Nie automatisch nach einem Beta-Release.
- **Beta-Bypass:** nur nach ausdrücklicher Anweisung oder Freigabe des Benutzers, nach dem Hinweis, dass `beta` übersprungen wird, `canary` direkt produktiv geht und ein reguläres Stable-Release entsteht: `dispatch.sh bypass --approved --reason "…"`. Nie als Ersatz für den normalen Beta-Release.
