<?php
declare(strict_types=1);

namespace App\Services;

use App\Core\Database;
use App\Core\HttpException;

/**
 * Erinnerungen an Nachrichten («Erinnere mich daran»). Nur für die Person selbst sichtbar.
 * Fällige Erinnerungen werden als Benachrichtigung (und Push, wenn die App nicht offen ist) zugestellt:
 * sofort beim nächsten Abruf der betroffenen Person und für alle anderen durch einen kurzen Sammellauf, den jeder
 * Abruf höchstens einmal pro halber Minute anstösst (bei Cron zusätzlich über die Wartung).
 */
final class Reminders
{
    public const MAX = 200;
    private const SWEEP_SECONDS = 30;

    /** @return array{message_id:int,remind_at:string} */
    public static function set(int $userId, int $messageId, string $whenIso): array
    {
        $msg = Messages::findForUser($messageId, $userId)['message'];
        if ($msg['deleted_at'] !== null || $msg['kind'] === 'system') {
            throw new HttpException(422, 'An diese Nachricht lässt sich nicht erinnern.');
        }
        $at = parse_future($whenIso, 60, 366);
        $exists = Database::value('SELECT 1 FROM message_reminders WHERE user_id = ? AND message_id = ?', [$userId, $messageId]);
        if (!$exists && (int) Database::value('SELECT COUNT(*) FROM message_reminders WHERE user_id = ? AND fired_at IS NULL', [$userId]) >= self::MAX) {
            throw new HttpException(422, 'Du hast die Höchstzahl von ' . self::MAX . ' offenen Erinnerungen erreicht.');
        }
        Database::exec(
            'INSERT INTO message_reminders (user_id, message_id, conversation_id, remind_at, fired_at, created_at) VALUES (?,?,?,?,NULL,?)
             ON DUPLICATE KEY UPDATE remind_at = VALUES(remind_at), fired_at = NULL, conversation_id = VALUES(conversation_id)',
            [$userId, $messageId, (int) $msg['conversation_id'], $at, now()]
        );
        return ['message_id' => $messageId, 'remind_at' => (string) iso($at)];
    }

    public static function cancel(int $userId, int $messageId): void
    {
        Database::exec('DELETE FROM message_reminders WHERE user_id = ? AND message_id = ?', [$userId, $messageId]);
    }

    /** Offene Erinnerungen der Person, die nächste zuerst. @return array<int,array<string,mixed>> */
    public static function listFor(int $userId): array
    {
        $rows = Database::all(
            'SELECT r.message_id, r.remind_at, m.conversation_id, m.sender_id, m.e2ee_epoch, m.kind, m.body, m.created_at, u.display_name AS sender_name,
                    (SELECT COUNT(*) FROM message_attachments a WHERE a.message_id = m.id) AS att,
                    (SELECT COUNT(*) FROM message_attachments a WHERE a.message_id = m.id AND a.is_voice = 1) AS voice
             FROM message_reminders r
             JOIN messages m ON m.id = r.message_id AND m.deleted_at IS NULL
             JOIN conversation_members cm ON cm.conversation_id = m.conversation_id AND cm.user_id = r.user_id AND cm.left_at IS NULL AND m.id > cm.visible_from_message_id
             LEFT JOIN users u ON u.id = m.sender_id
             WHERE r.user_id = ? AND r.fired_at IS NULL
             ORDER BY r.remind_at ASC, r.id ASC LIMIT ' . self::MAX,
            [$userId]
        );
        return array_map(static fn (array $r): array => [
            'message_id' => (int) $r['message_id'],
            'conversation_id' => (int) $r['conversation_id'],
            'sender_name' => $r['sender_name'] ?? 'System',
            'kind' => $r['kind'],
            'preview' => Bookmarks::preview($r),
            'enc' => E2ee::enc($r, 'preview'),
            'created_at' => iso($r['created_at']),
            'remind_at' => iso($r['remind_at']),
        ], $rows);
    }

    /** @param int[] $messageIds @return array<int,string> Nachrichten-ID => Zeitpunkt der offenen Erinnerung */
    public static function flags(int $userId, array $messageIds): array
    {
        if (!$messageIds) {
            return [];
        }
        $out = [];
        foreach (Database::all(
            'SELECT message_id, remind_at FROM message_reminders WHERE user_id = ? AND fired_at IS NULL AND message_id IN (' . Database::in($messageIds) . ')',
            array_merge([$userId], $messageIds)
        ) as $r) {
            $out[(int) $r['message_id']] = (string) iso($r['remind_at']);
        }
        return $out;
    }

    /** Fällige Erinnerungen einer Person zustellen (ein schneller Indexzugriff, wenn nichts fällig ist). */
    public static function fireFor(int $userId): int
    {
        return self::fireRows(Database::all(
            'SELECT id, user_id, message_id, conversation_id FROM message_reminders WHERE user_id = ? AND fired_at IS NULL AND remind_at <= ? ORDER BY remind_at ASC LIMIT 25',
            [$userId, now()]
        ));
    }

    /** Alle fälligen Erinnerungen zustellen, höchstens alle SWEEP_SECONDS (atomar reserviert). */
    public static function sweep(bool $force = false): int
    {
        $now = time();
        if (!$force) {
            Database::exec("INSERT IGNORE INTO system_settings (k, v, updated_at) VALUES ('last_reminder_sweep', '0', ?)", [now()]);
            $claimed = Database::exec(
                "UPDATE system_settings SET v = ?, updated_at = ? WHERE k = 'last_reminder_sweep' AND CAST(v AS UNSIGNED) < ?",
                [(string) $now, now(), $now - self::SWEEP_SECONDS]
            );
            if ($claimed < 1) {
                return 0;
            }
        }
        return self::fireRows(Database::all(
            'SELECT id, user_id, message_id, conversation_id FROM message_reminders WHERE fired_at IS NULL AND remind_at <= ? ORDER BY remind_at ASC LIMIT 200',
            [now()]
        ));
    }

    /** @param array<int,array<string,mixed>> $rows */
    private static function fireRows(array $rows): int
    {
        $n = 0;
        foreach ($rows as $r) {
            // Atomar übernehmen: nur ein Prozess stellt jede Erinnerung zu
            if (Database::exec('UPDATE message_reminders SET fired_at = ? WHERE id = ? AND fired_at IS NULL', [now(), $r['id']]) < 1) {
                continue;
            }
            $uid = (int) $r['user_id'];
            $mid = (int) $r['message_id'];
            $cid = (int) $r['conversation_id'];
            $row = Database::one(
                'SELECT m.id, m.kind, m.body, m.e2ee_epoch, u.display_name AS sender_name,
                        (SELECT COUNT(*) FROM message_attachments a WHERE a.message_id = m.id) AS att,
                        (SELECT COUNT(*) FROM message_attachments a WHERE a.message_id = m.id AND a.is_voice = 1) AS voice,
                        p.processing_restricted_at, p.last_visible_at, p.is_active
                 FROM messages m
                 JOIN conversation_members cm ON cm.conversation_id = m.conversation_id AND cm.user_id = ? AND cm.left_at IS NULL AND m.id > cm.visible_from_message_id
                 JOIN users p ON p.id = cm.user_id
                 LEFT JOIN users u ON u.id = m.sender_id
                 WHERE m.id = ? AND m.deleted_at IS NULL',
                [$uid, $mid]
            );
            if (!$row || !(int) $row['is_active']) {
                continue; // Nachricht gelöscht oder Zugriff verloren
            }
            $text = 'Erinnerung: ' . ($row['sender_name'] ?? 'System') . ' – ' . Bookmarks::preview($row);
            Notifications::create($uid, 'reminder', null, $cid, $mid, mb_substr($text, 0, 250));
            if ($row['processing_restricted_at'] === null) {
                $visible = !empty($row['last_visible_at']) && (time() - strtotime($row['last_visible_at'] . ' UTC')) < Push::VISIBLE_WINDOW;
                if (!$visible) {
                    Push::notify($uid, Push::payload($uid, $text, $cid, $mid));
                }
            }
            $n++;
        }
        return $n;
    }

    /** Zugestellte Erinnerungen nach 7 Tagen entfernen. */
    public static function purgeOld(): int
    {
        return Database::exec('DELETE FROM message_reminders WHERE fired_at IS NOT NULL AND fired_at < ?', [gmdate('Y-m-d H:i:s', time() - 7 * 86400)]);
    }
}
