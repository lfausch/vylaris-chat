<?php
declare(strict_types=1);

namespace App\Services;

use App\Core\Database;
use App\Core\HttpException;

/**
 * Ende-zu-Ende-Verschlüsselung: Der Server speichert nur öffentliche Schlüssel, vom Passwort der Person umhüllte private Schlüssel
 * und pro Unterhaltung und Mitglied umhüllte Unterhaltungsschlüssel. Ver- und Entschlüsseln geschieht ausschliesslich im Browser.
 * Der Server sieht nie Klartext, nie ein Passwort und nie einen Schlüssel im Klartext.
 */
final class E2ee
{
    public const MODES = ['off', 'optional', 'required'];

    /** off = nichts verschlüsseln, optional = verschlüsseln wo möglich, required = unverschlüsselte Nachrichten in geeigneten Unterhaltungen ablehnen. */
    public static function mode(): string
    {
        $m = Settings::get('e2ee_mode');
        return in_array($m, self::MODES, true) ? $m : 'optional';
    }

    public static function enabled(): bool
    {
        return self::mode() !== 'off';
    }

    /** Eine Unterhaltung kann Ende-zu-Ende verschlüsselt sein, wenn kein KI-Assistent Mitglied ist (dieser müsste mitlesen). */
    public static function eligible(int $conversationId): bool
    {
        $c = Chat::conversation($conversationId);
        if (!$c || !in_array($c['type'], ['direct', 'group', 'notes'], true)) {
            return false;
        }
        return !Database::value(
            'SELECT 1 FROM conversation_members cm JOIN users u ON u.id = cm.user_id WHERE cm.conversation_id = ? AND cm.left_at IS NULL AND u.is_bot = 1 LIMIT 1',
            [$conversationId]
        );
    }

    /** Grobe Formprüfung für Base64/Base64url-Texte und JSON-Hüllen. */
    public static function token(string $s, int $max): string
    {
        $s = trim($s);
        if ($s === '' || strlen($s) > $max || !preg_match('/^[A-Za-z0-9+\/=_-]+$/', $s)) {
            throw new HttpException(422, 'Ungültige Schlüsseldaten.');
        }
        return $s;
    }

    /** @param string $json JSON-Objekt (umhüllter Schlüssel), nur auf Form und Länge geprüft */
    public static function envelope(string $json, int $max = 6000): string
    {
        $d = json_decode($json, true);
        if (!is_array($d) || strlen($json) > $max) {
            throw new HttpException(422, 'Ungültige Schlüsseldaten.');
        }
        foreach ($d as $v) {
            if (!is_scalar($v)) {
                throw new HttpException(422, 'Ungültige Schlüsseldaten.');
            }
        }
        return $json;
    }

    /** @return array<string,mixed>|null */
    public static function keysOf(int $userId): ?array
    {
        return Database::one('SELECT * FROM user_keys WHERE user_id = ?', [$userId]);
    }

    public static function setup(int $userId, string $publicKey, string $wrappedPrivate): void
    {
        $publicKey = self::token($publicKey, 200);
        $wrappedPrivate = self::envelope($wrappedPrivate);
        if (self::keysOf($userId)) {
            throw new HttpException(409, 'Die Verschlüsselung ist bereits eingerichtet.');
        }
        Database::exec('INSERT INTO user_keys (user_id, public_key, key_version, wrapped_private, created_at, updated_at) VALUES (?,?,1,?,?,?)', [$userId, $publicKey, $wrappedPrivate, now(), now()]);
        Audit::log('e2ee.setup', $userId);
    }

    public static function rewrap(int $userId, string $wrappedPrivate): void
    {
        $n = Database::exec('UPDATE user_keys SET wrapped_private = ?, updated_at = ? WHERE user_id = ?', [self::envelope($wrappedPrivate), now(), $userId]);
        if ($n === 0 && !self::keysOf($userId)) {
            throw new HttpException(404, 'Die Verschlüsselung ist noch nicht eingerichtet.');
        }
        Audit::log('e2ee.passphrase_changed', $userId);
    }

    /** Schlüsselpaar verwerfen (Passphrase vergessen): Ältere verschlüsselte Nachrichten bleiben unlesbar, bis andere Mitglieder neu freigeben. */
    public static function reset(int $userId): void
    {
        Database::transaction(function () use ($userId) {
            Database::exec('DELETE FROM conversation_keys WHERE user_id = ?', [$userId]);
            Database::exec('DELETE FROM user_keys WHERE user_id = ?', [$userId]);
        });
        Audit::log('e2ee.reset', $userId);
    }

    /** @param list<int> $ids @return array<int,array{user_id:int,public_key:string,key_version:int}> */
    public static function publicKeys(array $ids): array
    {
        $ids = array_values(array_unique(array_map('intval', $ids)));
        if (!$ids) {
            return [];
        }
        $out = [];
        foreach (Database::all(
            'SELECT k.user_id, k.public_key, k.key_version FROM user_keys k JOIN users u ON u.id = k.user_id WHERE u.is_active = 1 AND k.user_id IN (' . Database::in($ids) . ')',
            $ids
        ) as $r) {
            $out[(int) $r['user_id']] = ['user_id' => (int) $r['user_id'], 'public_key' => $r['public_key'], 'key_version' => (int) $r['key_version']];
        }
        return $out;
    }

    /** Alle für mich umhüllten Unterhaltungsschlüssel (nur Unterhaltungen mit aktueller Mitgliedschaft). @return list<array<string,mixed>> */
    public static function myKeys(int $userId): array
    {
        return array_map(static fn (array $r): array => [
            'conversation_id' => (int) $r['conversation_id'], 'epoch' => (int) $r['epoch'], 'wrapped_key' => $r['wrapped_key'], 'wrapped_by' => $r['wrapped_by'] !== null ? (int) $r['wrapped_by'] : null,
        ], Database::all(
            'SELECT ck.* FROM conversation_keys ck JOIN conversation_members cm ON cm.conversation_id = ck.conversation_id AND cm.user_id = ck.user_id AND cm.left_at IS NULL
             WHERE ck.user_id = ? ORDER BY ck.conversation_id, ck.epoch LIMIT 6000',
            [$userId]
        ));
    }

    /** Aktive Mitglieder einer Unterhaltung mit ihrem öffentlichen Schlüssel (sofern eingerichtet). @return list<array<string,mixed>> */
    private static function memberKeys(int $conversationId): array
    {
        return Database::all(
            'SELECT cm.user_id, k.public_key, k.key_version,
                    (SELECT 1 FROM conversation_keys ck WHERE ck.conversation_id = cm.conversation_id AND ck.user_id = cm.user_id AND ck.epoch = (SELECT e2ee_epoch FROM conversations WHERE id = cm.conversation_id)) AS has_current
             FROM conversation_members cm JOIN users u ON u.id = cm.user_id AND u.is_active = 1 AND u.is_bot = 0
             LEFT JOIN user_keys k ON k.user_id = cm.user_id
             WHERE cm.conversation_id = ? AND cm.left_at IS NULL',
            [$conversationId]
        );
    }

    /** Muss der Schlüssel erneuert werden, weil ein Schlüsselinhaber nicht mehr Mitglied ist? */
    private static function stale(int $conversationId): bool
    {
        return (bool) Database::value(
            'SELECT 1 FROM conversation_keys ck JOIN conversations c ON c.id = ck.conversation_id AND ck.epoch = c.e2ee_epoch
             JOIN users u ON u.id = ck.user_id
             LEFT JOIN conversation_members cm ON cm.conversation_id = ck.conversation_id AND cm.user_id = ck.user_id AND cm.left_at IS NULL
             WHERE ck.conversation_id = ? AND (cm.id IS NULL OR u.is_active = 0) LIMIT 1',
            [$conversationId]
        );
    }

    /** Zustand einer Unterhaltung für den Client. @return array<string,mixed> */
    public static function state(int $conversationId, int $userId): array
    {
        Chat::requireMember($conversationId, $userId);
        $c = Chat::conversation($conversationId);
        $epoch = (int) ($c['e2ee_epoch'] ?? 0);
        $members = [];
        foreach (self::memberKeys($conversationId) as $m) {
            $members[] = ['user_id' => (int) $m['user_id'], 'public_key' => $m['public_key'], 'key_version' => $m['key_version'] !== null ? (int) $m['key_version'] : null, 'has_current' => (bool) $m['has_current']];
        }
        return [
            'mode' => self::mode(),
            'eligible' => self::eligible($conversationId),
            'epoch' => $epoch,
            'rotate' => $epoch > 0 && self::stale($conversationId),
            'members' => $members,
            'keys' => array_values(array_filter(self::myKeys($userId), static fn (array $k): bool => $k['conversation_id'] === $conversationId)),
        ];
    }

    /** Unterhaltungen, in denen ich anderen Mitgliedern Schlüssel freigeben oder erneuern sollte. @return list<array<string,mixed>> */
    public static function pending(int $userId): array
    {
        $mine = Database::all(
            'SELECT c.id, c.e2ee_epoch FROM conversations c
             JOIN conversation_members me ON me.conversation_id = c.id AND me.user_id = ? AND me.left_at IS NULL
             JOIN conversation_keys mk ON mk.conversation_id = c.id AND mk.user_id = me.user_id AND mk.epoch = c.e2ee_epoch
             WHERE c.e2ee_epoch > 0 LIMIT 300',
            [$userId]
        );
        $out = [];
        foreach ($mine as $c) {
            $cid = (int) $c['id'];
            $targets = [];
            foreach (self::memberKeys($cid) as $m) {
                if ($m['public_key'] !== null && !$m['has_current'] && (int) $m['user_id'] !== $userId) {
                    $targets[] = ['user_id' => (int) $m['user_id'], 'public_key' => $m['public_key'], 'key_version' => (int) $m['key_version']];
                }
            }
            $rotate = self::stale($cid);
            if ($targets || $rotate) {
                $out[] = ['conversation_id' => $cid, 'epoch' => (int) $c['e2ee_epoch'], 'rotate' => $rotate, 'targets' => $targets];
            }
        }
        return $out;
    }

    /**
     * Umhüllte Unterhaltungsschlüssel ablegen. Mit $newEpoch wird ein neuer Schlüssel eingeführt (erster Schlüssel oder Erneuerung nach Austritt):
     * Er muss für alle aktiven Mitglieder mit Schlüsselpaar umhüllt sein. Ohne $newEpoch werden nur fehlende Umhüllungen älterer oder aktueller
     * Schlüssel für Mitglieder ergänzt. Vorhandene Einträge werden nie überschrieben.
     * @param list<array{user_id:int,key_version:int,wrapped_key:string}> $wraps
     */
    public static function storeWraps(int $conversationId, int $userId, int $epoch, array $wraps, bool $newEpoch): void
    {
        Chat::requireMember($conversationId, $userId);
        if (!self::enabled() || !self::eligible($conversationId)) {
            throw new HttpException(422, 'Diese Unterhaltung kann nicht Ende-zu-Ende verschlüsselt werden.');
        }
        if (!self::keysOf($userId)) {
            throw new HttpException(422, 'Richte zuerst deine Verschlüsselung ein.');
        }
        if (!$wraps || count($wraps) > 1000) {
            throw new HttpException(422, 'Ungültige Schlüsseldaten.');
        }
        $members = [];
        foreach (self::memberKeys($conversationId) as $m) {
            if ($m['public_key'] !== null) {
                $members[(int) $m['user_id']] = (int) $m['key_version'];
            }
        }
        $clean = [];
        foreach ($wraps as $w) {
            $uid = (int) ($w['user_id'] ?? 0);
            if (!isset($members[$uid]) || (int) ($w['key_version'] ?? 0) !== $members[$uid]) {
                throw new HttpException(409, 'Die Mitglieder oder ihre Schlüssel haben sich geändert. Bitte versuche es erneut.');
            }
            $clean[$uid] = self::envelope((string) ($w['wrapped_key'] ?? ''));
        }
        Database::transaction(function () use ($conversationId, $userId, $epoch, $clean, $newEpoch, $members) {
            $cur = (int) Database::value('SELECT e2ee_epoch FROM conversations WHERE id = ? FOR UPDATE', [$conversationId]);
            if ($newEpoch) {
                if ($epoch !== $cur + 1) {
                    throw new HttpException(409, 'Der Unterhaltungsschlüssel wurde inzwischen erneuert.');
                }
                if ($cur > 0 && !self::stale($conversationId) && !Database::value('SELECT 1 FROM conversation_keys WHERE conversation_id = ? AND user_id = ? AND epoch = ?', [$conversationId, $userId, $cur])) {
                    throw new HttpException(403, 'Du hast keinen Zugriff auf den bisherigen Schlüssel.');
                }
                if (array_diff_key($members, $clean) || !isset($clean[$userId])) {
                    throw new HttpException(409, 'Der neue Schlüssel muss für alle Mitglieder mit eingerichteter Verschlüsselung umhüllt sein.');
                }
            } elseif ($epoch < 1 || $epoch > $cur) {
                throw new HttpException(409, 'Unbekannte Schlüsselgeneration.');
            } elseif (!Database::value('SELECT 1 FROM conversation_keys WHERE conversation_id = ? AND user_id = ? AND epoch = ?', [$conversationId, $userId, $epoch])) {
                throw new HttpException(403, 'Du hast keinen Zugriff auf diesen Schlüssel.');
            }
            foreach ($clean as $uid => $wrapped) {
                Database::exec(
                    'INSERT IGNORE INTO conversation_keys (conversation_id, user_id, epoch, wrapped_key, wrapped_by, key_version, created_at) VALUES (?,?,?,?,?,?,?)',
                    [$conversationId, $uid, $epoch, $wrapped, $userId, $members[$uid], now()]
                );
            }
            if ($newEpoch) {
                Database::exec('UPDATE conversations SET e2ee_epoch = ? WHERE id = ?', [$epoch, $conversationId]);
                // Schlüssel von Personen, die nicht mehr Mitglied sind, werden nicht mehr gebraucht
                Database::exec(
                    'DELETE ck FROM conversation_keys ck LEFT JOIN conversation_members cm ON cm.conversation_id = ck.conversation_id AND cm.user_id = ck.user_id AND cm.left_at IS NULL
                     WHERE ck.conversation_id = ? AND cm.id IS NULL',
                    [$conversationId]
                );
            }
        });
        if ($newEpoch) {
            Events::push('conversation.updated', $conversationId);
        }
    }

    /** Darf in dieser Unterhaltung verschlüsselt gesendet werden? Prüft die Generation. */
    public static function assertSendable(int $conversationId, int $epoch): void
    {
        if (!self::enabled() || !self::eligible($conversationId)) {
            throw new HttpException(422, 'Diese Unterhaltung kann nicht Ende-zu-Ende verschlüsselt werden.');
        }
        $cur = (int) (Chat::conversation($conversationId)['e2ee_epoch'] ?? 0);
        if ($epoch < 1 || $epoch !== $cur || self::stale($conversationId)) {
            throw new HttpException(409, 'Der Unterhaltungsschlüssel wurde erneuert. Bitte versuche es erneut.', ['e2ee_stale' => true]);
        }
    }

    /** Klartext in dieser Unterhaltung verboten? */
    public static function plaintextForbidden(int $conversationId): bool
    {
        return self::mode() === 'required' && self::eligible($conversationId);
    }

    /** Hülle, die der Client entschlüsselt (Feld $field des Elternobjekts wird ersetzt). @param array<string,mixed> $row @return array<string,mixed>|null */
    public static function enc(array $row, string $field = 'body'): ?array
    {
        $epoch = (int) ($row['e2ee_epoch'] ?? 0);
        if ($epoch <= 0 || ($row['deleted_at'] ?? null) !== null) {
            return null;
        }
        return ['c' => (int) $row['conversation_id'], 'e' => $epoch, 's' => (int) ($row['sender_id'] ?? 0), 'b' => (string) $row['body'], 'f' => $field];
    }
}
