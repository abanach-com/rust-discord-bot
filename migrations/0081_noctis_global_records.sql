CREATE TABLE noctis_global_users (
    user_id TEXT PRIMARY KEY,
    username VARCHAR(128),
    global_name VARCHAR(128),
    avatar_hash VARCHAR(64),
    bot BOOLEAN NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE noctis_global_blessing_messages (
    legacy_id NUMERIC(20, 0) PRIMARY KEY,
    body VARCHAR(512) NOT NULL,
    enabled BOOLEAN NOT NULL,
    times_sent BIGINT NOT NULL CHECK (times_sent >= 0),
    last_sent_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX noctis_global_blessing_rotation_idx
    ON noctis_global_blessing_messages (last_sent_at NULLS FIRST, legacy_id) WHERE enabled;

CREATE TABLE noctis_global_blessing_recipients (
    user_id TEXT PRIMARY KEY,
    times_blessed BIGINT NOT NULL CHECK (times_blessed >= 0),
    last_blessed_at TIMESTAMPTZ
);

CREATE TABLE noctis_global_pob_builds (
    legacy_id NUMERIC(20, 0) PRIMARY KEY,
    user_id TEXT NOT NULL,
    title VARCHAR(255) NOT NULL,
    build_code TEXT NOT NULL,
    notes VARCHAR(500) NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL,
    visibility TEXT NOT NULL CHECK (visibility IN ('private', 'public')),
    game TEXT NOT NULL CHECK (game IN ('poe1', 'poe2')),
    share_token TEXT NOT NULL CHECK (share_token LIKE 'enc:v1:%'),
    share_fingerprint TEXT NOT NULL UNIQUE CHECK (share_fingerprint ~ '^[0-9a-f]{64}$'),
    current_version_id NUMERIC(20, 0),
    version_count BIGINT NOT NULL CHECK (version_count >= 0),
    version_quota BIGINT NOT NULL CHECK (version_quota >= 0),
    -- The source deliberately permits lineage to outlive a removed parent build.
    parent_build_id NUMERIC(20, 0),
    parent_version_id NUMERIC(20, 0),
    forked_from_user_id TEXT,
    fork_count BIGINT NOT NULL CHECK (fork_count >= 0)
);
CREATE INDEX noctis_global_pob_owner_idx ON noctis_global_pob_builds (user_id, updated_at DESC);
CREATE INDEX noctis_global_pob_fork_subject_idx
    ON noctis_global_pob_builds (forked_from_user_id) WHERE forked_from_user_id IS NOT NULL;

CREATE TABLE noctis_global_pob_versions (
    legacy_id NUMERIC(20, 0) PRIMARY KEY,
    build_id NUMERIC(20, 0) NOT NULL REFERENCES noctis_global_pob_builds (legacy_id) ON DELETE CASCADE,
    version_no BIGINT NOT NULL CHECK (version_no > 0),
    build_code TEXT NOT NULL,
    -- Noctis stores the original summary outline, or an empty string when no XML was provided.
    summary_json TEXT NOT NULL,
    author_id TEXT,
    source TEXT NOT NULL CHECK (source IN ('owner', 'merge', 'fork', 'import')),
    source_proposal_id NUMERIC(20, 0),
    note VARCHAR(500) NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    UNIQUE (build_id, version_no),
    UNIQUE (build_id, legacy_id)
);
CREATE INDEX noctis_global_pob_version_author_idx
    ON noctis_global_pob_versions (author_id) WHERE author_id IS NOT NULL;
ALTER TABLE noctis_global_pob_builds ADD CONSTRAINT noctis_global_pob_current_version_fk
    FOREIGN KEY (legacy_id, current_version_id)
    REFERENCES noctis_global_pob_versions (build_id, legacy_id) DEFERRABLE INITIALLY DEFERRED;

CREATE TABLE noctis_global_pob_storage (
    user_id TEXT PRIMARY KEY,
    build_count BIGINT NOT NULL CHECK (build_count >= 0),
    head_bytes NUMERIC(20, 0) NOT NULL CHECK (head_bytes >= 0),
    history_bytes NUMERIC(20, 0) NOT NULL CHECK (history_bytes >= 0),
    file_count BIGINT NOT NULL CHECK (file_count >= 0),
    file_bytes NUMERIC(20, 0) NOT NULL CHECK (file_bytes >= 0),
    proposal_count BIGINT NOT NULL CHECK (proposal_count >= 0),
    proposal_bytes NUMERIC(20, 0) NOT NULL CHECK (proposal_bytes >= 0),
    comment_count BIGINT NOT NULL CHECK (comment_count >= 0),
    comment_bytes NUMERIC(20, 0) NOT NULL CHECK (comment_bytes >= 0),
    quota_bytes NUMERIC(20, 0) NOT NULL CHECK (quota_bytes >= 0),
    build_quota BIGINT NOT NULL CHECK (build_quota >= 0),
    file_quota BIGINT NOT NULL CHECK (file_quota >= 0),
    proposal_quota BIGINT NOT NULL CHECK (proposal_quota >= 0),
    comment_quota BIGINT NOT NULL CHECK (comment_quota >= 0),
    updated_at TIMESTAMPTZ NOT NULL
);

-- The first authenticated erasure closes the legacy import window. The ETL
-- takes the same transaction lock before checking the seal.
CREATE TABLE noctis_etl_seal (
    sealed BOOLEAN PRIMARY KEY CHECK (sealed)
);
