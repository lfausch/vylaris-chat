<?php
declare(strict_types=1);

namespace App\Controllers;

use App\Core\Controller;
use App\Core\Request;
use App\Core\Response;
use App\Models\User;
use App\Services\Auth;
use App\Services\RateLimiter;

/**
 * Anmeldung der Desktop-App über den Browser (auch Single Sign-on), nach dem Muster RFC 8252 mit PKCE:
 * Die App wartet auf 127.0.0.1, der angemeldete Mensch bestätigt im Browser, die App tauscht den
 * Einmalcode zusammen mit ihrem Geheimnis gegen eine eigene Sitzung. Der Code geht nur an den eigenen Rechner.
 */
final class AppLoginController extends Controller
{
    private const TTL = 120;

    public function show(Request $r): Response
    {
        $params = $this->params($r);
        if ($params === null) {
            return $this->message('Ungültiger Aufruf', 'Bitte starte die Anmeldung erneut aus der Desktop-App.', 'error', 422);
        }
        if (!Auth::user()) {
            return Response::redirect(url('login') . '?next=' . rawurlencode('/app-login?' . http_build_query($params)));
        }
        return $this->view('auth/app_login', ['title' => 'Desktop-App anmelden', 'params' => $params, 'target' => null, 'user' => Auth::user()], 'layouts/auth');
    }

    public function approve(Request $r): Response
    {
        $params = $this->params($r);
        $user = $this->user();
        if ($params === null) {
            return $this->message('Ungültiger Aufruf', 'Bitte starte die Anmeldung erneut aus der Desktop-App.', 'error', 422);
        }
        $code = bin2hex(random_bytes(32));
        $dir = $this->dir();
        foreach (glob($dir . '/*.json') ?: [] as $old) {
            if (filemtime($old) < time() - self::TTL) {
                @unlink($old);
            }
        }
        file_put_contents($dir . '/' . hash('sha256', $code) . '.json', json_encode(['user' => (int) $user['id'], 'challenge' => $params['challenge'], 'expires' => time() + self::TTL]), LOCK_EX);
        $target = 'http://127.0.0.1:' . $params['port'] . '/?' . http_build_query(['code' => $code, 'state' => $params['state']]);
        return $this->view('auth/app_login', ['title' => 'Desktop-App anmelden', 'params' => $params, 'target' => $target, 'user' => $user], 'layouts/auth');
    }

    /** Ohne Sitzung und ohne CSRF: geschützt durch den Einmalcode und das Geheimnis der App. */
    public function token(Request $r): Response
    {
        // Kein CSRF-Token möglich (die App hat noch keine Sitzung). Diesen Kopf kann ein fremdes Formular
        // nicht setzen; so lässt sich niemand unbemerkt in ein fremdes Konto einloggen.
        if ($r->header('X-Requested-With') !== 'XMLHttpRequest') {
            return $this->json(['error' => 'Ungültige Anfrage.'], 403);
        }
        if (!RateLimiter::hit('app_login', client_ip(), 20, 300)) {
            return $this->json(['error' => 'Zu viele Versuche. Bitte warte einen Moment.'], 429);
        }
        $code = $r->str('code', '', 64);
        $verifier = $r->str('verifier', '', 128);
        $file = $this->dir() . '/' . hash('sha256', $code) . '.json';
        $data = $code !== '' && is_file($file) ? json_decode((string) file_get_contents($file), true) : null;
        // Jeder Code gilt genau einmal: erst löschen, dann prüfen.
        if (!is_array($data) || !@unlink($file) || $data['expires'] < time() || !hash_equals((string) $data['challenge'], hash('sha256', $verifier))) {
            return $this->json(['error' => 'Die Anmeldung ist abgelaufen oder ungültig.'], 403);
        }
        $user = User::find((int) $data['user']);
        if (!$user || !(int) $user['is_active']) {
            return $this->json(['error' => 'Dieses Konto kann sich nicht anmelden.'], 403);
        }
        Auth::finishLogin($user, 'desktop');
        return $this->json(['ok' => true]);
    }

    /** @return array{port:int,challenge:string,state:string}|null */
    private function params(Request $r): ?array
    {
        $port = $r->int('port');
        $challenge = $r->str('challenge', '', 64);
        $state = $r->str('state', '', 64);
        if ($port < 1024 || $port > 65535 || !preg_match('/^[a-f0-9]{64}$/', $challenge) || !preg_match('/^[a-f0-9]{16,64}$/', $state)) {
            return null;
        }
        return ['port' => $port, 'challenge' => $challenge, 'state' => $state];
    }

    private function dir(): string
    {
        $dir = storage_path('cache/applogin');
        if (!is_dir($dir)) {
            mkdir($dir, 0700, true);
        }
        return $dir;
    }

    private function message(string $heading, string $text, string $tone, int $status): Response
    {
        return $this->view('auth/message', ['title' => $heading, 'heading' => $heading, 'text' => $text, 'tone' => $tone], 'layouts/auth', $status);
    }
}
