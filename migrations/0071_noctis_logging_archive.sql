CREATE TABLE logging_settings (
    guild_id TEXT NOT NULL,
    config JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id)
);

CREATE TABLE logging_channel_state (
    guild_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    state JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, channel_id)
);

CREATE TABLE logging_guild_state (
    guild_id TEXT NOT NULL,
    state JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id)
);

CREATE TABLE logging_member_state (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    state JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, user_id)
);
CREATE INDEX logging_member_state_1_idx ON logging_member_state (updated_at);

CREATE TABLE logging_role_state (
    guild_id TEXT NOT NULL,
    role_id TEXT NOT NULL,
    state JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, role_id)
);

CREATE TABLE audit_log_cursor (
    guild_id TEXT NOT NULL,
    entry_id TEXT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id)
);

CREATE TABLE archived_messages (
    guild_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    author_user_id TEXT NOT NULL,
    content TEXT,
    created_at TIMESTAMPTZ NOT NULL,
    edited_at TIMESTAMPTZ,
    deleted_at TIMESTAMPTZ,
    expires_at TIMESTAMPTZ,
    PRIMARY KEY (guild_id, message_id)
);
CREATE INDEX archived_messages_1_idx ON archived_messages (guild_id, channel_id, created_at DESC, message_id);
CREATE INDEX archived_messages_2_idx ON archived_messages (guild_id, author_user_id);
CREATE INDEX archived_messages_3_idx ON archived_messages (expires_at) WHERE expires_at IS NOT NULL;

CREATE TABLE archived_attachments (
    guild_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    attachment_id TEXT NOT NULL,
    author_user_id TEXT NOT NULL,
    filename TEXT NOT NULL,
    content_type TEXT,
    byte_size BIGINT NOT NULL CHECK (byte_size >= 0),
    media_key TEXT,
    expires_at TIMESTAMPTZ,
    PRIMARY KEY (guild_id, attachment_id),
    FOREIGN KEY (guild_id, message_id) REFERENCES archived_messages (guild_id, message_id) ON DELETE CASCADE
);
CREATE INDEX archived_attachments_1_idx ON archived_attachments (guild_id, message_id);
CREATE INDEX archived_attachments_2_idx ON archived_attachments (guild_id, author_user_id);
CREATE INDEX archived_attachments_3_idx ON archived_attachments (expires_at) WHERE expires_at IS NOT NULL;

CREATE TABLE message_backfill_status (
    guild_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    last_message_id TEXT,
    completed_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, channel_id)
);

CREATE TABLE privacy_erasure_log (
    request_id UUID NOT NULL,
    completed_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    erased_count BIGINT NOT NULL CHECK (erased_count >= 0),
    PRIMARY KEY (request_id)
);
CREATE INDEX privacy_erasure_log_1_idx ON privacy_erasure_log (completed_at, request_id);
