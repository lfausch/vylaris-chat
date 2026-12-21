-- Migration 015: Ende-zu-Ende-Verschlüsselung (Schlüsselablage, Unterhaltungsschlüssel, verschlüsselte Nachrichten und Anhänge)
-- Hinweis: Jedes Statement endet mit ";" am Zeilenende. Keine Semikolons in Kommentaren oder Strings verwenden.

CREATE TABLE IF NOT EXISTS user_keys (
  user_id BIGINT UNSIGNED NOT NULL,
  public_key VARCHAR(200) NOT NULL,
  key_version INT UNSIGNED NOT NULL DEFAULT 1,
  wrapped_private TEXT NOT NULL,
  created_at DATETIME NOT NULL,
  updated_at DATETIME NOT NULL,
  PRIMARY KEY (user_id),
  CONSTRAINT fk_user_keys_user FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS conversation_keys (
  conversation_id BIGINT UNSIGNED NOT NULL,
  user_id BIGINT UNSIGNED NOT NULL,
  epoch INT UNSIGNED NOT NULL,
  wrapped_key TEXT NOT NULL,
  wrapped_by BIGINT UNSIGNED NULL,
  key_version INT UNSIGNED NOT NULL DEFAULT 1,
  created_at DATETIME NOT NULL,
  PRIMARY KEY (conversation_id, user_id, epoch),
  KEY idx_conversation_keys_user (user_id),
  CONSTRAINT fk_conversation_keys_conv FOREIGN KEY (conversation_id) REFERENCES conversations (id) ON DELETE CASCADE,
  CONSTRAINT fk_conversation_keys_user FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

ALTER TABLE conversations ADD COLUMN e2ee_epoch INT UNSIGNED NOT NULL DEFAULT 0;

ALTER TABLE messages ADD COLUMN e2ee_epoch INT UNSIGNED NOT NULL DEFAULT 0;

ALTER TABLE message_attachments ADD COLUMN e2ee TINYINT(1) NOT NULL DEFAULT 0;
