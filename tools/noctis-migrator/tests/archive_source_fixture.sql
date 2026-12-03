CREATE TABLE archived_attachments (
    id BIGINT UNSIGNED PRIMARY KEY, guild_id BIGINT UNSIGNED, channel_id BIGINT UNSIGNED NOT NULL,
    message_id BIGINT UNSIGNED NOT NULL, author_id BIGINT UNSIGNED NOT NULL,
    attachment_id BIGINT UNSIGNED UNIQUE NOT NULL, filename VARCHAR(256) NOT NULL,
    content_type VARCHAR(128) NOT NULL, size BIGINT UNSIGNED NOT NULL, source_url TEXT NOT NULL,
    is_image TINYINT NOT NULL, stored TINYINT NOT NULL, created_at TIMESTAMP NOT NULL
) ENGINE=InnoDB;

UPDATE scheduled_tasks SET payload = JSON_SET(payload, '$.archived_attachments_days', 3)
WHERE task_type = 'data_retention';

INSERT INTO archived_messages
    (id, guild_id, channel_id, message_id, author_id, content, embeds, reply_to_id, reply_to_author, created_at)
SELECT 6, guild_id, 778, 889, 1113, 'Synthetic original author', NULL, NULL, NULL, UTC_TIMESTAMP() - INTERVAL 1 DAY
FROM guilds UNION ALL
SELECT 7, guild_id, 778, 890, 1114, 'Synthetic reply by another author', NULL, 889, 1113, UTC_TIMESTAMP() - INTERVAL 1 DAY
FROM guilds UNION ALL
SELECT 8, guild_id, 778, 891, 1113, 'Synthetic private reply', '[{"description":"fixture third-party embed"}]',
       889, 1113, UTC_TIMESTAMP() - INTERVAL 1 DAY FROM guilds UNION ALL
SELECT 9, guild_id, 779, 892, 1113, 'Synthetic unrelated channel', NULL, 889, 1113, UTC_TIMESTAMP() - INTERVAL 1 DAY FROM guilds;

INSERT INTO archived_attachments
SELECT 1, guild_id, 778, 889, 1113, 501, 'first.bin', 'application/octet-stream',
       90, 'https://example.invalid/a', 0, 1, UTC_TIMESTAMP() - INTERVAL 1 DAY FROM guilds UNION ALL
SELECT 2, guild_id, 778, 890, 1114, 502, 'second.bin', 'application/octet-stream',
       6, 'https://example.invalid/b', 0, 1, UTC_TIMESTAMP() - INTERVAL 1 DAY FROM guilds UNION ALL
SELECT 3, guild_id, 778, 889, 1113, 503, 'unfetched.bin', 'application/octet-stream',
       2048, 'https://example.invalid/c', 0, 0, UTC_TIMESTAMP() - INTERVAL 1 DAY FROM guilds UNION ALL
SELECT 4, guild_id, 778, 889, 1113, 504, 'expired.bin', 'application/octet-stream',
       40, 'https://example.invalid/d', 0, 1, UTC_TIMESTAMP() - INTERVAL 4 DAY FROM guilds;
