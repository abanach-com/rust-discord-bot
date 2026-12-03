CREATE TABLE arpg_network_monitors (
    id BIGINT UNSIGNED PRIMARY KEY, guild_id BIGINT UNSIGNED NOT NULL, game_id BIGINT UNSIGNED NOT NULL,
    channel_id BIGINT UNSIGNED NOT NULL UNIQUE, include_terms_json LONGTEXT NOT NULL,
    exclude_terms_json LONGTEXT NOT NULL, max_posts_per_poll TINYINT UNSIGNED NOT NULL,
    enabled TINYINT NOT NULL, created_at TIMESTAMP(6) NOT NULL, updated_at TIMESTAMP(6) NOT NULL
) ENGINE=InnoDB;
INSERT INTO arpg_network_monitors VALUES
    (61, 1101, 41, 2118, '["season"]', '["test-tag"]', 2, 1, '2025-01-02 12:00:00.123456', '2025-01-03 12:00:00.987654'),
    (62, 1102, 41, 2119, '[]', '[]', 3, 0, '2025-01-02 12:00:00.123456', '2025-01-03 12:00:00.987654');

CREATE TABLE arpg_network_sources (
    id BIGINT UNSIGNED PRIMARY KEY, monitor_id BIGINT UNSIGNED NOT NULL,
    source_type ENUM('steam_news','reddit_atom','youtube_search') NOT NULL,
    source VARCHAR(255) NOT NULL, source_label VARCHAR(100) NOT NULL,
    relevance_mode ENUM('strict','source_scoped') NOT NULL, enabled TINYINT NOT NULL,
    initialized_at DATETIME NULL, initialization_token CHAR(32) NULL,
    initialization_started_at DATETIME(6) NULL, initialization_lease_expires_at DATETIME(6) NULL,
    last_success_at DATETIME NULL, last_error_at DATETIME NULL, consecutive_failures SMALLINT UNSIGNED NOT NULL,
    next_attempt_at DATETIME NULL, last_error VARCHAR(500) NULL,
    created_at TIMESTAMP(6) NOT NULL, updated_at TIMESTAMP(6) NOT NULL
) ENGINE=InnoDB;
INSERT INTO arpg_network_sources VALUES
    (71, 61, 'steam_news', '55213', 'Fixture Steam', 'strict', 1, '2025-01-03 12:00:00', NULL, NULL, NULL,
     '2025-01-04 12:00:00', NULL, 0, NULL, NULL, '2025-01-02 12:00:00', '2025-01-04 12:00:00'),
    (72, 62, 'steam_news', '55213', 'Fixture Steam', 'source_scoped', 1, '2025-01-03 12:00:00', NULL, NULL, NULL,
     '2025-01-05 12:00:00', NULL, 0, NULL, NULL, '2025-01-02 12:00:00', '2025-01-05 12:00:00'),
    (73, 61, 'reddit_atom', 'synthetic', 'Fixture forum', 'strict', 0, NULL, NULL, NULL, NULL,
     NULL, NULL, 0, NULL, NULL, '2025-01-03 12:00:00', '2025-01-03 12:00:00');

CREATE TABLE arpg_network_items (
    id BIGINT UNSIGNED PRIMARY KEY, monitor_id BIGINT UNSIGNED NOT NULL, source_id BIGINT UNSIGNED NOT NULL,
    item_key BINARY(32) NOT NULL, external_id VARCHAR(768) NOT NULL, title VARCHAR(700) NOT NULL,
    url VARCHAR(2048) NOT NULL, author VARCHAR(300) NULL, published_label VARCHAR(120) NULL,
    published_at_epoch BIGINT UNSIGNED NULL, published_earliest_epoch BIGINT UNSIGNED NULL,
    state ENUM('pending','delivering','posted','suppressed','failed','discarded') NOT NULL,
    post_attempts TINYINT UNSIGNED NOT NULL, discord_message_id BIGINT UNSIGNED NULL,
    delivery_channel_id BIGINT UNSIGNED NULL, delivery_token CHAR(32) NULL,
    delivery_started_at DATETIME(6) NULL, lease_expires_at DATETIME(6) NULL,
    discovered_at TIMESTAMP(6) NOT NULL, last_seen_at TIMESTAMP(6) NOT NULL,
    posted_at DATETIME NULL, last_error VARCHAR(500) NULL, UNIQUE (monitor_id, item_key)
) ENGINE=InnoDB;
INSERT INTO arpg_network_items VALUES
    (81, 61, 71, UNHEX(SHA2(CONCAT('steam_news', CHAR(10), '533'), 256)), '533',
     'Synthetic announcement', 'https://example.com/news-a', NULL, NULL, 1735992000, NULL,
     'posted', 1, 501, 2118, NULL, NULL, NULL, '2025-01-04 12:00:00.555555', '2025-01-04 12:00:00.555555',
     '2025-01-04 12:00:00', NULL),
    (82, 62, 72, UNHEX(SHA2(CONCAT('steam_news', CHAR(10), '533'), 256)), '533',
     'Synthetic announcement', 'https://example.com/news-b', NULL, NULL, 1735992000, NULL,
     'delivering', 1, NULL, 2119, REPEAT('c', 32), '2025-01-04 12:00:00', '2025-01-04 12:04:00',
     '2025-01-04 12:00:00', '2025-01-04 12:00:00', NULL, 'fixture diagnostic'),
    (83, 61, 73, UNHEX(SHA2(CONCAT('reddit_atom', CHAR(10), 'https://example.com/news-c'), 256)), '',
     'Synthetic link fallback', 'https://example.com/news-c', NULL, NULL, NULL, NULL,
     'suppressed', 0, NULL, NULL, NULL, NULL, NULL, '2025-01-04 12:00:00', '2025-01-04 12:00:00', NULL, NULL),
    (84, 61, 71, UNHEX(SHA2(CONCAT('steam_news', CHAR(10), 'source-specific-guid'), 256)), 'source-specific-guid',
     'Synthetic unsent announcement', 'https://example.com/news-d', NULL, NULL, NULL, NULL,
     'pending', 0, NULL, NULL, NULL, NULL, NULL, '2025-01-04 12:00:00', '2025-01-04 12:00:00', NULL, NULL);

CREATE TABLE archived_messages (
    id BIGINT UNSIGNED PRIMARY KEY, guild_id BIGINT UNSIGNED NULL, channel_id BIGINT UNSIGNED NOT NULL,
    message_id BIGINT UNSIGNED NOT NULL, author_id BIGINT UNSIGNED NOT NULL, content MEDIUMTEXT NOT NULL,
    embeds TEXT NULL, reply_to_id BIGINT UNSIGNED NULL, reply_to_author BIGINT UNSIGNED NULL,
    created_at TIMESTAMP NOT NULL, edited_at TIMESTAMP NULL, deleted_at TIMESTAMP NULL,
    UNIQUE (channel_id, message_id)
) ENGINE=InnoDB;
INSERT INTO archived_messages VALUES
    (1, NULL, 778, 880, 1111, 'Synthetic archive owner', '{"foreign":"fixture quoted content"}', 881, 1112,
     UTC_TIMESTAMP() - INTERVAL 1 DAY, NULL, NULL),
    (2, NULL, 778, 881, 1112, 'Synthetic archive second author', NULL, NULL, NULL,
     UTC_TIMESTAMP() - INTERVAL 2 DAY, NULL, NULL),
    (3, NULL, 778, 882, 1111, 'Synthetic expired archive', NULL, NULL, NULL,
     UTC_TIMESTAMP() - INTERVAL 8 DAY, NULL, NULL);
UPDATE scheduled_tasks
SET payload = JSON_SET(payload, '$.archived_messages_days', 7) WHERE task_type = 'data_retention';
