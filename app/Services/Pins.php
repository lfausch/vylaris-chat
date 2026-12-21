<?php
declare(strict_types=1);

namespace App\Services;

use App\Core\Database;
use App\Core\HttpException;

/** Angeheftete Nachrichten einer Unterhaltung (für alle Mitglieder sichtbar). */
final class Pins
{
    public const MAX = 10;

    /** Heftet an oder löst. @return bool Zustand danach */
    public static function set(array $user, int $messageId, bool $on): bool
    {
        Privacy::assertNotRestricted($user);
        $uid = (int) $user['id'];
        ['message' => $msg] = Messages::findForUser($messageId, $uid);
        $cid = (int) $msg['conversation_id'];
        if ($on) {
            if ($msg['deleted_at'] !== null || $msg['kind'] === 'system' || !empty($msg['thread_root_id'])) {
                throw new HttpException(422, 'Diese Nachricht lässt sich nicht anheften.');
            }
            if ((int) Database::value('SELECT COUNT(*) FROM message_pins WHERE conversation_id = ?', [$cid]) >= self::MAX
                && !Database::value('SELECT 1 FROM message_pins WHERE message_id = ?', [$messageId])) {
                throw new HttpException(422, 'Es können höchstens ' . self::MAX . ' Nachrichten angeheftet werden. Löse zuerst eine ältere.');
            }
            Database::exec('INSERT IGNORE INTO message_pins (message_id, conversation_id, pinned_by, created_at) VALUES (?,?,?,?)', [$messageId, $cid, $uid, now()]);
        } else {
            Database::exec('DELETE FROM message_pins WHERE message_id = ?', [$messageId]);
        }
        Events::push('message.reaction', $cid, $messageId);
        return $on;
    }

    /** @return array<int,array<string,mixed>> neueste zuerst */
    public static function listFor(int $conversationId, int $userId): array
    {
        $member = Chat::requireMember($conversationId, $userId);
        $rows = Database::all(
            'SELECT p.message_id, p.created_at AS pinned_at, m.conversation_id, m.sender_id, m.e2ee_epoch, m.kind, m.body, m.created_at, u.display_name AS sender_name, pu.display_name AS pinned_by_name,
                    (SELECT COUNT(*) FROM message_attachments a WHERE a.message_id = m.id) AS att,
                    (SELECT COUNT(*) FROM message_attachments a WHERE a.message_id = m.id AND a.is_voice = 1) AS voice
             FROM message_pins p
             JOIN messages m ON m.id = p.message_id AND m.deleted_at IS NULL AND m.id > ?
             LEFT JOIN users u ON u.id = m.sender_id
             LEFT JOIN users pu ON pu.id = p.pinned_by
             WHERE p.conversation_id = ? ORDER BY p.created_at DESC, p.message_id DESC',
            [(int) $member['visible_from_message_id'], $conversationId]
        );
        return array_map(static fn (array $r): array => [
            'message_id' => (int) $r['message_id'],
            'sender_name' => $r['sender_name'] ?? 'System',
            'pinned_by' => $r['pinned_by_name'],
            'preview' => Bookmarks::preview($r),
            'enc' => E2ee::enc($r, 'preview'),
            'created_at' => iso($r['created_at']),
            'pinned_at' => iso($r['pinned_at']),
        ], $rows);
    }

    /** @param int[] $ids @return array<int,true> */
    public static function flags(array $ids): array
    {
        if (!$ids) {
            return [];
        }
        $out = [];
        foreach (Database::all('SELECT message_id FROM message_pins WHERE message_id IN (' . Database::in($ids) . ')', $ids) as $r) {
            $out[(int) $r['message_id']] = true;
        }
        return $out;
    }
}
