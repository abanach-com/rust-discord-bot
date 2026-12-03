-- Preserve nullable legacy metadata and widen the import contract without
-- changing the checksums of the existing SQLx migrations.
ALTER TABLE guilds
    ALTER COLUMN name DROP NOT NULL,
    ALTER COLUMN command_prefix DROP NOT NULL,
    ALTER COLUMN command_prefix DROP DEFAULT,
    ALTER COLUMN locale SET DEFAULT 'en-US',
    ADD COLUMN premium_tier SMALLINT CHECK (premium_tier BETWEEN 0 AND 255),
    ADD COLUMN created_at TIMESTAMPTZ;

ALTER TABLE member_xp_details
    ADD COLUMN last_xp_at TIMESTAMPTZ;

-- Noctis's daily snapshots contain cumulative counters but no historical level.
ALTER TABLE member_xp_snapshots
    ALTER COLUMN level DROP NOT NULL,
    ALTER COLUMN level DROP DEFAULT;

ALTER TABLE webhook_registry
    ADD COLUMN name TEXT,
    ADD COLUMN created_by_user_id TEXT,
    ADD COLUMN created_at TIMESTAMPTZ;

CREATE UNIQUE INDEX webhook_registry_webhook_id_idx ON webhook_registry (webhook_id);
CREATE INDEX webhook_registry_creator_idx
    ON webhook_registry (guild_id, created_by_user_id)
    WHERE created_by_user_id IS NOT NULL;
