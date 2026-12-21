<?php
declare(strict_types=1);

namespace App\Controllers\Api;

use App\Core\Controller;
use App\Core\HttpException;
use App\Core\Request;
use App\Core\Response;
use App\Services\E2ee;

/** Schlüsselverwaltung der Ende-zu-Ende-Verschlüsselung. Der Server sieht nur öffentliche und umhüllte Schlüssel. */
final class E2eeController extends Controller
{
    public function status(Request $r): Response
    {
        $uid = (int) $this->user()['id'];
        $k = E2ee::keysOf($uid);
        return $this->json([
            'mode' => E2ee::mode(),
            'has_keys' => $k !== null,
            'public_key' => $k['public_key'] ?? null,
            'key_version' => $k !== null ? (int) $k['key_version'] : null,
            'wrapped_private' => $k['wrapped_private'] ?? null,
            'keys' => $k !== null ? E2ee::myKeys($uid) : [],
        ]);
    }

    public function setup(Request $r): Response
    {
        if (!E2ee::enabled()) {
            throw new HttpException(422, 'Die Ende-zu-Ende-Verschlüsselung ist deaktiviert.');
        }
        E2ee::setup((int) $this->user()['id'], $r->str('public_key', '', 300), $r->str('wrapped_private', '', 8000));
        return $this->json(['ok' => true], 201);
    }

    public function rewrap(Request $r): Response
    {
        E2ee::rewrap((int) $this->user()['id'], $r->str('wrapped_private', '', 8000));
        return $this->json(['ok' => true]);
    }

    public function reset(Request $r): Response
    {
        $u = $this->user();
        if (!password_verify($r->str('password', '', 500), $u['password_hash'])) {
            throw new HttpException(422, 'Das Passwort ist falsch.');
        }
        E2ee::reset((int) $u['id']);
        return $this->json(['ok' => true]);
    }

    public function publicKeys(Request $r): Response
    {
        return $this->json(['keys' => array_values(E2ee::publicKeys($r->intList('user_ids')))]);
    }

    public function pending(Request $r): Response
    {
        return $this->json(['pending' => E2ee::pending((int) $this->user()['id'])]);
    }

    public function state(Request $r): Response
    {
        return $this->json(E2ee::state((int) ($r->params['id'] ?? 0), (int) $this->user()['id']));
    }

    public function storeKeys(Request $r): Response
    {
        $wraps = $r->input('wraps', []);
        E2ee::storeWraps(
            (int) ($r->params['id'] ?? 0), (int) $this->user()['id'], $r->int('epoch'),
            is_array($wraps) ? $wraps : [], (bool) $r->input('new_epoch', false)
        );
        return $this->json(['ok' => true]);
    }
}
