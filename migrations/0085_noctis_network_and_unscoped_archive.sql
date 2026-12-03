ALTER TABLE arpg_network_monitors
    ADD COLUMN legacy_enabled BOOLEAN,
    ADD COLUMN legacy_game_key TEXT REFERENCES arpg_games (game_key),
    ADD COLUMN include_terms TEXT[],
    ADD COLUMN exclude_terms TEXT[],
    ADD COLUMN max_posts_per_poll SMALLINT,
    ADD COLUMN legacy_created_at TIMESTAMPTZ;

CREATE TABLE noctis_network_sources (
    legacy_id BIGINT PRIMARY KEY,
    guild_id TEXT NOT NULL,
    monitor_id BIGINT NOT NULL,
    source_type TEXT NOT NULL CHECK (source_type IN ('steam_news', 'reddit_atom', 'youtube_search')),
    source TEXT NOT NULL,
    source_label TEXT NOT NULL,
    relevance_mode TEXT NOT NULL CHECK (relevance_mode IN ('strict', 'source_scoped')),
    enabled BOOLEAN NOT NULL,
    initialized_at TIMESTAMPTZ,
    initialization_started_at TIMESTAMPTZ,
    initialization_lease_expires_at TIMESTAMPTZ,
    last_success_at TIMESTAMPTZ,
    last_error_at TIMESTAMPTZ,
    consecutive_failures INTEGER NOT NULL,
    next_attempt_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL,
    UNIQUE (guild_id, monitor_id, legacy_id),
    UNIQUE (guild_id, monitor_id, source_type, source),
    FOREIGN KEY (guild_id, monitor_id)
        REFERENCES arpg_network_monitors (guild_id, legacy_id) ON DELETE CASCADE
);

CREATE TABLE noctis_network_item_history (
    legacy_id BIGINT PRIMARY KEY,
    guild_id TEXT NOT NULL,
    monitor_id BIGINT NOT NULL,
    source_id BIGINT NOT NULL,
    item_key BYTEA NOT NULL CHECK (octet_length(item_key) = 32),
    external_id TEXT NOT NULL,
    title TEXT NOT NULL,
    url TEXT NOT NULL,
    author TEXT,
    published_label TEXT,
    published_at_epoch BIGINT,
    published_earliest_epoch BIGINT,
    state TEXT NOT NULL CHECK (state IN ('pending', 'delivering', 'posted', 'suppressed', 'failed', 'discarded')),
    post_attempts SMALLINT NOT NULL,
    discord_message_id TEXT,
    delivery_channel_id TEXT,
    delivery_started_at TIMESTAMPTZ,
    lease_expires_at TIMESTAMPTZ,
    discovered_at TIMESTAMPTZ NOT NULL,
    last_seen_at TIMESTAMPTZ NOT NULL,
    posted_at TIMESTAMPTZ,
    UNIQUE (guild_id, monitor_id, item_key),
    FOREIGN KEY (guild_id, monitor_id, source_id)
        REFERENCES noctis_network_sources (guild_id, monitor_id, legacy_id) ON DELETE CASCADE
);
CREATE INDEX noctis_network_item_source_idx
    ON noctis_network_item_history (guild_id, monitor_id, source_id);

CREATE TABLE noctis_unscoped_archive (
    message_id TEXT PRIMARY KEY,
    author_user_id TEXT NOT NULL,
    content TEXT NOT NULL CHECK (content LIKE 'enc:v1:%'),
    created_at TIMESTAMPTZ NOT NULL,
    edited_at TIMESTAMPTZ,
    deleted_at TIMESTAMPTZ,
    expires_at TIMESTAMPTZ
);
CREATE INDEX noctis_unscoped_archive_author_idx ON noctis_unscoped_archive (author_user_id, created_at);
CREATE INDEX noctis_unscoped_archive_expiry_idx ON noctis_unscoped_archive (expires_at)
    WHERE expires_at IS NOT NULL;
