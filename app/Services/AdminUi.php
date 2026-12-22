<?php
declare(strict_types=1);

namespace App\Services;

/**
 * Ergänzt die Verwaltungsseiten an einer Stelle um Symbole: Abschnittstitel, Feldbeschriftungen,
 * Schalterzeilen und Knöpfe. So sehen alle Seiten gleich aus, auch in der Desktop-App,
 * die dieselben Seiten liest und die Symbole übernimmt.
 */
final class AdminUi
{
    /** Reihenfolge zählt: der erste Treffer gewinnt. */
    private const WORDS = [
        'logo|gruppenbild|profilbild' => 'image', 'akzent|farbe' => 'palette', 'firmenname|verantwortlich|organisation' => 'buildings',
        'passphrase|client-secret|geheimnis|schlüssel|api-' => 'key', 'passwort' => 'lock-alt', 'e-mail|mail|smtp|absender|testempfänger' => 'envelope',
        'benutzername|anzeigename|absendername|person|benutzer|konto' => 'user', 'rolle' => 'id-card', 'gruppe|mitglied' => 'group',
        'domain|url|endpunkt|aussteller|server|hosting' => 'globe', 'port' => 'plug', 'verschlüssel|sicherheit|2fa|zwei-faktor|sperre' => 'shield-quarter',
        'datum|zugang bis|gültigkeit|von$|^von|bis$|am$|kenntnisnahme|zeitpunkt' => 'calendar', 'minuten|sekunden|tage|frist|zeitlimit|stunde|dauer' => 'time-five',
        'datei|upload|csv' => 'file', 'link' => 'link', 'sprachnachricht' => 'microphone', 'push|benachrichtig' => 'bell', 'video|meeting|konferenz' => 'video',
        'ki|modell|prompt|temperatur|kontext|antwortlänge' => 'bot', 'backup|sicherung|aufbewahr|behalten' => 'archive', 'protokoll|aktion' => 'list-ul',
        'update|kanal|version|rückbau' => 'cloud-download', 'datenschutz|recht|dienstleister|vertretung|behörde|aufsicht' => 'lock-alt',
        'risiko|vorfall|fehler|alarm' => 'error', 'status' => 'info-circle', 'sso|einmalanmeldung|anmeld' => 'log-in', 'registrier' => 'user-plus',
        'wartung|bereinigung' => 'wrench', 'echtzeit' => 'pulse', 'zustand|system' => 'server', 'einladen|einladung' => 'user-plus',
        'notiz|hinweis|beschreibung|antwort|massnahmen|ergebnis|auflagen|passiert' => 'note', 'anfrage' => 'message-square-detail',
        'test|prüf|checkliste' => 'check-shield', 'ereignis' => 'history', 'einstellung|einrichtung' => 'cog',
    ];

    private const BUTTONS = [
        'speichern|vermerken|übernehmen' => 'save', 'testen|test' => 'send', 'löschen|entfernen' => 'trash', 'download|herunterladen|exportieren' => 'download',
        'prüfen' => 'search-alt', 'filtern|suchen' => 'filter-alt', 'zurücksetzen' => 'reset', 'einladen' => 'user-plus', 'anlegen|erfassen|erstellen' => 'plus',
        'verwalten' => 'edit', 'details' => 'show', 'zurückziehen|ablehnen|schliessen' => 'x', 'aufheben' => 'lock-open-alt',
        'importieren' => 'upload', 'ausführen|starten' => 'play', 'verstanden' => 'check', 'alle' => 'list-ul', 'offen' => 'time-five',
    ];

    public static function decorate(string $html): string
    {
        // Abschnittstitel mit farbigem Symbolfeld
        $html = (string) preg_replace_callback('~<(h[23])\b([^>]*)>(.*?)</\1>~su', static function (array $m): string {
            if (str_contains($m[2], 'sr-only') || str_contains($m[3], '<i ')) {
                return $m[0];
            }
            $icon = self::find(self::WORDS, self::plain($m[3])) ?? 'slider-alt';
            return '<' . $m[1] . self::withClass($m[2], 'sec-head') . '>' . self::icon($icon, 'sec-ico') . '<span class="min-w-0">' . $m[3] . '</span></' . $m[1] . '>';
        }, $html);

        // Feldbeschriftungen
        $html = (string) preg_replace_callback('~<(label|span|legend)\b([^>]*\bclass="label[^"]*"[^>]*)>(.*?)</\1>~su', static function (array $m): string {
            if (str_contains($m[3], '<i ')) {
                return $m[0];
            }
            $icon = self::find(self::WORDS, self::plain($m[3])) ?? 'edit-alt';
            return '<' . $m[1] . $m[2] . '>' . self::icon($icon, 'label-ico') . $m[3] . '</' . $m[1] . '>';
        }, $html);

        // Schalterzeilen (Mehrfachauswahlen mit name="…[]" bleiben Häkchenlisten)
        $html = (string) preg_replace_callback('~<label\b([^>]*)>\s*(<input\b(?:<\?.*?\?>|[^>])*type="checkbox"[^>]*>)(.*?)</label>~su', static function (array $m): string {
            if (preg_match('~name="[^"]*\[\]"~', $m[2])) {
                return $m[0];
            }
            // Nur der Titel entscheidet über das Symbol, nicht die Erklärung darunter.
            $title = preg_match('~<(?:strong|span class="font-medium")>(.*?)</~su', $m[3], $t) ? $t[1] : $m[3];
            $icon = self::find(self::WORDS, self::plain($title)) ?? 'slider-alt';
            return '<label' . self::withClass($m[1], 'set-row') . '>' . self::icon($icon, 'set-ico') . $m[2] . $m[3] . '</label>';
        }, $html);

        // Knöpfe ohne Symbol
        return (string) preg_replace_callback('~<(button|a)\b([^>]*\bclass="btn [^"]*"[^>]*)>([^<]+)</\1>~su', static function (array $m): string {
            $icon = self::find(self::BUTTONS, self::plain($m[3]));
            return $icon === null ? $m[0] : '<' . $m[1] . $m[2] . '>' . self::icon($icon, 'text-base') . $m[3] . '</' . $m[1] . '>';
        }, $html);
    }

    /** @param array<string,string> $map */
    private static function find(array $map, string $text): ?string
    {
        foreach ($map as $pattern => $icon) {
            if (preg_match('~(' . $pattern . ')~u', $text)) {
                return $icon;
            }
        }
        return null;
    }

    private static function plain(string $html): string
    {
        return mb_strtolower(trim(html_entity_decode(strip_tags($html), ENT_QUOTES | ENT_HTML5)));
    }

    private static function icon(string $name, string $class): string
    {
        return '<i class="bx bx-' . $name . ' ' . $class . '" aria-hidden="true"></i>';
    }

    private static function withClass(string $attrs, string $class): string
    {
        return str_contains($attrs, 'class="') ? str_replace('class="', 'class="' . $class . ' ', $attrs) : $attrs . ' class="' . $class . '"';
    }
}
