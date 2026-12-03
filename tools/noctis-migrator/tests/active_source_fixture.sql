-- Synthetic data for the typed active-domain mappings.

CREATE TABLE economy_wallets (
    guild_id BIGINT UNSIGNED NOT NULL,
    user_id BIGINT UNSIGNED NOT NULL,
    balance BIGINT NOT NULL,
    bank BIGINT NOT NULL,
    last_daily_at TIMESTAMP NULL,
    updated_at TIMESTAMP NOT NULL,
    PRIMARY KEY (guild_id, user_id)
) ENGINE=InnoDB;

CREATE TABLE reputation (
    guild_id BIGINT UNSIGNED NOT NULL,
    user_id BIGINT UNSIGNED NOT NULL,
    points INT UNSIGNED NOT NULL,
    updated_at TIMESTAMP NOT NULL,
    PRIMARY KEY (guild_id, user_id)
) ENGINE=InnoDB;

CREATE TABLE reputation_events (
    id BIGINT UNSIGNED PRIMARY KEY,
    guild_id BIGINT UNSIGNED NOT NULL,
    giver_id BIGINT UNSIGNED NOT NULL,
    receiver_id BIGINT UNSIGNED NOT NULL,
    reason VARCHAR(255) NULL,
    created_at TIMESTAMP NOT NULL
) ENGINE=InnoDB;

-- This member has no XP row, but wallet and reputation data must still replay.
INSERT INTO economy_wallets
VALUES (18446744073709551615, 18446744073709551607, 130, 800,
    '2025-01-02 12:34:56', '2025-01-03 12:34:56');
INSERT INTO reputation
VALUES (18446744073709551615, 18446744073709551607, 6, '2025-01-04 12:34:56');
INSERT INTO reputation_events
VALUES (18, 18446744073709551615, 18446744073709551604, 18446744073709551607,
    'fixture-private-reputation-reason', '2025-01-04 12:34:56');

CREATE TABLE arpg_steam_discord_monitors (
    id BIGINT UNSIGNED PRIMARY KEY,
    guild_id BIGINT UNSIGNED NOT NULL,
    game_id BIGINT UNSIGNED NOT NULL,
    channel_id BIGINT UNSIGNED NOT NULL UNIQUE,
    display_name VARCHAR(80) NOT NULL,
    enabled TINYINT(1) NOT NULL,
    panel_message_id BIGINT UNSIGNED NULL,
    last_channel_name VARCHAR(100) NULL,
    last_panel_at DATETIME NULL,
    last_success_at DATETIME NULL,
    last_error_at DATETIME NULL,
    consecutive_failures SMALLINT UNSIGNED NOT NULL,
    last_error VARCHAR(500) NULL,
    created_at TIMESTAMP(6) NOT NULL,
    updated_at TIMESTAMP(6) NOT NULL
) ENGINE=InnoDB;

CREATE TABLE guild_roles (
    `guild_id` BIGINT(20) UNSIGNED NOT NULL,
    `role_id` BIGINT(20) UNSIGNED NOT NULL,
    `name` VARCHAR(128) NOT NULL,
    `color` INT(10) UNSIGNED NOT NULL,
    `position` INT(11) NOT NULL,
    `updated_at` TIMESTAMP NOT NULL,
    PRIMARY KEY (guild_id, role_id)
) ENGINE=InnoDB;

CREATE TABLE guild_members (
    `guild_id` BIGINT(20) UNSIGNED NOT NULL,
    `user_id` BIGINT(20) UNSIGNED NOT NULL,
    `nickname` VARCHAR(128) NULL,
    `joined_at` TIMESTAMP NULL,
    `last_seen_at` TIMESTAMP NULL,
    `left_at` TIMESTAMP NULL,
    PRIMARY KEY (guild_id, user_id)
) ENGINE=InnoDB;

CREATE TABLE guild_member_roles (
    `guild_id` BIGINT(20) UNSIGNED NOT NULL,
    `user_id` BIGINT(20) UNSIGNED NOT NULL,
    `role_id` BIGINT(20) UNSIGNED NOT NULL,
    PRIMARY KEY (guild_id, user_id, role_id)
) ENGINE=InnoDB;

CREATE TABLE guild_roster_sync (
    `guild_id` BIGINT(20) UNSIGNED NOT NULL,
    `status` VARCHAR(16) NOT NULL,
    `last_synced_at` TIMESTAMP NULL,
    `member_count` INT(10) UNSIGNED NOT NULL,
    `last_error` VARCHAR(255) NOT NULL,
    `updated_at` TIMESTAMP NOT NULL,
    PRIMARY KEY (guild_id)
) ENGINE=InnoDB;

CREATE TABLE lfg_requests (
    `id` BIGINT(20) UNSIGNED NOT NULL,
    `guild_id` BIGINT(20) UNSIGNED NOT NULL,
    `requester_id` BIGINT(20) UNSIGNED NOT NULL,
    `activity` VARCHAR(120) NOT NULL,
    `note` VARCHAR(255) NULL,
    `channel_id` BIGINT(20) UNSIGNED NULL,
    `message_id` BIGINT(20) UNSIGNED NULL,
    `status` enum('open','closed') NOT NULL,
    `created_at` TIMESTAMP NOT NULL,
    `closed_at` TIMESTAMP NULL,
    PRIMARY KEY (id)
) ENGINE=InnoDB;

CREATE TABLE lfg_claims (
    `request_id` BIGINT(20) UNSIGNED NOT NULL,
    `user_id` BIGINT(20) UNSIGNED NOT NULL,
    `claimed_at` TIMESTAMP NOT NULL,
    PRIMARY KEY (request_id, user_id)
) ENGINE=InnoDB;

CREATE TABLE temp_voice_creators (
    `id` BIGINT(20) UNSIGNED NOT NULL,
    `guild_id` BIGINT(20) UNSIGNED NOT NULL,
    `creator_channel_id` BIGINT(20) UNSIGNED NOT NULL,
    `category_id` BIGINT(20) UNSIGNED NULL,
    `interface_channel_id` BIGINT(20) UNSIGNED NULL,
    `default_name` VARCHAR(128) NOT NULL,
    `default_user_limit` INT(10) UNSIGNED NOT NULL,
    `ownerless` TINYINT(1) NOT NULL,
    `delete_delay_seconds` INT(10) UNSIGNED NOT NULL,
    `enabled` TINYINT(1) NOT NULL,
    PRIMARY KEY (id)
) ENGINE=InnoDB;

CREATE TABLE temp_voice_channels (
    `channel_id` BIGINT(20) UNSIGNED NOT NULL,
    `guild_id` BIGINT(20) UNSIGNED NOT NULL,
    `creator_id` BIGINT(20) UNSIGNED NOT NULL,
    `owner_id` BIGINT(20) UNSIGNED NULL,
    `name` VARCHAR(128) NOT NULL,
    `user_limit` INT(10) UNSIGNED NOT NULL,
    `privacy_mode` enum('public','locked','hidden') NOT NULL,
    `created_at` TIMESTAMP NOT NULL,
    `last_empty_at` TIMESTAMP NULL,
    `waiting_room` TINYINT(1) NOT NULL,
    PRIMARY KEY (channel_id)
) ENGINE=InnoDB;

CREATE TABLE temp_voice_user_profiles (
    `guild_id` BIGINT(20) UNSIGNED NOT NULL,
    `creator_id` BIGINT(20) UNSIGNED NOT NULL,
    `user_id` BIGINT(20) UNSIGNED NOT NULL,
    `channel_name` VARCHAR(100) NOT NULL,
    `channel_status` VARCHAR(500) NOT NULL,
    `updated_at` TIMESTAMP NOT NULL,
    PRIMARY KEY (guild_id, creator_id, user_id)
) ENGINE=InnoDB;

CREATE TABLE temp_voice_interface_messages (
    `guild_id` BIGINT(20) UNSIGNED NOT NULL,
    `channel_id` BIGINT(20) UNSIGNED NOT NULL,
    `message_id` BIGINT(20) UNSIGNED NOT NULL,
    `posted_by` BIGINT(20) UNSIGNED NULL,
    `created_at` TIMESTAMP NOT NULL,
    `updated_at` TIMESTAMP NOT NULL,
    PRIMARY KEY (guild_id, channel_id, message_id)
) ENGINE=InnoDB;

CREATE TABLE arpg_steam_league_memory (
    `season_id` BIGINT(20) UNSIGNED NOT NULL,
    `observed_at` DATETIME NULL,
    `player_count` INT(10) UNSIGNED NULL,
    `measurement_kind` enum('exact','first_after_start','nearest_hourly','launch_day_peak','launch_month_peak','unavailable') NOT NULL,
    `source` VARCHAR(32) NOT NULL,
    `source_url` VARCHAR(2048) NOT NULL,
    `note` VARCHAR(500) NULL,
    `created_at` TIMESTAMP(6) NOT NULL,
    `updated_at` TIMESTAMP(6) NOT NULL,
    PRIMARY KEY (season_id)
) ENGINE=InnoDB;

CREATE TABLE arpg_steam_player_aggregates (
    `game_id` BIGINT(20) UNSIGNED NOT NULL,
    `source` VARCHAR(32) NOT NULL,
    `granularity` enum('day','month') NOT NULL,
    `period_start` DATETIME NOT NULL,
    `period_end` DATETIME NOT NULL,
    `average_players` DECIMAL(14,2) NULL,
    `peak_players` INT(10) UNSIGNED NOT NULL,
    `source_url` VARCHAR(2048) NOT NULL,
    `retrieved_at` DATETIME NOT NULL,
    `source_snapshot_sha256` CHAR(64) NOT NULL,
    `dataset_sha256` CHAR(64) NOT NULL,
    `created_at` TIMESTAMP(6) NOT NULL,
    PRIMARY KEY (game_id, source, granularity, period_start)
) ENGINE=InnoDB;

CREATE TABLE arpg_steam_player_records (
    `game_id` BIGINT(20) UNSIGNED NOT NULL,
    `record_kind` enum('all_time_peak') NOT NULL,
    `player_count` INT(10) UNSIGNED NOT NULL,
    `observed_at` DATETIME NULL,
    `source` VARCHAR(32) NOT NULL,
    `source_url` VARCHAR(2048) NOT NULL,
    `retrieved_at` DATETIME NOT NULL,
    `source_snapshot_sha256` CHAR(64) NOT NULL,
    `note` VARCHAR(500) NOT NULL,
    `created_at` TIMESTAMP(6) NOT NULL,
    `updated_at` TIMESTAMP(6) NOT NULL,
    PRIMARY KEY (game_id, record_kind)
) ENGINE=InnoDB;

CREATE TABLE poe2_mods (
    `id` BIGINT(20) UNSIGNED NOT NULL,
    `category` VARCHAR(24) NOT NULL,
    `mod_group` VARCHAR(40) NOT NULL,
    `token` VARCHAR(256) NOT NULL,
    `mod_text` VARCHAR(512) NOT NULL,
    `mod_name` VARCHAR(160) NOT NULL,
    `sort_order` INT(11) NOT NULL,
    `enabled` TINYINT(1) NOT NULL,
    `updated_at` TIMESTAMP NOT NULL,
    PRIMARY KEY (id)
) ENGINE=InnoDB;

CREATE TABLE poe2_omens (
    `id` BIGINT(20) UNSIGNED NOT NULL,
    `name` VARCHAR(96) NOT NULL,
    `effect` VARCHAR(255) NOT NULL,
    `affected_currency` VARCHAR(96) NOT NULL,
    `enabled` TINYINT(1) NOT NULL,
    `updated_at` TIMESTAMP NOT NULL,
    PRIMARY KEY (id)
) ENGINE=InnoDB;

CREATE TABLE poe2_trade_stats (
    `stat_id` VARCHAR(80) NOT NULL,
    `grp` VARCHAR(24) NOT NULL,
    `stat_text` VARCHAR(512) NOT NULL,
    `updated_at` TIMESTAMP NOT NULL,
    PRIMARY KEY (stat_id)
) ENGINE=InnoDB;

CREATE TABLE poe2_affixes (
    `id` BIGINT(20) UNSIGNED NOT NULL,
    `category` VARCHAR(64) NOT NULL,
    `affix_group` VARCHAR(96) NOT NULL,
    `description` VARCHAR(255) NOT NULL,
    `affix_side` enum('prefix','suffix') NOT NULL,
    `tags` VARCHAR(255) NOT NULL,
    `weight` INT(11) NOT NULL,
    `max_ilvl` INT(11) NOT NULL,
    `tier_count` INT(11) NOT NULL,
    `value_min` INT(11) NOT NULL,
    `value_max` INT(11) NOT NULL,
    `source` VARCHAR(16) NOT NULL,
    `enabled` TINYINT(1) NOT NULL,
    `updated_at` TIMESTAMP NOT NULL,
    PRIMARY KEY (id)
) ENGINE=InnoDB;

CREATE TABLE poe2_currencies (
    `id` BIGINT(20) UNSIGNED NOT NULL,
    `name` VARCHAR(96) NOT NULL,
    `mechanic_class` VARCHAR(48) NOT NULL,
    `min_mods` INT(11) NOT NULL,
    `max_mods` INT(11) NOT NULL,
    `min_mod_level` INT(11) NOT NULL,
    `config_json` TEXT NULL,
    `enabled` TINYINT(1) NOT NULL,
    `updated_at` TIMESTAMP NOT NULL,
    `value_exalt` BIGINT(20) NOT NULL,
    `value_divine` DOUBLE NULL,
    `change7d` DOUBLE NULL,
    `price_updated_at` TIMESTAMP NULL,
    PRIMARY KEY (id)
) ENGINE=InnoDB;

CREATE TABLE poe2_meta_league (
    `url_slug` VARCHAR(64) NOT NULL,
    `name` VARCHAR(96) NOT NULL,
    `mode` VARCHAR(32) NOT NULL,
    `label` VARCHAR(96) NOT NULL,
    `characters` INT(11) NULL,
    `ascendancies` INT(11) NULL,
    `active` TINYINT(1) NOT NULL,
    `last_seen_at` TIMESTAMP NOT NULL,
    `updated_at` TIMESTAMP NOT NULL,
    PRIMARY KEY (url_slug)
) ENGINE=InnoDB;

CREATE TABLE poe2_meta_build (
    `id` BIGINT(20) UNSIGNED NOT NULL,
    `league_slug` VARCHAR(64) NOT NULL,
    `rank` INT(11) NOT NULL,
    `tier` CHAR(2) NOT NULL,
    `cls` VARCHAR(48) NOT NULL,
    `asc_name` VARCHAR(64) NOT NULL,
    `asc_slug` VARCHAR(64) NOT NULL,
    `skill` VARCHAR(96) NOT NULL,
    `pop` DOUBLE NOT NULL,
    `delta` DOUBLE NULL,
    `n` INT(11) NOT NULL,
    `tag` TEXT NULL,
    PRIMARY KEY (id)
) ENGINE=InnoDB;

CREATE TABLE poe2_economy_meta (
    `league_name` VARCHAR(64) NOT NULL,
    `primary_curr` VARCHAR(48) NOT NULL,
    `secondary_curr` VARCHAR(48) NOT NULL,
    `rate_exalted` DOUBLE NOT NULL,
    `rate_chaos` DOUBLE NOT NULL,
    `updated_at` TIMESTAMP NOT NULL,
    PRIMARY KEY (league_name)
) ENGINE=InnoDB;

INSERT INTO guild_roles (guild_id, role_id, name, color, position, updated_at)
VALUES (18446744073709551615, 18446744073709551605, 'Fixture role', 1122867, -1, '2025-01-02 12:34:56');

INSERT INTO guild_members (guild_id, user_id, nickname, joined_at, last_seen_at, left_at)
VALUES (18446744073709551615, 18446744073709551607, 'Fixture member', '2025-01-02 12:34:56', '2025-01-02 12:34:56', NULL);

INSERT INTO guild_member_roles (guild_id, user_id, role_id)
VALUES (18446744073709551615, 18446744073709551607, 18446744073709551605);

INSERT INTO guild_roster_sync (guild_id, status, last_synced_at, member_count, last_error, updated_at)
VALUES (18446744073709551615, 'completed', '2025-01-02 12:34:56', 1, '', '2025-01-02 12:34:56');

INSERT INTO lfg_requests (id, guild_id, requester_id, activity, note, channel_id, message_id, status, created_at, closed_at)
VALUES (151, 18446744073709551615, 18446744073709551607, 'Fixture campaign', NULL, NULL, NULL, 'closed', '2025-01-02 12:34:56', '2025-01-02 12:34:56');

INSERT INTO lfg_claims (request_id, user_id, claimed_at)
VALUES (151, 18446744073709551607, '2025-01-02 12:34:56');

INSERT INTO temp_voice_creators (id, guild_id, creator_channel_id, category_id, interface_channel_id, default_name, default_user_limit, ownerless, delete_delay_seconds, enabled)
VALUES (27, 18446744073709551615, 18446744073709551608, NULL, 18446744073709551603, 'Room {user}', 4, 0, 120, 1);

INSERT INTO temp_voice_channels (channel_id, guild_id, creator_id, owner_id, name, user_limit, privacy_mode, created_at, last_empty_at, waiting_room)
VALUES (18446744073709551603, 18446744073709551615, 27, 18446744073709551607, 'Fixture room', 4, 'locked', '2025-01-02 12:34:56', '2025-01-02 12:34:56', 0);

INSERT INTO temp_voice_user_profiles (guild_id, creator_id, user_id, channel_name, channel_status, updated_at)
VALUES (18446744073709551615, 27, 18446744073709551607, 'Fixture profile', 'Ready', '2025-01-02 12:34:56');

INSERT INTO temp_voice_interface_messages (guild_id, channel_id, message_id, posted_by, created_at, updated_at)
VALUES (18446744073709551615, 18446744073709551603, 18446744073709551606, 18446744073709551607, '2025-01-02 12:34:56', '2025-01-02 12:34:56');

INSERT INTO arpg_steam_league_memory (season_id, observed_at, player_count, measurement_kind, source, source_url, note, created_at, updated_at)
VALUES (17, NULL, NULL, 'unavailable', 'fixture', 'https://example.invalid/fixture', 'Fixture note', '2025-01-02 12:34:56.123456', '2025-01-02 12:34:56.123456');

INSERT INTO arpg_steam_discord_monitors (id, guild_id, game_id, channel_id, display_name, enabled,
    panel_message_id, last_panel_at, last_success_at, consecutive_failures, last_error, created_at, updated_at)
VALUES (42, 18446744073709551615, 41, 18446744073709551604, 'Fixture panel', 1,
    18446744073709551602, '2025-01-02 12:34:56', '2025-01-02 12:34:56', 0, '',
    '2025-01-02 12:34:56.123456', '2025-01-02 12:34:56.123456');

INSERT INTO arpg_steam_player_aggregates (game_id, source, granularity, period_start, period_end, average_players, peak_players, source_url, retrieved_at, source_snapshot_sha256, dataset_sha256, created_at)
VALUES (41, 'fixture', 'day', '2025-01-02 12:34:56', '2025-01-03 12:34:56', 145.20, 300, 'https://example.invalid/fixture', '2025-01-02 12:34:56', 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb', '2025-01-02 12:34:56.123456');

INSERT INTO arpg_steam_player_records (game_id, record_kind, player_count, observed_at, source, source_url, retrieved_at, source_snapshot_sha256, note, created_at, updated_at)
VALUES (41, 'all_time_peak', 500, NULL, 'fixture', 'https://example.invalid/fixture', '2025-01-02 12:34:56', 'cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc', 'Fixture', '2025-01-02 12:34:56.123456', '2025-01-02 12:34:56.123456');

INSERT INTO poe2_mods (id, category, mod_group, token, mod_text, mod_name, sort_order, enabled, updated_at)
VALUES (3, 'fixture', 'fixture-group', 'fixture-text', 'Text', 'Name', -1, 1, '2025-01-02 12:34:56');

INSERT INTO poe2_omens (id, name, effect, affected_currency, enabled, updated_at)
VALUES (3, 'Omen fixture', 'Fixture effect', 'Fixture currency', 1, '2025-01-02 12:34:56');

INSERT INTO poe2_trade_stats (stat_id, grp, stat_text, updated_at)
VALUES ('fixture.word', 'fixture', 'Fixture label', '2025-01-02 12:34:56');

INSERT INTO poe2_affixes (id, category, affix_group, description, affix_side, tags, weight, max_ilvl, tier_count, value_min, value_max, source, enabled, updated_at)
VALUES (3, 'fixture', 'fixture-group', 'Fixture affix', 'prefix', 'fixture', 5, 40, 3, -2, 7, 'fixture', 1, '2025-01-02 12:34:56');

INSERT INTO poe2_currencies (id, name, mechanic_class, min_mods, max_mods, min_mod_level, config_json, enabled, updated_at, value_exalt, value_divine, change7d, price_updated_at)
VALUES (3, 'Fixture currency', 'fixture', 0, 3, 1, '{"fixture":[1,true]}', 1, '2025-01-02 12:34:56', -4, 0.5, -0.125, NULL);

INSERT INTO poe2_meta_league (url_slug, name, mode, label, characters, ascendancies, active, last_seen_at, updated_at)
VALUES ('fixture-league', 'Fixture League', 'fixture', 'Fixture', 7, NULL, 1, '2025-01-02 12:34:56', '2025-01-02 12:34:56');

INSERT INTO poe2_meta_build (id, league_slug, rank, tier, cls, asc_name, asc_slug, skill, pop, delta, n, tag)
VALUES (3, 'fixture-league', 1, 'A', 'Fixture', 'Fixture', 'fixture', 'Fixture skill', 1, 0, 7, NULL);

INSERT INTO poe2_economy_meta (league_name, primary_curr, secondary_curr, rate_exalted, rate_chaos, updated_at)
VALUES ('Fixture League', 'fixture', 'fixture-alt', 1, 2.5, '2025-01-02 12:34:56');
