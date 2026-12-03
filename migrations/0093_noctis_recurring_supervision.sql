-- Preserve the staged evidence and existing runtime deadlines on upgrade.
ALTER TABLE public.noctis_recurring_runtime
    ADD COLUMN failed_attempts BIGINT CHECK (failed_attempts >= 0),
    ADD COLUMN retry_at TIMESTAMPTZ,
    ADD COLUMN paused BOOLEAN NOT NULL DEFAULT FALSE;
