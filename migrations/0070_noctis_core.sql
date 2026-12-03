CREATE TABLE guilds (
    guild_id TEXT NOT NULL,
    name TEXT NOT NULL,
    command_prefix TEXT NOT NULL DEFAULT '!',
    locale TEXT NOT NULL DEFAULT 'en',
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id)
);

CREATE TABLE discord_users (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    username TEXT NOT NULL,
    display_name TEXT,
    avatar TEXT,
    bot BOOLEAN NOT NULL DEFAULT FALSE,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, user_id)
);

CREATE TABLE guild_roster_members (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    nickname TEXT,
    joined_at TIMESTAMPTZ,
    role_ids TEXT[] NOT NULL DEFAULT ARRAY[]::TEXT[],
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, user_id)
);
CREATE INDEX guild_roster_members_1_idx ON guild_roster_members (guild_id, updated_at DESC, user_id);

CREATE TABLE guild_roster_roles (
    guild_id TEXT NOT NULL,
    role_id TEXT NOT NULL,
    name TEXT NOT NULL,
    position INTEGER NOT NULL,
    permissions NUMERIC(20, 0) NOT NULL CHECK (permissions >= 0),
    managed BOOLEAN NOT NULL DEFAULT FALSE,
    color INTEGER NOT NULL DEFAULT 0,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, role_id)
);
CREATE INDEX guild_roster_roles_1_idx ON guild_roster_roles (guild_id, position DESC, role_id);

CREATE TABLE guild_roster_sync (
    guild_id TEXT NOT NULL,
    last_member_sync_at TIMESTAMPTZ,
    last_role_sync_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id)
);

CREATE TABLE noctis_pending_jobs (
    legacy_id BIGINT NOT NULL,
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    job_kind TEXT NOT NULL CHECK (job_kind = 'reminder'),
    run_at TIMESTAMPTZ NOT NULL,
    payload JSONB NOT NULL CHECK (jsonb_typeof(payload) = 'object'),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    PRIMARY KEY (legacy_id),
    CHECK (legacy_id >= 0)
);
CREATE INDEX noctis_pending_jobs_1_idx ON noctis_pending_jobs (guild_id, run_at, legacy_id);
CREATE INDEX noctis_pending_jobs_2_idx ON noctis_pending_jobs (guild_id, user_id);

CREATE TABLE noctis_etl_runs (
    id UUID NOT NULL,
    dataset TEXT NOT NULL,
    verified_rows BIGINT NOT NULL CHECK (verified_rows >= 0),
    completed_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (id, dataset)
);
CREATE INDEX noctis_etl_runs_1_idx ON noctis_etl_runs (completed_at, id);
