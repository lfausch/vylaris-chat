<?php
declare(strict_types=1);

namespace App\Services;

use App\Core\Database;
use App\Core\HttpException;

/** Merkliste: Nachrichten, die sich eine Person für später markiert hat (nur für sie sichtbar). */
final class Bookmarks
{
    public const MAX = 500;

    /** Merkt eine Nachricht vor oder gibt sie wieder frei. @return bool Zustand danach */
    public static function set(int $userId, int $messageId, bool $on): bool
    {
        $found = Messages::findForUser($messageId, $userId);
        $msg = $found['message'];
        if (!$on) {
            Database::exec('DELETE FROM message_bookmarks WHERE user_id = ? AND message_id = ?', [$userId, $messageId]);
            return false;
        }
        if ($msg['deleted_at'] !== null || $msg['kind'] === 'system') {
            throw new HttpException(422, 'Diese Nachricht lässt sich nicht merken.');
        }
        if ((int) Database::value('SELECT COUNT(*) FROM message_bookmarks WHERE user_id = ?', [$userId]) >= self::MAX) {
            throw new HttpException(422, 'Du hast die Höchstzahl von ' . self::MAX . ' gemerkten Nachrichten erreicht. Entferne zuerst ältere.');
        }
        Database::exec(
            'INSERT IGNORE INTO message_bookmarks (user_id, message_id, conversation_id, created_at) VALUES (?,?,?,?)',
            [$userId, $messageId, (int) $msg['conversation_id'], now()]
        );
        return true;
    }

    /**
     * Gemerkte Nachrichten, neueste Markierung zuerst. Nur aus Unterhaltungen, in denen die Person noch Mitglied ist,
     * und nur ab dem für sie sichtbaren Verlaufsbeginn. Gelöschte Nachrichten fallen weg.
     * @return array<int,array<string,mixed>>
     */
    public static function listFor(int $userId, int $limit = 200): array
    {
        $rows = Database::all(
            'SELECT b.message_id, b.created_at AS bookmarked_at, m.conversation_id, m.sender_id, m.e2ee_epoch, m.kind, m.body, m.created_at, m.thread_root_id,
                    u.display_name AS sender_name,
                    (SELECT COUNT(*) FROM message_attachments a WHERE a.message_id = m.id) AS att,
                    (SELECT COUNT(*) FROM message_attachments a WHERE a.message_id = m.id AND a.is_voice = 1) AS voice
             FROM message_bookmarks b
             JOIN messages m ON m.id = b.message_id AND m.deleted_at IS NULL
             JOIN conversation_members cm ON cm.conversation_id = m.conversation_id AND cm.user_id = b.user_id AND cm.left_at IS NULL AND m.id > cm.visible_from_message_id
             LEFT JOIN users u ON u.id = m.sender_id
             WHERE b.user_id = ?
             ORDER BY b.created_at DESC, b.message_id DESC
             LIMIT ' . max(1, min(500, $limit)),
            [$userId]
        );
        return array_map(static fn (array $r): array => [
            'message_id' => (int) $r['message_id'],
            'conversation_id' => (int) $r['conversation_id'],
            'sender_name' => $r['sender_name'] ?? 'System',
            'kind' => $r['kind'],
            'preview' => self::preview($r),
            'enc' => E2ee::enc($r, 'preview'),
            'created_at' => iso($r['created_at']),
            'bookmarked_at' => iso($r['bookmarked_at']),
            'in_thread' => !empty($r['thread_root_id']),
        ], $rows);
    }

    /** Kurzvorschau einer Nachrichtenzeile (mit Spalten body, kind, att, voice). */
    public static function preview(array $r): string
    {
        if ((int) ($r['e2ee_epoch'] ?? 0) > 0) {
            return 'Verschlüsselte Nachricht';
        }
        $text = mb_substr(trim(preg_replace('/\s+/u', ' ', (string) $r['body']) ?? ''), 0, 160);
        if ($text !== '') {
            return $text;
        }
        if ((int) ($r['voice'] ?? 0) > 0) {
            return 'Sprachnachricht';
        }
        if ((int) ($r['att'] ?? 0) > 0) {
            return 'Anhang';
        }
        return match ($r['kind']) {
            'poll' => 'Umfrage',
            'event' => 'Termin',
            'meeting' => 'Videomeeting',
            default => 'Nachricht',
        };
    }

    /** @param int[] $messageIds @return array<int,true> IDs, die die Person gemerkt hat */
    public static function flags(int $userId, array $messageIds): array
    {
        if (!$messageIds) {
            return [];
        }
        $out = [];
        foreach (Database::all(
            'SELECT message_id FROM message_bookmarks WHERE user_id = ? AND message_id IN (' . Database::in($messageIds) . ')',
            array_merge([$userId], $messageIds)
        ) as $r) {
            $out[(int) $r['message_id']] = true;
        }
        return $out;
    }
}
