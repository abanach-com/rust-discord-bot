-- Monitor table contract from migration 0090 for the standalone ETL fixture.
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
