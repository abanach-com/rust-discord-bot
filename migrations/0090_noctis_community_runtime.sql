-- Durable community state. The migration can also run before the Noctis import.
-- Legacy positive ledger IDs and locally generated negative IDs cannot collide.
CREATE SEQUENCE noctis_community_runtime_id AS BIGINT START WITH 1 NO CYCLE;

-- The existing xp_events table contains per-user awards. Boost windows have
-- separate lifetime, scope and privacy semantics and retain the source ID.
CREATE TABLE noctis_xp_boost_windows (
    guild_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    name TEXT NOT NULL,
    scope TEXT NOT NULL CHECK (scope IN ('text', 'voice', 'both')),
    multiplier_pct INTEGER NOT NULL CHECK (multiplier_pct BETWEEN 100 AND 2000),
    starts_at TIMESTAMPTZ NOT NULL,
    ends_at TIMESTAMPTZ NOT NULL,
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    PRIMARY KEY (guild_id, legacy_id),
    CHECK (starts_at < ends_at)
);
CREATE INDEX noctis_xp_boost_windows_active_idx
    ON noctis_xp_boost_windows (guild_id, starts_at, ends_at) WHERE enabled;

CREATE TABLE arpg_monitor_source_cursors (
    guild_id TEXT NOT NULL,
    monitor_id BIGINT NOT NULL,
    source_id BIGINT NOT NULL,
    initialized_at TIMESTAMPTZ NOT NULL,
    watermark_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (guild_id, monitor_id, source_id)
);

CREATE TABLE arpg_monitor_seen_items (
    guild_id TEXT NOT NULL,
    monitor_id BIGINT NOT NULL,
    item_key BYTEA NOT NULL CHECK (octet_length(item_key) = 32),
    first_seen_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, monitor_id, item_key)
);

-- Correct the floating cube-root estimate at integer boundaries.
CREATE FUNCTION noctis_xp_level(xp BIGINT) RETURNS INTEGER
LANGUAGE SQL IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT CASE WHEN level::NUMERIC * level * level > xp THEN level - 1 ELSE level END
    FROM (SELECT floor(cbrt(GREATEST(xp, 0)::DOUBLE PRECISION) + 0.000001)::INTEGER AS level) AS estimate
$$;
