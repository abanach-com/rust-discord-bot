-- Synthetic rows for the source contract. The fixture has no production data.
CREATE TABLE guilds (
    guild_id BIGINT UNSIGNED PRIMARY KEY,
    name VARCHAR(128) NULL,
    locale VARCHAR(16) NOT NULL DEFAULT 'en-US',
    command_prefix VARCHAR(16) NULL,
    premium_tier TINYINT UNSIGNED NOT NULL DEFAULT 0,
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
) ENGINE=InnoDB;

CREATE TABLE member_xp (
    guild_id BIGINT UNSIGNED NOT NULL,
    user_id BIGINT UNSIGNED NOT NULL,
    text_xp BIGINT UNSIGNED NOT NULL DEFAULT 0,
    voice_xp BIGINT UNSIGNED NOT NULL DEFAULT 0,
    level INT UNSIGNED NOT NULL DEFAULT 0,
    message_count BIGINT UNSIGNED NOT NULL DEFAULT 0,
    voice_seconds BIGINT UNSIGNED NOT NULL DEFAULT 0,
    last_xp_at TIMESTAMP NULL,
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    PRIMARY KEY (guild_id, user_id),
    FOREIGN KEY (guild_id) REFERENCES guilds (guild_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE member_xp_snapshots (
    guild_id BIGINT UNSIGNED NOT NULL,
    snapshot_date DATE NOT NULL,
    user_id BIGINT UNSIGNED NOT NULL,
    text_xp BIGINT UNSIGNED NOT NULL DEFAULT 0,
    voice_xp BIGINT UNSIGNED NOT NULL DEFAULT 0,
    message_count BIGINT UNSIGNED NOT NULL DEFAULT 0,
    voice_seconds BIGINT UNSIGNED NOT NULL DEFAULT 0,
    PRIMARY KEY (guild_id, snapshot_date, user_id)
) ENGINE=InnoDB;

CREATE TABLE scheduled_tasks (
    id BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    task_type VARCHAR(64) NOT NULL,
    payload MEDIUMTEXT NOT NULL,
    run_at TIMESTAMP NOT NULL,
    claimed_at TIMESTAMP NULL,
    completed_at TIMESTAMP NULL,
    attempt_count INT UNSIGNED NOT NULL DEFAULT 0,
    max_attempts INT UNSIGNED NOT NULL DEFAULT 5,
    locked_by VARCHAR(128) NULL,
    last_error TEXT NULL,
    failed_at TIMESTAMP NULL
) ENGINE=InnoDB;

CREATE TABLE discord_gateway_events (
    id BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    event_name VARCHAR(96) NOT NULL,
    guild_id BIGINT UNSIGNED NULL,
    channel_id BIGINT UNSIGNED NULL,
    user_id BIGINT UNSIGNED NULL,
    message_id BIGINT UNSIGNED NULL,
    payload MEDIUMTEXT NULL,
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
) ENGINE=InnoDB;

CREATE TABLE webhook_registry (
    webhook_id BIGINT UNSIGNED PRIMARY KEY,
    guild_id BIGINT UNSIGNED NOT NULL,
    channel_id BIGINT UNSIGNED NOT NULL,
    name VARCHAR(128) NOT NULL,
    token TEXT NOT NULL,
    created_by BIGINT UNSIGNED NULL,
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
) ENGINE=InnoDB;

CREATE TABLE pob_poe_oauth_tokens (
    user_id BIGINT UNSIGNED PRIMARY KEY,
    access_token_enc MEDIUMBLOB NOT NULL,
    refresh_token_enc MEDIUMBLOB NOT NULL,
    expires_at TIMESTAMP NOT NULL,
    scope VARCHAR(255) NOT NULL DEFAULT '',
    ggg_account VARCHAR(255) NOT NULL DEFAULT '',
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
) ENGINE=InnoDB;

CREATE TABLE tickets (
    id BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    guild_id BIGINT UNSIGNED NOT NULL,
    panel_id BIGINT UNSIGNED NULL,
    channel_id BIGINT UNSIGNED NOT NULL,
    opener_id BIGINT UNSIGNED NOT NULL,
    claimed_by BIGINT UNSIGNED NULL,
    status ENUM('open', 'claimed', 'closed', 'archived') NOT NULL DEFAULT 'open',
    subject VARCHAR(256) NULL,
    transcript_path VARCHAR(512) NULL,
    opened_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    closed_at TIMESTAMP NULL,
    FOREIGN KEY (guild_id) REFERENCES guilds (guild_id) ON DELETE CASCADE
) ENGINE=InnoDB;

SET time_zone = '+00:00';

INSERT INTO guilds (guild_id, premium_tier, created_at, updated_at)
VALUES (18446744073709551615, 2, '2025-01-01 10:11:12', '2025-01-02 12:34:56');
INSERT INTO member_xp (guild_id, user_id, text_xp, voice_xp, level, message_count, voice_seconds, last_xp_at, updated_at)
VALUES (18446744073709551615, 18446744073709551614, 17, 3, 2, 9, 60, '2025-01-02 12:34:56', '2025-01-03 12:34:56');

INSERT INTO member_xp_snapshots
    (guild_id, snapshot_date, user_id, text_xp, voice_xp, message_count, voice_seconds)
SELECT 18446744073709551615, DATE_ADD('2022-01-01', INTERVAL seq DAY),
       18446744073709551614, seq, 2, 3, 40
FROM seq_0_to_1000;

INSERT INTO scheduled_tasks (id, task_type, payload, run_at, completed_at, failed_at, attempt_count) VALUES
    (1, 'send_message', '{"channel_id":"18446744073709551612","content":"fixture-notification"}',
       '2025-01-02 12:34:56', NULL, NULL, 0),
    (2, 'audit_cleanup', 'ignored content',
       '2025-01-02 12:34:56', '2025-01-02 13:00:00', NULL, 1),
    (3, 'tempvoice_cleanup', 'ignored content',
       '2025-01-02 12:34:56', NULL, '2025-01-02 13:00:00', 3);

INSERT INTO discord_gateway_events (event_name, created_at)
VALUES ('SYNTHETIC_EVENT', '2000-01-01 10:00:00');
INSERT INTO webhook_registry (webhook_id, guild_id, channel_id, name, token, created_by)
VALUES (18446744073709551613, 18446744073709551615, 18446744073709551612,
        'Fixture webhook name', 'fixture-webhook', 18446744073709551614);
INSERT INTO pob_poe_oauth_tokens (user_id, access_token_enc, refresh_token_enc, expires_at)
VALUES (18446744073709551614, REPEAT('A', 32), REPEAT('B', 32), '2025-01-02 12:34:56');
INSERT INTO tickets (guild_id, channel_id, opener_id, status, transcript_path)
VALUES (18446744073709551615, 18446744073709551612, 18446744073709551614, 'closed', 'fixture-reference');

CREATE TABLE audit_log_cursor (
    guild_id BIGINT UNSIGNED PRIMARY KEY,
    last_entry_id BIGINT UNSIGNED NOT NULL,
    updated_at TIMESTAMP NOT NULL
) ENGINE=InnoDB;
INSERT INTO audit_log_cursor VALUES (18446744073709551615, 18446744073709551610, '2025-01-02 12:34:56');

CREATE TABLE level_rewards (
    guild_id BIGINT UNSIGNED NOT NULL,
    level INT UNSIGNED NOT NULL,
    role_id BIGINT UNSIGNED NOT NULL,
    remove_previous TINYINT(1) NOT NULL,
    PRIMARY KEY (guild_id, level, role_id)
) ENGINE=InnoDB;
INSERT INTO level_rewards VALUES (18446744073709551615, 7, 18446744073709551611, 1);

CREATE TABLE voice_affinity (
    guild_id BIGINT UNSIGNED NOT NULL,
    user_a BIGINT UNSIGNED NOT NULL,
    user_b BIGINT UNSIGNED NOT NULL,
    seconds BIGINT UNSIGNED NOT NULL,
    last_together_at TIMESTAMP NULL,
    PRIMARY KEY (guild_id, user_a, user_b)
) ENGINE=InnoDB;
INSERT INTO voice_affinity VALUES (18446744073709551615, 999999999999999999, 18446744073709551614, 321, NULL);

CREATE TABLE welcome_recruitment_messages (
    guild_id BIGINT UNSIGNED NOT NULL,
    user_id BIGINT UNSIGNED NOT NULL,
    channel_id BIGINT UNSIGNED NOT NULL,
    message_id BIGINT UNSIGNED NOT NULL,
    created_at TIMESTAMP NOT NULL,
    PRIMARY KEY (guild_id, user_id, channel_id),
    UNIQUE (channel_id, message_id)
) ENGINE=InnoDB;
INSERT INTO welcome_recruitment_messages VALUES
    (18446744073709551615, 18446744073709551614, 18446744073709551612, 18446744073709551609, '2025-01-02 12:34:56');

CREATE TABLE daily_blessing_config (
    guild_id BIGINT UNSIGNED PRIMARY KEY,
    channel_id BIGINT UNSIGNED NOT NULL,
    post_hour TINYINT UNSIGNED NOT NULL,
    post_minute TINYINT UNSIGNED NOT NULL,
    enabled TINYINT NOT NULL,
    last_post_on DATE NULL,
    updated_at TIMESTAMP NOT NULL
) ENGINE=InnoDB;
INSERT INTO daily_blessing_config VALUES
    (18446744073709551615, 18446744073709551612, 21, 37, 1, '2025-01-02', '2025-01-02 12:34:56');

CREATE TABLE arpg_games (
    id BIGINT UNSIGNED PRIMARY KEY,
    slug VARCHAR(96) NOT NULL UNIQUE,
    name VARCHAR(160) NOT NULL,
    short_name VARCHAR(40) NOT NULL,
    season_keyword VARCHAR(40) NOT NULL,
    description TEXT NOT NULL,
    categories_json LONGTEXT NOT NULL,
    tags_json LONGTEXT NOT NULL,
    official_url VARCHAR(2048) NULL,
    logo_url VARCHAR(2048) NULL,
    banner_url VARCHAR(2048) NULL,
    accent_color CHAR(7) NOT NULL,
    steam_app_id INT UNSIGNED NULL,
    steam_player_count INT UNSIGNED NULL,
    steam_players_updated_at DATETIME(6) NULL,
    is_official TINYINT(1) NOT NULL,
    is_dormant TINYINT(1) NOT NULL,
    is_coming_soon TINYINT(1) NOT NULL,
    featured TINYINT(1) NOT NULL,
    sort_order SMALLINT UNSIGNED NOT NULL,
    created_at TIMESTAMP(6) NOT NULL,
    updated_at TIMESTAMP(6) NOT NULL
) ENGINE=InnoDB;
INSERT INTO arpg_games VALUES
    (41, 'fixture-game', 'Fixture Game', 'FG', 'Season', 'Fixture description', '["arpg"]', '["test"]',
     NULL, NULL, NULL, '#abcdef', 55213, 738, NULL, 1, 0, 0, 1, 4,
     '2025-01-02 12:34:56.123456', '2025-01-02 12:34:56.700000');

CREATE TABLE arpg_seasons (
    id BIGINT UNSIGNED PRIMARY KEY,
    game_id BIGINT UNSIGNED NOT NULL,
    name VARCHAR(200) NOT NULL,
    description TEXT NOT NULL,
    starts_at DATETIME(6) NULL,
    ends_at DATETIME(6) NULL,
    start_confirmed TINYINT(1) NOT NULL,
    end_confirmed TINYINT(1) NOT NULL,
    time_unknown TINYINT(1) NOT NULL,
    start_override_text VARCHAR(255) NULL,
    end_override_text VARCHAR(255) NULL,
    additional_text VARCHAR(500) NULL,
    source_url VARCHAR(2048) NULL,
    source_kind ENUM('official','community','curated') NOT NULL,
    source_name VARCHAR(160) NULL,
    source_checked_at DATETIME(6) NULL,
    patch_notes_url VARCHAR(2048) NULL,
    is_side_event TINYINT(1) NOT NULL,
    created_at TIMESTAMP(6) NOT NULL,
    updated_at TIMESTAMP(6) NOT NULL
) ENGINE=InnoDB;
INSERT INTO arpg_seasons VALUES
    (17, 41, 'Fixture League', 'Synthetic season description', '2025-01-02 12:34:56.000002', NULL,
     1, 0, 0, NULL, NULL, NULL, NULL, 'curated', NULL, NULL, NULL, 0,
     '2025-01-02 12:34:56.000003', '2025-01-02 12:34:56.000004');

CREATE TABLE arpg_steam_player_samples (
    game_id BIGINT UNSIGNED NOT NULL,
    sampled_at DATETIME NOT NULL,
    player_count INT UNSIGNED NOT NULL,
    created_at TIMESTAMP(6) NOT NULL,
    PRIMARY KEY (game_id, sampled_at)
) ENGINE=InnoDB;
INSERT INTO arpg_steam_player_samples VALUES (41, '2025-01-02 12:00:00', 738, '2025-01-02 12:34:56.000005');
