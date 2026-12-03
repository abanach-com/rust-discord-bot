CREATE TABLE noctis_poe2_meta_history (
    legacy_id NUMERIC(20, 0) PRIMARY KEY,
    league TEXT NOT NULL REFERENCES poe2_meta_league (league),
    sampled_at TIMESTAMPTZ NOT NULL,
    total INTEGER NOT NULL CHECK (total >= 0),
    shares JSONB CHECK (jsonb_typeof(shares) = 'object'),
    UNIQUE (league, sampled_at)
);

CREATE TABLE noctis_poe2_exclusion_sets (
    legacy_id NUMERIC(20, 0) PRIMARY KEY,
    game VARCHAR(8) NOT NULL,
    group_id VARCHAR(64) NOT NULL,
    description VARCHAR(255) NOT NULL,
    patterns TEXT[] NOT NULL,
    enabled BOOLEAN NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX noctis_poe2_exclusion_sets_enabled_idx
    ON noctis_poe2_exclusion_sets (game, group_id) WHERE enabled;

CREATE TABLE noctis_poe2_system_recipes (
    legacy_id NUMERIC(20, 0) PRIMARY KEY,
    owner TEXT NOT NULL CHECK (owner = 'system'),
    name VARCHAR(128) NOT NULL,
    game VARCHAR(8) NOT NULL,
    goal VARCHAR(255) NOT NULL,
    recipe JSONB NOT NULL CHECK (jsonb_typeof(recipe) = 'object'),
    created_at TIMESTAMPTZ NOT NULL
);

-- These source observations do not make a local file eligible for use.
CREATE TABLE noctis_poe2_asset_observations (
    asset_key VARCHAR(48) PRIMARY KEY,
    version VARCHAR(64) NOT NULL,
    etag VARCHAR(128),
    fetched_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE noctis_poe2_reconstructed_builds (
    ascendancy_key VARCHAR(64) PRIMARY KEY,
    league VARCHAR(64) NOT NULL,
    title VARCHAR(255) NOT NULL,
    author VARCHAR(255) NOT NULL,
    description TEXT,
    ascendancy VARCHAR(24) NOT NULL,
    -- Preserve the literal ordered payload used by the source loader.
    build_min TEXT,
    pob_export TEXT,
    quality JSONB CHECK (jsonb_typeof(quality) = 'object'),
    source_account VARCHAR(96) NOT NULL,
    source_name VARCHAR(96) NOT NULL,
    source_url TEXT,
    updated_at TIMESTAMPTZ NOT NULL
);

-- This catalog has source publication flags but carries no Discord bindings.
CREATE TABLE noctis_community_game_catalog (
    slug VARCHAR(64) PRIMARY KEY,
    name VARCHAR(128) NOT NULL,
    category TEXT NOT NULL CHECK (category IN ('arpg', 'mmorpg', 'other')),
    description TEXT,
    icon_url VARCHAR(512),
    banner_url VARCHAR(512),
    accent_color VARCHAR(16),
    recruitment_open BOOLEAN NOT NULL,
    visible BOOLEAN NOT NULL,
    sort_order INTEGER NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE noctis_guild_message_cache (
    guild_id TEXT NOT NULL REFERENCES guilds (guild_id),
    channel_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    author_user_id TEXT NOT NULL,
    content_preview VARCHAR(512),
    deleted BOOLEAN NOT NULL,
    edited_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ,
    PRIMARY KEY (guild_id, channel_id, message_id)
);
CREATE INDEX noctis_guild_message_cache_author_idx
    ON noctis_guild_message_cache (guild_id, author_user_id);
CREATE INDEX noctis_guild_message_cache_expiry_idx
    ON noctis_guild_message_cache (expires_at) WHERE expires_at IS NOT NULL;

-- Completed guild-wide backfills cannot be resumed as channel cursors.
CREATE TABLE noctis_archive_backfill_runs (
    guild_id TEXT PRIMARY KEY REFERENCES guilds (guild_id),
    status TEXT NOT NULL CHECK (status = 'done'),
    since_days INTEGER NOT NULL CHECK (since_days >= 0),
    channels_total INTEGER NOT NULL CHECK (channels_total >= 0),
    channels_done INTEGER NOT NULL CHECK (channels_done BETWEEN 0 AND channels_total),
    messages_archived BIGINT NOT NULL CHECK (messages_archived >= 0),
    started_at TIMESTAMPTZ,
    finished_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL
);

ALTER TABLE cms_site_settings ADD COLUMN updated_by_user_id TEXT;
CREATE INDEX cms_site_settings_editor_idx ON cms_site_settings (guild_id, updated_by_user_id)
    WHERE updated_by_user_id IS NOT NULL;

ALTER TABLE cms_taxonomies ADD COLUMN parent_id BIGINT,
    ADD COLUMN description TEXT, ADD COLUMN color TEXT, ADD COLUMN sort_order INTEGER;
ALTER TABLE cms_taxonomies ADD CONSTRAINT cms_taxonomies_parent_fk
    FOREIGN KEY (guild_id, parent_id) REFERENCES cms_taxonomies (guild_id, legacy_id)
    DEFERRABLE INITIALLY DEFERRED;
ALTER TABLE cms_taxonomies ADD CHECK (parent_id IS DISTINCT FROM legacy_id);
