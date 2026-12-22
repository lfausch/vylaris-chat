# Ende-zu-Ende-Verschlüsselung

Dieses Dokument beschreibt Aufbau und Betrieb der Ende-zu-Ende-Verschlüsselung (E2EE) ab Version 2.5.0.

## Was verschlüsselt ist

Im Browser verschlüsselt werden Text, Dateinamen, Dateitypen, Anhänge, Sprachnachrichten und Entwürfe in Einzelchats, Gruppen und Notizen. Der Server speichert nur Chiffretext. Dateien liegen als Chiffretext unter Zufallsnamen und heissen auf dem Server `verschluesselt.bin`.

Nicht verschlüsselt sind Link-Vorschauen, Unterhaltungen mit dem KI-Assistenten, der Chat in Videokonferenzen sowie Umfragen, Termine, Meetings und Systemmeldungen. Siehe `docs/SECURITY.md`.

## Verfahren

Alles läuft mit WebCrypto im Browser, es werden keine Fremdbibliotheken nachgeladen.

| Zweck | Verfahren |
|---|---|
| Schlüsselpaar je Person | ECDH P-256 |
| Schutz des privaten Schlüssels | AES-256-GCM, Schlüssel aus der Passphrase per PBKDF2-SHA-256 (600 000 Runden, zufälliges Salz). Auf dem Server liegt nur die umhüllte Form. |
| Gerät entsperrt | Privater Schlüssel als **nicht exportierbarer** CryptoKey in IndexedDB («Auf diesem Gerät entsperrt lassen») |
| Unterhaltungsschlüssel | zufälliger AES-256-Schlüssel je Unterhaltung und Generation (`epoch`) |
| Verteilung an Mitglieder | je Mitglied ephemeres ECDH, HKDF-SHA-256 (Kontext mit Unterhaltung, Generation, Empfänger), AES-256-GCM |
| Nachricht | AES-256-GCM mit zufälligem IV; authentisierte Zusatzdaten `vl1\|Unterhaltung\|Generation\|Absender`. Der Empfänger prüft, dass der Absender im Inhalt dem vom Server genannten entspricht. |
| Anhang | eigener AES-256-GCM-Schlüssel je Datei, der Schlüssel steht im verschlüsselten Nachrichteninhalt |

## Ablauf

1. Die Person legt eine Passphrase fest (mindestens 10 Zeichen). Dabei entsteht das Schlüsselpaar.
2. Beim ersten Senden in einer Unterhaltung erzeugt der Browser den Unterhaltungsschlüssel und umhüllt ihn für alle Mitglieder, die ihre Verschlüsselung eingerichtet haben.
3. Mitglieder, die später einrichten, bekommen die Schlüssel (auch ältere Generationen, damit der Verlauf lesbar ist) von einem Mitglied, dessen Browser online ist. Das geschieht automatisch.
4. Verlässt ein Mitglied die Unterhaltung oder wird es entfernt, erzeugt der nächste sendende Browser eine **neue Generation**. Der Server lehnt Nachrichten mit der alten Generation ab. Das ausgeschiedene Mitglied kann neue Nachrichten nicht mehr entschlüsseln.
5. Neue Geräte fragen die Passphrase einmal ab und können danach entsperrt bleiben.

## Vertrauen und Sicherheitsnummern

Beim ersten Kontakt wird der öffentliche Schlüssel einer Person im Browser gemerkt (Vertrauen bei erster Verwendung). Ändert er sich, wird nichts mehr für diese Person umhüllt, bis die Änderung bestätigt wurde. Die **Sicherheitsnummer** ist ein Fingerabdruck des öffentlichen Schlüssels. Wer sicher sein will, vergleicht sie persönlich oder per Telefon (Unterhaltungsdetails, «Sicherheitsnummern», und Einstellungen, «Sicherheit»).

## Betrieb

* **Modus** (Administration > Sicherheit): *Aus* (Standard), *Ein* (alle werden per Hinweis zur Einrichtung aufgefordert, Nachrichten werden verschlüsselt, sobald die Person eingerichtet hat) oder *Ein und erzwungen* (unverschlüsselte Nachrichten werden in geeigneten Unterhaltungen vom Server abgelehnt). Wird die Verschlüsselung wieder ausgeschaltet, bleiben bereits verschlüsselte Nachrichten lesbar.
* **Passphrase vergessen:** Die Person kann unter Einstellungen > Sicherheit ihre Schlüssel mit dem Konto-Passwort zurücksetzen. Frühere verschlüsselte Nachrichten bleiben für sie unlesbar, bis andere Mitglieder wieder freigeben. Die Administration kann Passphrasen weder lesen noch zurücksetzen.
* **Backup und Wiederherstellung:** Gesichert wird der Chiffretext. Ohne die Passphrasen der Personen bleibt er unlesbar.
* **Aufbewahrung und Löschung** funktionieren unverändert, Löschen entfernt auch die Anhänge.
* **Meldungen:** Gemeldete verschlüsselte Nachrichten sind für die Administration nicht lesbar. Die meldende Person beschreibt das Problem.
* **Datenexport:** Enthält bei verschlüsselten Nachrichten den Chiffretext mit Kennzeichnung.
* **Benachrichtigungen:** Push und E-Mail enthalten nie Nachrichtentext («Neue Nachricht von …»).

## Grenzen

Siehe `docs/SECURITY.md`, Abschnitt «Ende-zu-Ende-Verschlüsselung». Wichtigste Punkte: Der Browser lädt den Code vom Server, ein vollständig kompromittierter Server könnte ihn manipulieren. Metadaten sind sichtbar. Verlorene Passphrasen lassen sich nicht wiederherstellen.
