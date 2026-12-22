# VylarisChat nativ (Vorschau)

Native Oberfläche in Rust mit [Slint](https://slint.dev) (Royalty-free-Lizenz, Hinweis im «Über»-Dialog). Kein Browser, kein WebView2.
Kern (Schnittstelle und Verschlüsselung) in `../core`; das Format entspricht `public/assets/js/e2ee.js`. Gegenprobe: `tests/native_interop.py`.

```
cargo build --release --target x86_64-pc-windows-gnu -p vylaris-chat-native
```

## Stand

Vorhanden: Anmeldung mit E-Mail und 2FA, Entsperren der Verschlüsselung, Chatliste, die letzten 60 Nachrichten, Textnachrichten senden.

Noch offen: Dateien und Sprachnachrichten, ältere Nachrichten, Antworten, Bearbeiten, Reaktionen, Threads, Suche, Gruppenverwaltung,
Umfragen und Termine, KI-Assistent, Einstellungen, Verschlüsselung einrichten, Single Sign-on, Benachrichtigungen, Tray,
angemeldet bleiben, Dunkelmodus, Installer.
