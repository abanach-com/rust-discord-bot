CREATE TABLE poe2_meta_history (
    id BIGINT UNSIGNED PRIMARY KEY, league_slug VARCHAR(64) NOT NULL, t TIMESTAMP NOT NULL,
    total INT NOT NULL, shares LONGTEXT NULL, UNIQUE (league_slug, t)
) ENGINE=InnoDB;
INSERT INTO poe2_meta_history VALUES
    (1, 'fixture-league', '2025-01-03 12:00:00', 7, '{"fixture":52.125}'),
    (2, 'fixture-league', '2025-01-04 12:00:00', 8, NULL);

CREATE TABLE poe2_mod_exclusions (
    id BIGINT UNSIGNED PRIMARY KEY, game VARCHAR(8) NOT NULL, group_id VARCHAR(64) NOT NULL,
    description VARCHAR(255) NOT NULL, patterns TEXT NOT NULL, enabled TINYINT NOT NULL,
    updated_at TIMESTAMP NOT NULL
) ENGINE=InnoDB;
INSERT INTO poe2_mod_exclusions VALUES
    (1, 'poe2', 'fixture-exclusive', 'Example only', '["+# to Sample A","+# to Sample B"]', 1, '2025-01-03 12:00:00');

CREATE TABLE poe2_recipes (
    id BIGINT UNSIGNED PRIMARY KEY, owner VARCHAR(64) NOT NULL, name VARCHAR(128) NOT NULL,
    game VARCHAR(8) NOT NULL, goal VARCHAR(255) NOT NULL, steps_json MEDIUMTEXT NOT NULL,
    created_at TIMESTAMP NOT NULL
) ENGINE=InnoDB;
INSERT INTO poe2_recipes VALUES
    (1, 'system', 'Fixture recipe', 'poe2', 'Sample goal',
     '{"name":"Fixture recipe","game":"poe2","goal":"Sample goal","steps":[{"step":1,"action":"Sample action"}]}',
     '2025-01-03 12:00:00');

CREATE TABLE poe2_build_asset (
    akey VARCHAR(48) PRIMARY KEY, version VARCHAR(64) NOT NULL, etag VARCHAR(128) NULL, fetched_at TIMESTAMP NOT NULL
) ENGINE=InnoDB;
INSERT INTO poe2_build_asset VALUES ('fixture-tree', 'fixture-version', NULL, '2025-01-03 12:00:00');

CREATE TABLE poe2_build (
    asc_slug VARCHAR(64) PRIMARY KEY, league_slug VARCHAR(64) NOT NULL, name VARCHAR(255) NOT NULL,
    author VARCHAR(255) NOT NULL, description TEXT NULL, ascendancy VARCHAR(24) NOT NULL,
    build_min MEDIUMTEXT NULL, pob_export TEXT NULL, quality LONGTEXT NULL, source_account VARCHAR(96) NOT NULL,
    source_name VARCHAR(96) NOT NULL, source_url TEXT NULL, updated_at TIMESTAMP NOT NULL
) ENGINE=InnoDB;
INSERT INTO poe2_build VALUES
    ('fixture-build','fixture-league','Fixture build','Fixture author',NULL,'fixture',
     '{"author":"Fixture author","ascendancy":"fixture","name":"Fixture build","inventory_slots":[],"passives":[{"id":"sample"}],"skills":[]}',
     NULL,'{"isLoadable":true,"treeConnected":true,"gemCoverage":1.0,"hasDefence":false,"droppedPassives":0,"droppedGems":0}',
     'fixture-account','fixture-character','https://example.com/build','2025-01-03 12:00:00');

CREATE TABLE community_games (
    slug VARCHAR(64) PRIMARY KEY, name VARCHAR(128) NOT NULL, category ENUM('arpg','mmorpg','other') NOT NULL,
    description TEXT NULL, icon_url VARCHAR(512) NULL, banner_url VARCHAR(512) NULL, accent_color VARCHAR(16) NULL,
    discord_role_id BIGINT UNSIGNED NULL, announcement_channel_id BIGINT UNSIGNED NULL,
    recruitment_open TINYINT NOT NULL, visible TINYINT NOT NULL, sort_order INT NOT NULL,
    created_at TIMESTAMP NOT NULL, updated_at TIMESTAMP NOT NULL
) ENGINE=InnoDB;
INSERT INTO community_games VALUES
    ('fixture-show','Fixture visible','arpg',NULL,NULL,NULL,NULL,NULL,NULL,1,1,2,'2025-01-03 12:00:00','2025-01-04 12:00:00'),
    ('fixture-hide','Fixture hidden','other',NULL,NULL,NULL,NULL,NULL,NULL,0,0,1,'2025-01-03 12:00:00','2025-01-04 12:00:00');

CREATE TABLE message_cache (
    guild_id BIGINT UNSIGNED NULL, channel_id BIGINT UNSIGNED NOT NULL, message_id BIGINT UNSIGNED NOT NULL,
    author_id BIGINT UNSIGNED NULL, content_preview VARCHAR(512) NULL, deleted TINYINT NOT NULL,
    edited_at TIMESTAMP NULL, created_at TIMESTAMP NOT NULL, updated_at TIMESTAMP NOT NULL,
    PRIMARY KEY (channel_id, message_id)
) ENGINE=InnoDB;
INSERT INTO message_cache
SELECT guild_id, 778, 884, 1111, 'Synthetic retained preview', 1, NULL,
       UTC_TIMESTAMP() - INTERVAL 1 DAY, UTC_TIMESTAMP() FROM guilds;
INSERT INTO message_cache
SELECT guild_id, 778, 885, 1111, 'Synthetic expired preview', 0, NULL,
       UTC_TIMESTAMP() - INTERVAL 8 DAY, UTC_TIMESTAMP() FROM guilds;

CREATE TABLE message_backfill_status (
    guild_id BIGINT UNSIGNED PRIMARY KEY, status VARCHAR(16) NOT NULL,
    since_days INT NOT NULL, channels_total INT NOT NULL, channels_done INT NOT NULL, messages_archived BIGINT UNSIGNED NOT NULL,
    started_at TIMESTAMP NULL, finished_at TIMESTAMP NULL, last_error VARCHAR(255) NOT NULL,
    updated_at TIMESTAMP NOT NULL
) ENGINE=InnoDB;
INSERT INTO message_backfill_status
SELECT guild_id, 'done', 7, 3, 3, 42,
       '2025-01-03 12:00:00','2025-01-03 13:00:00','','2025-01-03 13:00:00' FROM guilds;

INSERT INTO archived_messages
    (id, guild_id, channel_id, message_id, author_id, content, created_at)
SELECT 5, guild_id, 778, 886, 1111, 'Synthetic plain guild archive', UTC_TIMESTAMP() - INTERVAL 1 DAY FROM guilds;
UPDATE scheduled_tasks
SET payload = JSON_SET(payload, '$.message_cache_days', 7) WHERE task_type = 'data_retention';

CREATE TABLE cms_site_settings (
    guild_id BIGINT UNSIGNED PRIMARY KEY,
    brand_name VARCHAR(500) NULL,
    brand_label VARCHAR(500) NULL,
    portal_title VARCHAR(500) NULL,
    portal_subtitle VARCHAR(500) NULL,
    public_badge VARCHAR(500) NULL,
    member_badge VARCHAR(500) NULL,
    admin_badge VARCHAR(500) NULL,
    login_label VARCHAR(500) NULL,
    nav_portal_label VARCHAR(500) NULL,
    nav_games_label VARCHAR(500) NULL,
    nav_guides_label VARCHAR(500) NULL,
    nav_tierlists_label VARCHAR(500) NULL,
    nav_builds_label VARCHAR(500) NULL,
    nav_ranking_label VARCHAR(500) NULL,
    nav_helpers_label VARCHAR(500) NULL,
    nav_tools_label VARCHAR(500) NULL,
    nav_craft_label VARCHAR(500) NULL,
    nav_member_label VARCHAR(500) NULL,
    nav_cms_label VARCHAR(500) NULL,
    nav_operations_label VARCHAR(500) NULL,
    game_switcher_label VARCHAR(500) NULL,
    empty_title VARCHAR(500) NULL,
    empty_text VARCHAR(500) NULL,
    empty_post_feed_text VARCHAR(500) NULL,
    empty_event_feed_text VARCHAR(500) NULL,
    logo_url VARCHAR(500) NULL,
    favicon_url VARCHAR(500) NULL,
    social_links_json LONGTEXT NOT NULL, theme_json LONGTEXT NOT NULL,
    updated_by BIGINT UNSIGNED NULL, updated_at TIMESTAMP NOT NULL
) ENGINE=InnoDB;
INSERT INTO cms_site_settings
    (guild_id, brand_name, portal_title, portal_subtitle, social_links_json, theme_json, updated_by, updated_at)
SELECT guild_id, 'Fixture branding', 'Fixture portal', 'Fixture subtitle', '[]', '{"accent":"example"}',
       1111, '2025-01-03 12:00:00' FROM guilds;

CREATE TABLE cms_taxonomies (
    id INT PRIMARY KEY, guild_id BIGINT UNSIGNED NOT NULL, slug VARCHAR(64) NOT NULL, name VARCHAR(64) NOT NULL,
    taxonomy_type VARCHAR(32) NOT NULL, parent_id INT NULL, description VARCHAR(255) NULL,
    color VARCHAR(16) NULL, sort_order INT NOT NULL
) ENGINE=InnoDB;
INSERT INTO cms_taxonomies
SELECT 1, guild_id, 'fixture-child', 'Fixture child', 'category', 2, NULL, NULL, 5 FROM guilds
UNION ALL SELECT 2, guild_id, 'fixture-parent', 'Fixture parent', 'category', NULL, 'Fixture taxonomy', NULL, 0 FROM guilds;

CREATE TABLE knowledge_pages (
    id BIGINT UNSIGNED PRIMARY KEY,
    guild_id BIGINT UNSIGNED NOT NULL,
    game_slug VARCHAR(8) NOT NULL,
    source_key VARCHAR(64) NOT NULL,
    source_slug VARCHAR(255) NULL,
    draft_revision_id BIGINT UNSIGNED NULL,
    published_revision_id BIGINT UNSIGNED NULL,
    created_by BIGINT UNSIGNED NOT NULL,
    updated_by BIGINT UNSIGNED NOT NULL,
    published_by BIGINT UNSIGNED NULL,
    published_at TIMESTAMP NULL,
    created_at TIMESTAMP NOT NULL,
    updated_at TIMESTAMP NOT NULL,
    UNIQUE (guild_id, game_slug, source_key)
) ENGINE=InnoDB;

CREATE TABLE knowledge_page_revisions (
    id BIGINT UNSIGNED PRIMARY KEY,
    page_id BIGINT UNSIGNED NOT NULL,
    title VARCHAR(200) NOT NULL,
    summary VARCHAR(2000) NULL,
    sections_json MEDIUMTEXT NOT NULL,
    changed_by BIGINT UNSIGNED NOT NULL,
    revision_note VARCHAR(255) NULL,
    created_at TIMESTAMP NOT NULL,
    KEY (page_id, id)
) ENGINE=InnoDB;

CREATE TABLE knowledge_editors (
    guild_id BIGINT UNSIGNED NOT NULL,
    user_id BIGINT UNSIGNED NOT NULL,
    granted_by BIGINT UNSIGNED NULL,
    created_at TIMESTAMP NOT NULL,
    PRIMARY KEY (guild_id, user_id)
) ENGINE=InnoDB;

CREATE TABLE member_links (
    guild_id BIGINT UNSIGNED NOT NULL,
    user_id BIGINT UNSIGNED NOT NULL,
    provider VARCHAR(32) NOT NULL,
    external_id VARCHAR(191) NOT NULL,
    external_name VARCHAR(191) NOT NULL,
    url VARCHAR(512) NOT NULL,
    verified TINYINT(1) NOT NULL,
    updated_at TIMESTAMP NOT NULL,
    PRIMARY KEY (guild_id, user_id, provider)
) ENGINE=InnoDB;
