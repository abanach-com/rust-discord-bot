CREATE TABLE arpg_games (
    game_key TEXT NOT NULL,
    name TEXT NOT NULL,
    steam_app_id BIGINT CHECK (steam_app_id > 0),
    settings JSONB NOT NULL DEFAULT '{}'::JSONB,
    PRIMARY KEY (game_key)
);

CREATE TABLE arpg_seasons (
    legacy_id BIGINT NOT NULL,
    game_key TEXT NOT NULL,
    name TEXT NOT NULL,
    starts_at TIMESTAMPTZ,
    ends_at TIMESTAMPTZ,
    details JSONB NOT NULL DEFAULT '{}'::JSONB,
    PRIMARY KEY (legacy_id),
    FOREIGN KEY (game_key) REFERENCES arpg_games (game_key) ON DELETE CASCADE,
    CHECK (ends_at IS NULL OR starts_at IS NULL OR ends_at >= starts_at)
);
CREATE INDEX arpg_seasons_1_idx ON arpg_seasons (game_key, starts_at DESC, legacy_id);

CREATE TABLE arpg_news (
    legacy_id BIGINT NOT NULL,
    game_key TEXT NOT NULL,
    title TEXT NOT NULL,
    url TEXT NOT NULL,
    published_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (legacy_id),
    FOREIGN KEY (game_key) REFERENCES arpg_games (game_key) ON DELETE CASCADE
);
CREATE INDEX arpg_news_1_idx ON arpg_news (game_key, published_at DESC, legacy_id);
CREATE INDEX arpg_news_2_idx ON arpg_news (published_at);

CREATE TABLE arpg_streams (
    legacy_id BIGINT NOT NULL,
    game_key TEXT NOT NULL,
    provider TEXT NOT NULL,
    external_stream_key TEXT NOT NULL,
    metadata JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (legacy_id),
    FOREIGN KEY (game_key) REFERENCES arpg_games (game_key) ON DELETE CASCADE,
    UNIQUE (game_key, provider, external_stream_key)
);
CREATE INDEX arpg_streams_1_idx ON arpg_streams (updated_at);

CREATE TABLE arpg_network_monitors (
    guild_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    channel_id TEXT NOT NULL,
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    settings JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, legacy_id)
);
CREATE INDEX arpg_network_monitors_1_idx ON arpg_network_monitors (guild_id, channel_id);

CREATE TABLE arpg_network_sources (
    legacy_id BIGINT NOT NULL,
    game_key TEXT NOT NULL,
    source_key TEXT NOT NULL,
    watermark TEXT,
    polled_at TIMESTAMPTZ,
    settings JSONB NOT NULL DEFAULT '{}'::JSONB,
    PRIMARY KEY (legacy_id),
    FOREIGN KEY (game_key) REFERENCES arpg_games (game_key) ON DELETE CASCADE,
    UNIQUE (game_key, source_key)
);
CREATE INDEX arpg_network_sources_1_idx ON arpg_network_sources (polled_at);

CREATE TABLE arpg_network_items (
    source_id BIGINT NOT NULL,
    item_key BYTEA NOT NULL CHECK (octet_length(item_key) = 32),
    payload JSONB NOT NULL DEFAULT '{}'::JSONB,
    published_at TIMESTAMPTZ,
    discovered_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (source_id, item_key),
    FOREIGN KEY (source_id) REFERENCES arpg_network_sources (legacy_id) ON DELETE CASCADE
);
CREATE INDEX arpg_network_items_1_idx ON arpg_network_items (discovered_at, source_id, item_key);

CREATE TABLE arpg_steam_discord_monitors (
    guild_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    game_key TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    panel_message_id TEXT,
    settings JSONB NOT NULL DEFAULT '{}'::JSONB,
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    PRIMARY KEY (guild_id, legacy_id),
    FOREIGN KEY (game_key) REFERENCES arpg_games (game_key) ON DELETE CASCADE
);
CREATE INDEX arpg_steam_discord_monitors_1_idx ON arpg_steam_discord_monitors (guild_id, game_key);
CREATE INDEX arpg_steam_discord_monitors_2_idx ON arpg_steam_discord_monitors (game_key);

CREATE TABLE arpg_steam_league_memory (
    game_key TEXT NOT NULL,
    league TEXT NOT NULL,
    last_sampled_at TIMESTAMPTZ,
    state JSONB NOT NULL DEFAULT '{}'::JSONB,
    PRIMARY KEY (game_key, league),
    FOREIGN KEY (game_key) REFERENCES arpg_games (game_key) ON DELETE CASCADE
);

CREATE TABLE arpg_steam_player_aggregates (
    game_key TEXT NOT NULL,
    bucket_at TIMESTAMPTZ NOT NULL,
    sample_count BIGINT NOT NULL CHECK (sample_count >= 0),
    average_players DOUBLE PRECISION NOT NULL CHECK (average_players >= 0),
    peak_players BIGINT NOT NULL CHECK (peak_players >= 0),
    PRIMARY KEY (game_key, bucket_at),
    FOREIGN KEY (game_key) REFERENCES arpg_games (game_key) ON DELETE CASCADE,
    CHECK (average_players > '-Infinity'::DOUBLE PRECISION AND average_players < 'Infinity'::DOUBLE PRECISION)
);
CREATE INDEX arpg_steam_player_aggregates_1_idx ON arpg_steam_player_aggregates (bucket_at);

CREATE TABLE arpg_steam_player_records (
    game_key TEXT NOT NULL,
    record_kind TEXT NOT NULL,
    player_count BIGINT NOT NULL CHECK (player_count >= 0),
    recorded_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (game_key, record_kind),
    FOREIGN KEY (game_key) REFERENCES arpg_games (game_key) ON DELETE CASCADE
);

CREATE TABLE arpg_steam_player_samples (
    game_key TEXT NOT NULL,
    sampled_at TIMESTAMPTZ NOT NULL,
    player_count BIGINT NOT NULL CHECK (player_count >= 0),
    PRIMARY KEY (game_key, sampled_at),
    FOREIGN KEY (game_key) REFERENCES arpg_games (game_key) ON DELETE CASCADE
);
CREATE INDEX arpg_steam_player_samples_1_idx ON arpg_steam_player_samples (sampled_at);

CREATE TABLE arpg_api_clients (
    legacy_id BIGINT NOT NULL,
    name TEXT NOT NULL,
    secret_hash BYTEA NOT NULL CHECK (octet_length(secret_hash) > 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    revoked_at TIMESTAMPTZ,
    PRIMARY KEY (legacy_id)
);

CREATE TABLE arpg_api_tokens (
    legacy_id BIGINT NOT NULL,
    client_id BIGINT NOT NULL,
    token_hash BYTEA NOT NULL CHECK (octet_length(token_hash) > 0),
    scopes TEXT[] NOT NULL DEFAULT ARRAY[]::TEXT[],
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    PRIMARY KEY (legacy_id),
    FOREIGN KEY (client_id) REFERENCES arpg_api_clients (legacy_id) ON DELETE CASCADE,
    UNIQUE (token_hash)
);
CREATE INDEX arpg_api_tokens_1_idx ON arpg_api_tokens (client_id);
CREATE INDEX arpg_api_tokens_2_idx ON arpg_api_tokens (expires_at);
