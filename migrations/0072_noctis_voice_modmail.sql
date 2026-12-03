CREATE TABLE temp_voice_creators (
    guild_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    category_id TEXT,
    config JSONB NOT NULL DEFAULT '{}'::JSONB,
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, channel_id)
);

CREATE TABLE temp_voice_channels (
    guild_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    creator_channel_id TEXT NOT NULL,
    owner_user_id TEXT NOT NULL,
    name TEXT NOT NULL,
    status TEXT,
    settings JSONB NOT NULL DEFAULT '{}'::JSONB,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    expires_at TIMESTAMPTZ,
    PRIMARY KEY (guild_id, channel_id),
    FOREIGN KEY (guild_id, creator_channel_id) REFERENCES temp_voice_creators (guild_id, channel_id) ON DELETE CASCADE
);
CREATE INDEX temp_voice_channels_1_idx ON temp_voice_channels (guild_id, owner_user_id);
CREATE INDEX temp_voice_channels_2_idx ON temp_voice_channels (guild_id, creator_channel_id);
CREATE INDEX temp_voice_channels_3_idx ON temp_voice_channels (expires_at) WHERE expires_at IS NOT NULL;

CREATE TABLE temp_voice_user_profiles (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    name TEXT,
    status TEXT,
    preferences JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, user_id)
);

CREATE TABLE temp_voice_interface_messages (
    guild_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, message_id)
);
CREATE INDEX temp_voice_interface_messages_1_idx ON temp_voice_interface_messages (guild_id, channel_id);

CREATE TABLE temp_voice_permissions (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    permissions JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, channel_id, user_id),
    FOREIGN KEY (guild_id, channel_id) REFERENCES temp_voice_channels (guild_id, channel_id) ON DELETE CASCADE
);
CREATE INDEX temp_voice_permissions_1_idx ON temp_voice_permissions (guild_id, user_id);

CREATE TABLE temp_voice_staff_roles (
    guild_id TEXT NOT NULL,
    role_id TEXT NOT NULL,
    PRIMARY KEY (guild_id, role_id)
);

CREATE TABLE temp_voice_action_policies (
    guild_id TEXT NOT NULL,
    action TEXT NOT NULL,
    policy JSONB NOT NULL DEFAULT '{}'::JSONB,
    PRIMARY KEY (guild_id, action)
);

CREATE TABLE temp_voice_action_overrides (
    guild_id TEXT NOT NULL,
    action TEXT NOT NULL,
    subject_kind TEXT NOT NULL CHECK (subject_kind IN ('role', 'user')),
    subject_id TEXT NOT NULL,
    policy JSONB NOT NULL DEFAULT '{}'::JSONB,
    PRIMARY KEY (guild_id, action, subject_kind, subject_id),
    FOREIGN KEY (guild_id, action) REFERENCES temp_voice_action_policies (guild_id, action) ON DELETE CASCADE
);
CREATE INDEX temp_voice_action_overrides_1_idx ON temp_voice_action_overrides (guild_id, subject_id) WHERE subject_kind = 'user';

CREATE TABLE temp_voice_text_chats (
    guild_id TEXT NOT NULL,
    voice_channel_id TEXT NOT NULL,
    text_channel_id TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, voice_channel_id),
    FOREIGN KEY (guild_id, voice_channel_id) REFERENCES temp_voice_channels (guild_id, channel_id) ON DELETE CASCADE,
    UNIQUE (guild_id, text_channel_id)
);

CREATE TABLE temp_voice_events (
    guild_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    channel_id TEXT NOT NULL,
    actor_user_id TEXT,
    target_user_id TEXT,
    event_kind TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, legacy_id)
);
CREATE INDEX temp_voice_events_1_idx ON temp_voice_events (guild_id, actor_user_id);
CREATE INDEX temp_voice_events_2_idx ON temp_voice_events (guild_id, target_user_id);
CREATE INDEX temp_voice_events_3_idx ON temp_voice_events (created_at, legacy_id);

CREATE TABLE temp_voice_acl_reconciliation (
    guild_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    next_attempt_at TIMESTAMPTZ NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    PRIMARY KEY (guild_id, channel_id),
    FOREIGN KEY (guild_id, channel_id) REFERENCES temp_voice_channels (guild_id, channel_id) ON DELETE CASCADE
);
CREATE INDEX temp_voice_acl_reconciliation_1_idx ON temp_voice_acl_reconciliation (next_attempt_at, guild_id, channel_id);

CREATE TABLE voice_state_cache (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    joined_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, user_id)
);
CREATE INDEX voice_state_cache_1_idx ON voice_state_cache (guild_id, channel_id);
CREATE INDEX voice_state_cache_2_idx ON voice_state_cache (updated_at);

CREATE TABLE voice_affinity (
    guild_id TEXT NOT NULL,
    first_user_id TEXT NOT NULL,
    second_user_id TEXT NOT NULL,
    shared_seconds BIGINT NOT NULL DEFAULT 0 CHECK (shared_seconds >= 0),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, first_user_id, second_user_id),
    CHECK (first_user_id COLLATE "C" < second_user_id COLLATE "C")
);
CREATE INDEX voice_affinity_1_idx ON voice_affinity (guild_id, second_user_id);
CREATE INDEX voice_affinity_2_idx ON voice_affinity (updated_at);

CREATE TABLE modmail_settings (
    guild_id TEXT NOT NULL,
    config JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id)
);

CREATE TABLE modmail_threads (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    channel_id TEXT,
    status TEXT NOT NULL CHECK (status IN ('open', 'closed')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    closed_at TIMESTAMPTZ,
    PRIMARY KEY (guild_id, legacy_id)
);
CREATE INDEX modmail_threads_1_idx ON modmail_threads (guild_id, user_id);
CREATE INDEX modmail_threads_2_idx ON modmail_threads (guild_id, status, created_at DESC, legacy_id);
CREATE INDEX modmail_threads_3_idx ON modmail_threads (closed_at) WHERE closed_at IS NOT NULL;

CREATE TABLE modmail_messages (
    guild_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    thread_id BIGINT NOT NULL,
    author_user_id TEXT NOT NULL,
    body TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, legacy_id),
    FOREIGN KEY (guild_id, thread_id) REFERENCES modmail_threads (guild_id, legacy_id) ON DELETE CASCADE
);
CREATE INDEX modmail_messages_1_idx ON modmail_messages (guild_id, thread_id, created_at, legacy_id);
CREATE INDEX modmail_messages_2_idx ON modmail_messages (guild_id, author_user_id);
