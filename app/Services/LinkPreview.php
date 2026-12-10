<?php
declare(strict_types=1);

namespace App\Services;

use App\Core\Database;

/**
 * Link-Vorschau (Titel, Beschreibung, Bild). Der Abruf erfolgt ausschliesslich durch den Server, nie durch den Browser der Mitglieder.
 * Schutz gegen Zugriffe auf interne Adressen (SSRF): nur http/https auf Standardports, jede Zieladresse (auch nach Weiterleitungen)
 * wird aufgelöst und gegen private/reservierte Bereiche geprüft, die Verbindung wird auf die geprüfte Adresse festgelegt.
 */
final class LinkPreview
{
    private const TTL_DAYS = 14;
    private const MAX_HTML = 300000;
    private const MAX_IMAGE = 1500000;
    private const MAX_REDIRECTS = 3;

    public static function enabled(): bool
    {
        return Settings::bool('link_previews_enabled') && function_exists('curl_init');
    }

    /** @return array{title:?string,description:?string,site:?string,image:?string}|null */
    public static function get(string $url): ?array
    {
        $url = self::normalize($url);
        if ($url === null) {
            return null;
        }
        $hash = hash('sha256', $url);
        $row = Database::one('SELECT * FROM link_previews WHERE url_hash = ?', [$hash]);
        if ($row && strtotime($row['fetched_at'] . ' UTC') > time() - self::TTL_DAYS * 86400) {
            return self::view($row);
        }
        $data = self::fetchPage($url);
        $imageFile = null;
        if ($data && $data['image']) {
            $imageFile = self::storeImage($data['image'], $hash);
        }
        Database::exec(
            'REPLACE INTO link_previews (url_hash, url, title, description, site_name, image_file, fetched_at) VALUES (?,?,?,?,?,?,?)',
            [$hash, mb_substr($url, 0, 2048), $data['title'] ?? null, $data['description'] ?? null, $data['site'] ?? null, $imageFile, now()]
        );
        return self::view(Database::one('SELECT * FROM link_previews WHERE url_hash = ?', [$hash]) ?? []);
    }

    private static function view(array $row): ?array
    {
        if (empty($row) || ($row['title'] === null && $row['description'] === null)) {
            return null;
        }
        return [
            'title' => $row['title'],
            'description' => $row['description'],
            'site' => $row['site_name'],
            'image' => $row['image_file'] ? $row['url_hash'] : null,
        ];
    }

    /** Pfad eines gespeicherten Vorschaubilds (nur per Hash aus der Datenbank, nie per Dateiname von aussen). */
    public static function imagePath(string $hash): ?string
    {
        if (!preg_match('/^[a-f0-9]{64}$/', $hash)) {
            return null;
        }
        $file = Database::value('SELECT image_file FROM link_previews WHERE url_hash = ?', [$hash]);
        if (!$file || !preg_match('/^[a-f0-9]{64}$/', (string) $file)) {
            return null;
        }
        $path = storage_path('cache/previews/' . $file);
        return is_file($path) ? $path : null;
    }

    public static function normalize(string $url): ?string
    {
        $url = trim($url);
        if ($url === '' || strlen($url) > 2000 || !preg_match('~^https?://~i', $url)) {
            return null;
        }
        $p = parse_url($url);
        if (!$p || empty($p['host']) || isset($p['user']) || isset($p['pass'])) {
            return null;
        }
        $port = $p['port'] ?? null;
        if ($port !== null && !in_array((int) $port, [80, 443, 8080, 8443], true)) {
            return null;
        }
        unset($p['fragment']);
        return $url;
    }

    /** Ist die IP-Adresse öffentlich erreichbar (keine private, Loopback-, Link-Local- oder reservierte Adresse)? */
    public static function publicIp(string $ip): bool
    {
        return filter_var($ip, FILTER_VALIDATE_IP, FILTER_FLAG_NO_PRIV_RANGE | FILTER_FLAG_NO_RES_RANGE) !== false
            && !preg_match('/^(::1|fe80:|fc|fd|::ffff:)/i', $ip) && !str_starts_with($ip, '169.254.') && !str_starts_with($ip, '100.64.');
    }

    /** @return string[] */
    private static function resolve(string $host): array
    {
        if (filter_var($host, FILTER_VALIDATE_IP)) {
            return [$host];
        }
        $ips = [];
        foreach ((array) @gethostbynamel($host) as $ip) {
            $ips[] = $ip;
        }
        foreach ((array) @dns_get_record($host, DNS_AAAA) as $r) {
            if (!empty($r['ipv6'])) {
                $ips[] = $r['ipv6'];
            }
        }
        return array_values(array_unique($ips));
    }

    /**
     * Ruft eine URL ab (mit Grössenlimit und manuell geprüften Weiterleitungen).
     * @return array{status:int,type:string,body:string,url:string}|null
     */
    private static function request(string $url, int $limit, string $accept): ?array
    {
        for ($i = 0; $i <= self::MAX_REDIRECTS; $i++) {
            $norm = self::normalize($url);
            if ($norm === null) {
                return null;
            }
            $p = parse_url($norm);
            $host = (string) $p['host'];
            $https = strtolower((string) $p['scheme']) === 'https';
            $port = (int) ($p['port'] ?? ($https ? 443 : 80));
            $ips = self::resolve(trim($host, '[]'));
            if (!$ips) {
                return null;
            }
            foreach ($ips as $ip) {
                if (!self::publicIp($ip)) {
                    return null;
                }
            }
            $body = '';
            $headers = [];
            $ch = curl_init($norm);
            curl_setopt_array($ch, [
                CURLOPT_RETURNTRANSFER => true,
                CURLOPT_FOLLOWLOCATION => false,
                CURLOPT_TIMEOUT => 6,
                CURLOPT_CONNECTTIMEOUT => 3,
                CURLOPT_PROTOCOLS => CURLPROTO_HTTP | CURLPROTO_HTTPS,
                CURLOPT_RESOLVE => [$host . ':' . $port . ':' . (str_contains($ips[0], ':') ? '[' . $ips[0] . ']' : $ips[0])],
                CURLOPT_HTTPHEADER => ['Accept: ' . $accept, 'Accept-Language: de,en;q=0.7'],
                CURLOPT_USERAGENT => 'Mozilla/5.0 (compatible; LinkPreviewBot/1.0)',
                CURLOPT_ENCODING => '',
                CURLOPT_HEADERFUNCTION => static function ($c, string $h) use (&$headers): int {
                    if (str_contains($h, ':')) {
                        [$k, $v] = explode(':', $h, 2);
                        $headers[strtolower(trim($k))] = trim($v);
                    }
                    return strlen($h);
                },
                CURLOPT_WRITEFUNCTION => static function ($c, string $d) use (&$body, $limit): int {
                    $body .= $d;
                    return strlen($body) > $limit ? -1 : strlen($d);
                },
            ]);
            curl_exec($ch);
            $status = (int) curl_getinfo($ch, CURLINFO_HTTP_CODE);
            curl_close($ch);
            if ($status >= 300 && $status < 400 && !empty($headers['location'])) {
                $url = self::absolute((string) $headers['location'], $norm);
                continue;
            }
            if ($status < 200 || $status >= 300) {
                return null;
            }
            return ['status' => $status, 'type' => strtolower((string) ($headers['content-type'] ?? '')), 'body' => $body, 'url' => $norm];
        }
        return null;
    }

    private static function fetchPage(string $url): ?array
    {
        $res = self::request($url, self::MAX_HTML, 'text/html,application/xhtml+xml');
        if (!$res || !str_contains($res['type'], 'html')) {
            return null;
        }
        return self::parse($res['body'], $res['url']);
    }

    /** Liest Titel, Beschreibung, Seitenname und Bild aus dem Kopf einer HTML-Seite. */
    public static function parse(string $html, string $baseUrl): ?array
    {
        $html = mb_convert_encoding(substr($html, 0, self::MAX_HTML), 'UTF-8', 'UTF-8,ISO-8859-1,Windows-1252');
        $prev = libxml_use_internal_errors(true);
        $doc = new \DOMDocument();
        $doc->loadHTML('<?xml encoding="utf-8"?>' . $html, LIBXML_NONET | LIBXML_NOERROR | LIBXML_NOWARNING);
        libxml_clear_errors();
        libxml_use_internal_errors($prev);
        $meta = [];
        foreach ($doc->getElementsByTagName('meta') as $m) {
            $k = strtolower($m->getAttribute('property') ?: $m->getAttribute('name'));
            $v = trim($m->getAttribute('content'));
            if ($k !== '' && $v !== '' && !isset($meta[$k])) {
                $meta[$k] = $v;
            }
        }
        $titleTag = $doc->getElementsByTagName('title')->item(0);
        $clean = static fn (?string $s, int $max): ?string => $s === null || trim($s) === '' ? null : mb_substr(trim(preg_replace('/\s+/u', ' ', html_entity_decode($s, ENT_QUOTES | ENT_HTML5, 'UTF-8')) ?? ''), 0, $max);
        $title = $clean($meta['og:title'] ?? $meta['twitter:title'] ?? ($titleTag?->textContent), 300);
        $desc = $clean($meta['og:description'] ?? $meta['twitter:description'] ?? $meta['description'] ?? null, 500);
        $site = $clean($meta['og:site_name'] ?? null, 120);
        $image = $meta['og:image'] ?? $meta['twitter:image'] ?? null;
        $image = $image ? self::absolute($image, $baseUrl) : null;
        if ($title === null && $desc === null) {
            return null;
        }
        return ['title' => $title, 'description' => $desc, 'site' => $site, 'image' => $image];
    }

    public static function absolute(string $ref, string $base): string
    {
        if (preg_match('~^https?://~i', $ref)) {
            return $ref;
        }
        $p = parse_url($base);
        $origin = $p['scheme'] . '://' . $p['host'] . (isset($p['port']) ? ':' . $p['port'] : '');
        if (str_starts_with($ref, '//')) {
            return $p['scheme'] . ':' . $ref;
        }
        if (str_starts_with($ref, '/')) {
            return $origin . $ref;
        }
        $dir = preg_replace('~/[^/]*$~', '/', $p['path'] ?? '/') ?: '/';
        return $origin . $dir . $ref;
    }

    private static function storeImage(string $imageUrl, string $hash): ?string
    {
        $res = self::request($imageUrl, self::MAX_IMAGE, 'image/*');
        if (!$res || !str_starts_with($res['type'], 'image/') || $res['body'] === '') {
            return null;
        }
        $info = @getimagesizefromstring($res['body']);
        if (!$info || !in_array($info[2], [IMAGETYPE_JPEG, IMAGETYPE_PNG, IMAGETYPE_GIF, IMAGETYPE_WEBP], true) || $info[0] > 6000 || $info[1] > 6000) {
            return null;
        }
        $dir = storage_path('cache/previews');
        if (!is_dir($dir) && !@mkdir($dir, 0775, true) && !is_dir($dir)) {
            return null;
        }
        $name = hash('sha256', $hash . 'img');
        return file_put_contents($dir . '/' . $name, $res['body']) !== false ? $name : null;
    }

    /** Alte Vorschauen samt Bildern entfernen (Retention). */
    public static function purge(): void
    {
        $old = Database::all('SELECT url_hash, image_file FROM link_previews WHERE fetched_at < ?', [gmdate('Y-m-d H:i:s', time() - 30 * 86400)]);
        foreach ($old as $r) {
            if ($r['image_file'] && preg_match('/^[a-f0-9]{64}$/', (string) $r['image_file'])) {
                @unlink(storage_path('cache/previews/' . $r['image_file']));
            }
            Database::exec('DELETE FROM link_previews WHERE url_hash = ?', [$r['url_hash']]);
        }
    }
}
