-- Migration 014: angeheftete Nachrichten, Link-Vorschau, persönliche Akzentfarbe
-- Hinweis: Jedes Statement endet mit ";" am Zeilenende. Keine Semikolons in Kommentaren oder Strings verwenden.

CREATE TABLE IF NOT EXISTS message_pins (
  message_id BIGINT UNSIGNED NOT NULL,
  conversation_id BIGINT UNSIGNED NOT NULL,
  pinned_by BIGINT UNSIGNED NULL,
  created_at DATETIME NOT NULL,
  PRIMARY KEY (message_id),
  KEY idx_pins_conv (conversation_id, created_at),
  CONSTRAINT fk_pins_msg FOREIGN KEY (message_id) REFERENCES messages (id) ON DELETE CASCADE,
  CONSTRAINT fk_pins_conv FOREIGN KEY (conversation_id) REFERENCES conversations (id) ON DELETE CASCADE,
  CONSTRAINT fk_pins_user FOREIGN KEY (pinned_by) REFERENCES users (id) ON DELETE SET NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS link_previews (
  url_hash CHAR(64) NOT NULL,
  url VARCHAR(2048) NOT NULL,
  title VARCHAR(300) NULL,
  description VARCHAR(500) NULL,
  site_name VARCHAR(120) NULL,
  image_file VARCHAR(64) NULL,
  fetched_at DATETIME NOT NULL,
  PRIMARY KEY (url_hash),
  KEY idx_previews_fetched (fetched_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

ALTER TABLE user_settings ADD COLUMN accent_color VARCHAR(7) NULL;
