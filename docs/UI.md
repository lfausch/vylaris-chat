# Oberfläche: Entscheidungen

- Serverseiten (Verwaltung, Anmeldung, Datenschutz) erhalten Komfort über `public/assets/js/enhance.js` als reine Ergänzung. Formulare und Tabellen funktionieren auch ohne das Skript.
- Rückfrage: `data-confirm="Text"` an der Schaltfläche (oder am Formular). Die Desktop-App verlangt für solche Schaltflächen einen zweiten Klick.
- Formulare, die nur eine Datei liefern, bekommen `data-download`, damit die Schaltfläche wieder frei wird. `data-nodirty` schaltet die Warnung vor ungespeicherten Änderungen ab.
- Sortiert wird nur in Tabellen ohne Seitenblättern, sonst wäre die Reihenfolge irreführend.
- Fortschritt ohne messbaren Wert wird unbestimmt angezeigt. Es werden keine Prozentwerte erfunden.
- Keine Klick-Animationen auf Schaltflächen. Übergangswerte stehen als `--dur-fast`, `--dur` und `--ease` in `tailwind/input.css`; «Bewegung reduzieren» wird beachtet.

## Ergänzungen: Barrierefreiheit, Zustände, Tabellen, Rundgang, Desktop

- **Kontrast:** Akzenttext wird im hellen Schema leicht abgedunkelt, im dunklen aufgehellt (`color-mix`), damit auch eigene Akzentfarben lesbar bleiben. Geprüft mit axe-core auf den wichtigsten Seiten und Dialogen, hell und dunkel.
- **Fehlerzustände:** `errorState()` in `ui.js` mit «Erneut versuchen». In der Desktop-App wird nur reines Laden wiederholt, nie Senden oder Speichern.
- **Sammelaktionen:** nur umkehrbare Aktionen (abmelden, deaktivieren, aktivieren). Sammel-Löschen gibt es bewusst nicht.
- **Spaltenwahl:** nur im Web; die Desktop-App stellt Tabellenzeilen als Text dar.
- **Rundgang:** startet nur auf Wunsch (`tour.js`, Desktop in `app.slint`).
