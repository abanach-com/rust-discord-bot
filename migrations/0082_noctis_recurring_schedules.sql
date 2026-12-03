CREATE TABLE noctis_recurring_schedules (
    legacy_id NUMERIC(20, 0) PRIMARY KEY,
    job_kind TEXT NOT NULL UNIQUE CHECK (job_kind IN (
        'daily_blessing', 'data_retention', 'member_xp_snapshot', 'poe2_builds_sync',
        'poe2_economy_sync', 'poe2_meta_sync', 'poe2_stats_sync', 'tempvoice_cleanup',
        'voice_affinity_tick', 'voice_xp_tick'
    )),
    initial_run_at TIMESTAMPTZ NOT NULL,
    attempt_count BIGINT NOT NULL CHECK (attempt_count >= 0),
    max_attempts BIGINT NOT NULL CHECK (max_attempts > 0),
    guild_id TEXT,
    interval_seconds INTEGER,
    age_seconds INTEGER,
    batch_size INTEGER,
    gateway_events_days INTEGER,
    message_cache_days INTEGER,
    modmail_days INTEGER,
    automod_events_days INTEGER,
    voice_state_days INTEGER,
    error_history_days INTEGER,
    archived_messages_days INTEGER,
    voice_affinity_days INTEGER,
    archived_attachments_days INTEGER,
    scheduled_tasks_days INTEGER,
    CHECK (job_kind = 'tempvoice_cleanup' OR (guild_id IS NULL AND age_seconds IS NULL)),
    CHECK (job_kind IN ('data_retention', 'tempvoice_cleanup') OR
        (interval_seconds IS NULL AND batch_size IS NULL)),
    CHECK (job_kind = 'data_retention' OR
        (gateway_events_days IS NULL AND message_cache_days IS NULL AND modmail_days IS NULL
         AND automod_events_days IS NULL AND voice_state_days IS NULL AND error_history_days IS NULL
         AND archived_messages_days IS NULL AND voice_affinity_days IS NULL
         AND archived_attachments_days IS NULL AND scheduled_tasks_days IS NULL)),
    CHECK (attempt_count < max_attempts)
);

-- Runtime scheduling is separate from replayable source evidence. Only a
-- cutover operator may populate this table after stopping the Noctis scheduler.
CREATE TABLE noctis_recurring_runtime (
    job_kind TEXT PRIMARY KEY REFERENCES noctis_recurring_schedules (job_kind),
    next_run_at TIMESTAMPTZ NOT NULL,
    completed_runs BIGINT NOT NULL DEFAULT 0 CHECK (completed_runs >= 0)
);
