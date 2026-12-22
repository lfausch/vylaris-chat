# Hinweise für Claude Code

Antworten auf Deutsch. Details zum Release-System: `docs/RELEASES.md`.

## Releases (verbindlich)

- Branches: `canary` (Entwicklung), `beta` (Beta-Stände), `main` (Stable). Entwickelt wird auf `canary`. `beta` und `main` nie direkt pushen, keine Tags von Hand setzen, keine Releases von Hand erstellen.
- **Beta-Release** (`.github/scripts/dispatch.sh beta --checked`) nur nach einer abgeschlossenen, zusammengehörenden Aufgabe, wenn die Änderungen vollständig sind, alle Tests grün sind und `canary` auf GitHub liegt. `VERSION` und `docs/CHANGELOG.md` vorher auf die neue Version bringen. Nicht nach jedem Push oder kleinen Fix, nie mit unfertigem Stand. Erfolg erst melden, wenn das Skript den bestätigten Abschluss von GitHub ausgibt; dann Version und Tag nennen.
- **Vor jedem Beta-Release und Bypass:** Hat sich unter `desktop/` oder an `VERSION` etwas geändert, `desktop/build.sh` ausführen und `desktop/release/` mitcommitten. Die Programme werden nie von GitHub Actions gebaut.
- **Stable-Release** (`dispatch.sh stable --approved`) nur, wenn der Benutzer ihn ausdrücklich verlangt. Nie automatisch nach einem Beta-Release.
- **Beta-Bypass** (`dispatch.sh bypass --approved --reason "…"`) nur nach ausdrücklicher Anweisung oder Freigabe des Benutzers. Vorher klar sagen: `beta` wird übersprungen, der aktuelle Stand von `canary` geht direkt produktiv, es entsteht ein reguläres Stable-Release. Nie als gewöhnlicher Weg.
