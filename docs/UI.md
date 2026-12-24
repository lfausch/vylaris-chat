# Oberfläche: Entscheidungen

- Serverseiten (Verwaltung, Anmeldung, Datenschutz) erhalten Komfort über `public/assets/js/enhance.js` als reine Ergänzung. Formulare und Tabellen funktionieren auch ohne das Skript.
- Rückfrage: `data-confirm="Text"` an der Schaltfläche (oder am Formular). Die Desktop-App verlangt für solche Schaltflächen einen zweiten Klick.
- Formulare, die nur eine Datei liefern, bekommen `data-download`, damit die Schaltfläche wieder frei wird. `data-nodirty` schaltet die Warnung vor ungespeicherten Änderungen ab.
- Sortiert wird nur in Tabellen ohne Seitenblättern, sonst wäre die Reihenfolge irreführend.
- Fortschritt ohne messbaren Wert wird unbestimmt angezeigt. Es werden keine Prozentwerte erfunden.
- Keine Klick-Animationen auf Schaltflächen. Übergangswerte stehen als `--dur-fast`, `--dur` und `--ease` in `tailwind/input.css`; «Bewegung reduzieren» wird beachtet.
