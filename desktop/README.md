# VylarisChat für Windows und Linux

Native App in Rust mit Slint. Sie spricht direkt mit der Schnittstelle deines VylarisChat-Servers; kein Browser, keine WebView.

## Installieren

- **Windows:** `VylarisChat-Setup.exe` ausführen (pro Benutzer, ohne Administratorrechte). Unbeaufsichtigt: `VylarisChat-Setup.exe --silent --server=https://chat.example.ch`
- **Linux:** `chmod +x VylarisChat-linux-x86_64 && ./VylarisChat-linux-x86_64 --install` (entfernen: `--uninstall`). Benötigt eine aktuelle Distribution (ab Stand Ubuntu 24.04).

Die Dateien sind nicht signiert; Windows SmartScreen warnt beim ersten Start.

## Auto-Update

Die App sucht beim Start und alle sechs Stunden in den GitHub-Releases nach Updates. Kanal im Menü: **Stable** oder **Beta** (auch Vorabversionen). Der Download wird gegen `SHA256SUMS` geprüft; aktiv wird er nach «Neu starten». Die Prüfsumme schützt vor beschädigten Downloads, ist aber keine Signatur: Wer Releases im Repository veröffentlichen kann, kann Updates verteilen.

## Funktionen

Die App kann, was die Webversion kann:

- Anmeldung mit Passwort und 2FA-Code oder über den Browser (auch Single Sign-on), erzwungener Passwortwechsel und 2FA-Einrichtung
- Chats, Gruppen und ihre Verwaltung, Antworten, Threads, Formatierung, Erwähnungen, Entwürfe, Reaktionen, Anheften, Lesezeichen, Erinnerungen, Weiterleiten, Mehrfachauswahl, Melden
- Dateien, Bild- und Linkvorschauen, Sprachnachrichten, Umfragen, Termine, Suche, Mitteilungen und Desktop-Benachrichtigungen
- Einstellungen, Profilbild, Design, Geräte, Datenexport, Datenschutzanfragen, Konto löschen
- Ende-zu-Ende-Verschlüsselung samt Sicherheitsnummern (kompatibel zur Webversion)
- Administration (dieselben Formulare wie im Web, in der App dargestellt)

Unterschiede zur Webversion:

- Videomeetings laufen im Browser; die App öffnet den Beitrittslink.
- Registrierung, Passwort vergessen und Datenschutzerklärung stehen als Links auf der Anmeldeseite.
- Verwaltungsseiten sind einfacher dargestellt (untereinander, ohne Diagramme und Tabellenlayout).

## Lokale Daten

Sitzung und Geräteschlüssel: unter Windows mit DPAPI an das Benutzerkonto gebunden (`%APPDATA%\VylarisChat`), unter Linux in `~/.config/VylarisChat` (Ordner 0700, Dateien 0600, nicht zusätzlich verschlüsselt). Abmelden löscht beides.

## Bauen und veröffentlichen

```
rustup target add x86_64-pc-windows-gnu
apt-get install gcc-mingw-w64-x86-64
./build.sh
git add release && git commit
```

Die Programme baut nicht GitHub Actions: Die Release-Pipeline prüft nur, dass `release/` zum Quellstand und zu `VERSION` passt, und hängt die Dateien an.
