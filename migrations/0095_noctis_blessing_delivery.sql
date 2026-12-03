-- A pending Discord operation survives both the scheduling and HTTP sessions.
-- Keep it even if the recipient exercises erasure while delivery is unresolved.
CREATE TABLE noctis_blessing_pending_delivery (
    singleton BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (singleton),
    guild_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    scheduled_for TIMESTAMPTZ NOT NULL,
    civil_day DATE NOT NULL,
    next_run_at TIMESTAMPTZ NOT NULL,
    sent_at TIMESTAMPTZ,
    catalog_id NUMERIC(20, 0) NOT NULL,
    recipient_id TEXT,
    receipt_key UUID NOT NULL UNIQUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
