CREATE TABLE guilds (
    guild_id BIGINT UNSIGNED PRIMARY KEY,
    name VARCHAR(100) NOT NULL,
    command_prefix VARCHAR(8) NOT NULL,
    locale VARCHAR(16) NOT NULL
) ENGINE=InnoDB;

CREATE TABLE member_xp (
    guild_id BIGINT UNSIGNED NOT NULL,
    user_id BIGINT UNSIGNED NOT NULL,
    text_xp BIGINT UNSIGNED NOT NULL,
    voice_xp BIGINT UNSIGNED NOT NULL,
    level INT UNSIGNED NOT NULL,
    message_count BIGINT UNSIGNED NOT NULL,
    voice_seconds BIGINT UNSIGNED NOT NULL,
    PRIMARY KEY (guild_id, user_id)
) ENGINE=InnoDB;

CREATE TABLE member_xp_snapshots (
    guild_id BIGINT UNSIGNED NOT NULL,
    user_id BIGINT UNSIGNED NOT NULL,
    snapshot_date DATE NOT NULL,
    text_xp BIGINT UNSIGNED NOT NULL,
    voice_xp BIGINT UNSIGNED NOT NULL,
    level INT UNSIGNED NOT NULL,
    message_count BIGINT UNSIGNED NOT NULL,
    voice_seconds BIGINT UNSIGNED NOT NULL,
    PRIMARY KEY (guild_id, snapshot_date, user_id)
) ENGINE=InnoDB;

CREATE TABLE scheduled_tasks (
    id BIGINT UNSIGNED PRIMARY KEY,
    guild_id BIGINT UNSIGNED NOT NULL,
    user_id BIGINT UNSIGNED NOT NULL,
    job_kind VARCHAR(32) NOT NULL,
    run_at DATETIME(6) NOT NULL,
    completed_at DATETIME(6),
    failed_at DATETIME(6),
    payload LONGTEXT NOT NULL,
    attempts INT UNSIGNED NOT NULL
) ENGINE=InnoDB;

CREATE TABLE discord_gateway_events (
    id BIGINT UNSIGNED PRIMARY KEY,
    event_at DATETIME NOT NULL
) ENGINE=InnoDB;

CREATE TABLE webhook_registry (
    guild_id BIGINT UNSIGNED NOT NULL,
    webhook_id BIGINT UNSIGNED NOT NULL,
    channel_id BIGINT UNSIGNED NOT NULL,
    token BLOB NOT NULL,
    PRIMARY KEY (guild_id, webhook_id)
) ENGINE=InnoDB;

CREATE TABLE pob_poe_oauth_tokens (
    guild_id BIGINT UNSIGNED NOT NULL,
    user_id BIGINT UNSIGNED NOT NULL,
    access_token BLOB NOT NULL,
    refresh_token BLOB,
    expires_at DATETIME(6),
    PRIMARY KEY (guild_id, user_id)
) ENGINE=InnoDB;

INSERT INTO guilds VALUES (18446744073709551615, 'Synthetic guild', '!', 'en');
INSERT INTO member_xp VALUES (18446744073709551615, 18446744073709551614, 17, 3, 2, 9, 60);

INSERT INTO member_xp_snapshots
SELECT 18446744073709551615, 18446744073709551614,
       DATE_ADD('2022-01-01', INTERVAL seq DAY), seq, 2, 1, 3, 40
FROM seq_0_to_1000;

INSERT INTO scheduled_tasks VALUES
    (1, 18446744073709551615, 18446744073709551614, 'reminder',
       '2025-01-02 12:34:56.123456', NULL, NULL, '{"message":"Synthetic reminder"}', 0),
    (2, 18446744073709551615, 18446744073709551614, 'other',
       '2025-01-02 12:34:56', '2025-01-02 13:00:00', NULL, 'ignored content', 1),
    (3, 18446744073709551615, 18446744073709551614, 'other',
       '2025-01-02 12:34:56', NULL, '2025-01-02 13:00:00', 'ignored content', 3);

INSERT INTO discord_gateway_events VALUES (1, '2000-01-01 10:00:00');
INSERT INTO webhook_registry VALUES
    (18446744073709551615, 18446744073709551613, 18446744073709551612, 'fixture-webhook');
INSERT INTO pob_poe_oauth_tokens VALUES
    (18446744073709551615, 18446744073709551614, 'fixture-access', 'fixture-refresh',
       '2025-01-02 12:34:56.654321');
