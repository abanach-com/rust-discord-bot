CREATE TABLE poe_price_history (
    game SMALLINT NOT NULL CHECK (game IN (1, 2)),
    league TEXT NOT NULL,
    item_key TEXT NOT NULL,
    captured_at TIMESTAMPTZ NOT NULL,
    price DOUBLE PRECISION NOT NULL CHECK (price >= 0),
    payload JSONB NOT NULL DEFAULT '{}'::JSONB,
    PRIMARY KEY (game, league, item_key, captured_at),
    CHECK (price > '-Infinity'::DOUBLE PRECISION AND price < 'Infinity'::DOUBLE PRECISION)
);
CREATE INDEX poe_price_history_1_idx ON poe_price_history (captured_at);

CREATE TABLE poe_price_watchlist (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    game SMALLINT NOT NULL CHECK (game IN (1, 2)),
    league TEXT NOT NULL,
    item_key TEXT NOT NULL,
    threshold DOUBLE PRECISION,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, user_id, game, league, item_key),
    CHECK (threshold > '-Infinity'::DOUBLE PRECISION AND threshold < 'Infinity'::DOUBLE PRECISION)
);

CREATE TABLE poe_builds (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    game SMALLINT NOT NULL CHECK (game IN (1, 2)),
    league TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    title TEXT NOT NULL,
    build_data JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, legacy_id)
);
CREATE INDEX poe_builds_1_idx ON poe_builds (guild_id, user_id, updated_at DESC, legacy_id);

CREATE TABLE poe_build_snapshots (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    build_id BIGINT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0),
    build_data JSONB NOT NULL DEFAULT '{}'::JSONB,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, build_id, revision),
    FOREIGN KEY (guild_id, build_id) REFERENCES poe_builds (guild_id, legacy_id) ON DELETE CASCADE
);
CREATE INDEX poe_build_snapshots_1_idx ON poe_build_snapshots (guild_id, user_id);
CREATE INDEX poe_build_snapshots_2_idx ON poe_build_snapshots (created_at);

CREATE TABLE pob_builds (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    game SMALLINT NOT NULL CHECK (game IN (1, 2)),
    league TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    title TEXT NOT NULL,
    visibility TEXT NOT NULL DEFAULT 'private' CHECK (visibility IN ('private', 'guild', 'public')),
    settings JSONB NOT NULL DEFAULT '{}'::JSONB,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, legacy_id)
);
CREATE INDEX pob_builds_1_idx ON pob_builds (guild_id, user_id, updated_at DESC, legacy_id);

CREATE TABLE pob_build_versions (
    guild_id TEXT NOT NULL,
    build_id BIGINT NOT NULL,
    version INTEGER NOT NULL CHECK (version > 0),
    author_user_id TEXT NOT NULL,
    build_code TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, build_id, version),
    FOREIGN KEY (guild_id, build_id) REFERENCES pob_builds (guild_id, legacy_id) ON DELETE CASCADE
);
CREATE INDEX pob_build_versions_1_idx ON pob_build_versions (guild_id, author_user_id);
CREATE INDEX pob_build_versions_2_idx ON pob_build_versions (created_at);

CREATE TABLE pob_proposals (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    build_id BIGINT NOT NULL,
    proposal JSONB NOT NULL DEFAULT '{}'::JSONB,
    status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'accepted', 'rejected', 'withdrawn')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, legacy_id),
    FOREIGN KEY (guild_id, build_id) REFERENCES pob_builds (guild_id, legacy_id) ON DELETE CASCADE
);
CREATE INDEX pob_proposals_1_idx ON pob_proposals (guild_id, build_id, created_at DESC, legacy_id);
CREATE INDEX pob_proposals_2_idx ON pob_proposals (guild_id, user_id);

CREATE TABLE pob_comments (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    build_id BIGINT NOT NULL,
    body TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, legacy_id),
    FOREIGN KEY (guild_id, build_id) REFERENCES pob_builds (guild_id, legacy_id) ON DELETE CASCADE
);
CREATE INDEX pob_comments_1_idx ON pob_comments (guild_id, build_id, created_at DESC, legacy_id);
CREATE INDEX pob_comments_2_idx ON pob_comments (guild_id, user_id);

CREATE TABLE pob_reactions (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    build_id BIGINT NOT NULL,
    emoji_key TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, build_id, user_id, emoji_key),
    FOREIGN KEY (guild_id, build_id) REFERENCES pob_builds (guild_id, legacy_id) ON DELETE CASCADE
);
CREATE INDEX pob_reactions_1_idx ON pob_reactions (guild_id, user_id);

CREATE TABLE pob_storage_usage (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    byte_size BIGINT NOT NULL CHECK (byte_size >= 0),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, user_id)
);

CREATE TABLE pob_user_files (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    filename TEXT NOT NULL,
    storage_key TEXT NOT NULL,
    byte_size BIGINT NOT NULL CHECK (byte_size >= 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, legacy_id)
);
CREATE INDEX pob_user_files_1_idx ON pob_user_files (guild_id, user_id, created_at DESC, legacy_id);

CREATE TABLE pob_poe_oauth_tokens (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    access_token TEXT NOT NULL,
    refresh_token TEXT,
    expires_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, user_id),
    CHECK (access_token ~ '^enc:v1:[^:]+:[0-9a-f]{24}:[0-9a-f]{32,}$'),
    CHECK (refresh_token ~ '^enc:v1:[^:]+:[0-9a-f]{24}:[0-9a-f]{32,}$')
);
CREATE INDEX pob_poe_oauth_tokens_1_idx ON pob_poe_oauth_tokens (expires_at) WHERE expires_at IS NOT NULL;
