-- Migration 016: Benachrichtigungen per E-Mail und Ton sind neu opt-in (bestehende Einstellungen bleiben)
ALTER TABLE user_settings
  MODIFY notify_email_mentions TINYINT(1) NOT NULL DEFAULT 0,
  MODIFY notify_email_direct TINYINT(1) NOT NULL DEFAULT 0,
  MODIFY notify_sound TINYINT(1) NOT NULL DEFAULT 0;
