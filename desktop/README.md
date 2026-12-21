# VylarisChat Desktop (Windows)

Schlanke Windows-App in Rust, die den eigenen VylarisChat-Server in einem eigenen Fenster anzeigt (Microsoft Edge WebView2), mit eigenem Installer.

## Bauen (unter Linux)

```
rustup target add x86_64-pc-windows-gnu
apt-get install gcc-mingw-w64-x86-64
./build.sh
```

Ergebnis: `dist/VylarisChat-Setup-<Version>.exe`. Die Version kommt aus `../VERSION`.

## Installer

- Installation pro Benutzer nach `%LOCALAPPDATA%\Programs\VylarisChat`, ohne Administratorrechte.
- Unbeaufsichtigt: `VylarisChat-Setup.exe --silent --server=https://chat.example.ch`
- Deinstallation über «Installierte Apps» in Windows. Anmeldung und Geräteschlüssel bleiben erhalten, ausser man wählt das Löschen.

## Verhalten

- Nur HTTPS (HTTP nur für `localhost`).
- Im Fenster wird nur der eingestellte Server geladen; andere Links öffnen im Standardbrowser. Leitet der Server auf eine andere Domain um, muss diese als Serveradresse eingetragen werden.
- Serveradresse ändern: Startmenü-Eintrag «VylarisChat Serveradresse».
- Benötigt die WebView2-Laufzeit (auf Windows 11 vorhanden).
- Die Dateien sind nicht signiert; Windows SmartScreen warnt beim ersten Start.
