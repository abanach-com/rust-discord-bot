CREATE TABLE users (
    user_id BIGINT UNSIGNED PRIMARY KEY,
    username TEXT NULL,
    global_name TEXT NULL,
    avatar_hash TEXT NULL,
    bot TINYINT NOT NULL,
    created_at TIMESTAMP NOT NULL,
    updated_at TIMESTAMP NOT NULL
) ENGINE=InnoDB;

CREATE TABLE daily_blessing_messages (
    id BIGINT UNSIGNED PRIMARY KEY,
    content TEXT NOT NULL,
    enabled TINYINT NOT NULL,
    times_sent BIGINT UNSIGNED NOT NULL,
    last_sent_at TIMESTAMP NULL,
    created_at TIMESTAMP NOT NULL
) ENGINE=InnoDB;

CREATE TABLE daily_blessing_recipients (
    user_id BIGINT UNSIGNED PRIMARY KEY,
    times_blessed BIGINT UNSIGNED NOT NULL,
    last_blessed_at TIMESTAMP NULL
) ENGINE=InnoDB;

CREATE TABLE pob_builds (
    id BIGINT UNSIGNED PRIMARY KEY,
    user_id BIGINT UNSIGNED NOT NULL,
    name TEXT NOT NULL,
    build_code TEXT NOT NULL,
    notes TEXT NOT NULL,
    created_at TIMESTAMP NOT NULL,
    updated_at TIMESTAMP NOT NULL,
    visibility TEXT NOT NULL,
    game TEXT NOT NULL,
    share_token CHAR(32) NOT NULL,
    current_version_id BIGINT UNSIGNED NULL,
    version_count BIGINT UNSIGNED NOT NULL,
    version_quota BIGINT UNSIGNED NOT NULL,
    parent_build_id BIGINT UNSIGNED NULL,
    parent_version_id BIGINT UNSIGNED NULL,
    forked_from_user_id BIGINT UNSIGNED NULL,
    fork_count BIGINT UNSIGNED NOT NULL
) ENGINE=InnoDB;

CREATE TABLE pob_build_versions (
    id BIGINT UNSIGNED PRIMARY KEY,
    build_id BIGINT UNSIGNED NOT NULL,
    version_no BIGINT UNSIGNED NOT NULL,
    build_code TEXT NOT NULL,
    summary_json MEDIUMTEXT NOT NULL,
    author_id BIGINT UNSIGNED NOT NULL,
    source TEXT NOT NULL,
    source_proposal_id BIGINT UNSIGNED NULL,
    note TEXT NOT NULL,
    created_at TIMESTAMP NOT NULL
) ENGINE=InnoDB;

CREATE TABLE pob_storage_usage (
    user_id BIGINT UNSIGNED PRIMARY KEY,
    build_count BIGINT UNSIGNED NOT NULL,
    head_bytes BIGINT UNSIGNED NOT NULL,
    history_bytes BIGINT UNSIGNED NOT NULL,
    file_count BIGINT UNSIGNED NOT NULL,
    file_bytes BIGINT UNSIGNED NOT NULL,
    proposal_count BIGINT UNSIGNED NOT NULL,
    proposal_bytes BIGINT UNSIGNED NOT NULL,
    comment_count BIGINT UNSIGNED NOT NULL,
    comment_bytes BIGINT UNSIGNED NOT NULL,
    quota_bytes BIGINT UNSIGNED NOT NULL,
    build_quota BIGINT UNSIGNED NOT NULL,
    file_quota BIGINT UNSIGNED NOT NULL,
    proposal_quota BIGINT UNSIGNED NOT NULL,
    comment_quota BIGINT UNSIGNED NOT NULL,
    updated_at TIMESTAMP NOT NULL
) ENGINE=InnoDB;

INSERT INTO users VALUES
    (900000000000001111, 'fixture-global-owner', NULL, NULL, 0, '2025-01-02 12:00:00', '2025-01-03 12:00:00'),
    (900000000000001112, NULL, 'Fixture global label', NULL, 0, '2025-01-02 12:00:00', '2025-01-03 12:00:00');

INSERT INTO daily_blessing_messages VALUES
    (1, 'Synthetic rotation message', 1, 17, '2025-01-03 12:00:00', '2025-01-02 12:00:00');

INSERT INTO daily_blessing_recipients VALUES
    (900000000000001111, 8, '2025-01-03 12:00:00'),
    (900000000000001112, 2, NULL);

INSERT INTO pob_builds VALUES
    (1, 900000000000001111, 'Fixture private', 'synthetic-private-code', 'owner notes',
     '2025-01-02 12:00:00', '2025-01-03 12:00:00', 'private', 'poe2', REPEAT('a', 32), 11, 1, 100, NULL, NULL, NULL, 1),
    (2, 900000000000001112, 'Fixture public', 'synthetic-public-code', 'a public note',
     '2025-01-02 12:00:00', '2025-01-03 12:00:00', 'public', 'poe1', REPEAT('b', 32), 12, 1, 100, 1, 11, 900000000000001111, 0);

INSERT INTO pob_build_versions VALUES
    (11, 1, 1, 'synthetic-private-code', '', 900000000000001111, 'owner', NULL, '', '2025-01-03 12:00:00'),
    (12, 2, 1, 'synthetic-public-code', '{"tree":[]}', 900000000000001111, 'merge', 35, 'author notes', '2025-01-03 12:00:00');

INSERT INTO pob_storage_usage VALUES
    (900000000000001111, 1, 100, 18446744073709551615, 0, 0, 0, 0, 0, 0, 10000, 100, 100, 100, 100, '2025-01-03 12:00:00');


INSERT INTO scheduled_tasks (id, task_type, payload, run_at) VALUES
    (15, 'daily_blessing', '{}', '2032-01-02 20:37:00'),
    (16, 'data_retention', '{"interval_seconds":86400,"batch_size":500,"gateway_events_days":7,"message_cache_days":60,"modmail_days":30,"automod_events_days":20,"voice_state_days":3,"error_history_days":15}', '2032-01-03 04:00:00'),
    (17, 'member_xp_snapshot', '{}', '2032-01-02 03:04:05'),
    (18, 'poe2_builds_sync', '{}', '2032-01-04 04:00:00'),
    (19, 'poe2_economy_sync', '{}', '2032-01-02 04:00:00'),
    (20, 'poe2_meta_sync', '{}', '2032-01-02 04:05:00'),
    (21, 'poe2_stats_sync', '{}', '2032-01-03 04:15:00'),
    (22, 'tempvoice_cleanup', '{"age_seconds":601,"interval_seconds":301,"batch_size":29,"guild_id":"0"}', '2032-01-02 04:17:00'),
    (23, 'voice_affinity_tick', '{}', '2032-01-02 04:18:00'),
    (24, 'voice_xp_tick', '{}', '2032-01-02 04:20:00');
