CREATE TABLE member_xp_details (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    text_xp BIGINT NOT NULL DEFAULT 0 CHECK (text_xp >= 0),
    voice_xp BIGINT NOT NULL DEFAULT 0 CHECK (voice_xp >= 0),
    level INTEGER NOT NULL DEFAULT 0 CHECK (level >= 0),
    message_count BIGINT NOT NULL DEFAULT 0 CHECK (message_count >= 0),
    voice_seconds BIGINT NOT NULL DEFAULT 0 CHECK (voice_seconds >= 0),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, user_id)
);

CREATE TABLE member_xp_snapshots (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    snapshot_date DATE NOT NULL,
    text_xp BIGINT NOT NULL DEFAULT 0 CHECK (text_xp >= 0),
    voice_xp BIGINT NOT NULL DEFAULT 0 CHECK (voice_xp >= 0),
    level INTEGER NOT NULL DEFAULT 0 CHECK (level >= 0),
    message_count BIGINT NOT NULL DEFAULT 0 CHECK (message_count >= 0),
    voice_seconds BIGINT NOT NULL DEFAULT 0 CHECK (voice_seconds >= 0),
    PRIMARY KEY (guild_id, snapshot_date, user_id)
);
CREATE INDEX member_xp_snapshots_1_idx ON member_xp_snapshots (guild_id, user_id, snapshot_date DESC);
CREATE INDEX member_xp_snapshots_2_idx ON member_xp_snapshots (snapshot_date);

CREATE TABLE level_rewards (
    guild_id TEXT NOT NULL,
    level INTEGER NOT NULL CHECK (level >= 0),
    role_id TEXT NOT NULL,
    PRIMARY KEY (guild_id, level, role_id)
);

CREATE TABLE xp_events (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('text', 'voice', 'adjustment')),
    amount BIGINT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, legacy_id)
);
CREATE INDEX xp_events_1_idx ON xp_events (guild_id, user_id, created_at DESC, legacy_id);
CREATE INDEX xp_events_2_idx ON xp_events (created_at, legacy_id);

CREATE TABLE economy_bank_balances (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    balance BIGINT NOT NULL DEFAULT 0 CHECK (balance >= 0),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, user_id)
);

CREATE TABLE economy_ledger (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    counterparty_user_id TEXT,
    wallet_delta BIGINT NOT NULL,
    bank_delta BIGINT NOT NULL,
    kind TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, legacy_id)
);
CREATE INDEX economy_ledger_1_idx ON economy_ledger (guild_id, user_id, created_at DESC, legacy_id);
CREATE INDEX economy_ledger_2_idx ON economy_ledger (guild_id, counterparty_user_id);
CREATE INDEX economy_ledger_3_idx ON economy_ledger (created_at, legacy_id);

CREATE TABLE reputation_events (
    guild_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    giver_user_id TEXT NOT NULL,
    recipient_user_id TEXT NOT NULL,
    amount BIGINT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, legacy_id)
);
CREATE INDEX reputation_events_1_idx ON reputation_events (guild_id, giver_user_id);
CREATE INDEX reputation_events_2_idx ON reputation_events (guild_id, recipient_user_id, created_at DESC, legacy_id);
CREATE INDEX reputation_events_3_idx ON reputation_events (created_at, legacy_id);

CREATE TABLE daily_blessing_config (
    guild_id TEXT NOT NULL,
    channel_id TEXT,
    local_time TIME NOT NULL,
    timezone TEXT NOT NULL,
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    settings JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id)
);

CREATE TABLE daily_blessing_messages (
    guild_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    body TEXT NOT NULL,
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, legacy_id)
);

CREATE TABLE daily_blessing_recipients (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    message_id BIGINT NOT NULL,
    delivered_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (guild_id, user_id, delivered_at),
    FOREIGN KEY (guild_id, message_id) REFERENCES daily_blessing_messages (guild_id, legacy_id) ON DELETE CASCADE
);
CREATE INDEX daily_blessing_recipients_1_idx ON daily_blessing_recipients (guild_id, message_id);
CREATE INDEX daily_blessing_recipients_2_idx ON daily_blessing_recipients (delivered_at);

CREATE TABLE carry_lfg_requests (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    channel_id TEXT NOT NULL,
    message_id TEXT,
    game TEXT NOT NULL,
    description TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('open', 'closed', 'expired')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    expires_at TIMESTAMPTZ,
    PRIMARY KEY (guild_id, legacy_id)
);
CREATE INDEX carry_lfg_requests_1_idx ON carry_lfg_requests (guild_id, user_id);
CREATE INDEX carry_lfg_requests_2_idx ON carry_lfg_requests (guild_id, status, created_at DESC, legacy_id);
CREATE INDEX carry_lfg_requests_3_idx ON carry_lfg_requests (expires_at) WHERE expires_at IS NOT NULL;

CREATE TABLE carry_lfg_claims (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    request_id BIGINT NOT NULL,
    claimed_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, request_id, user_id),
    FOREIGN KEY (guild_id, request_id) REFERENCES carry_lfg_requests (guild_id, legacy_id) ON DELETE CASCADE
);
CREATE INDEX carry_lfg_claims_1_idx ON carry_lfg_claims (guild_id, user_id);

CREATE TABLE community_games (
    guild_id TEXT NOT NULL,
    game_key TEXT NOT NULL,
    name TEXT NOT NULL,
    config JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, game_key)
);

CREATE TABLE community_member_profiles (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    profile JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, user_id)
);

CREATE TABLE community_game_members (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    game_key TEXT NOT NULL,
    joined_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, game_key, user_id),
    FOREIGN KEY (guild_id, game_key) REFERENCES community_games (guild_id, game_key) ON DELETE CASCADE
);
CREATE INDEX community_game_members_1_idx ON community_game_members (guild_id, user_id);

CREATE TABLE community_applications (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    game_key TEXT NOT NULL,
    reviewer_user_id TEXT,
    status TEXT NOT NULL,
    answers JSONB NOT NULL DEFAULT '{}'::JSONB,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    reviewed_at TIMESTAMPTZ,
    PRIMARY KEY (guild_id, legacy_id),
    FOREIGN KEY (guild_id, game_key) REFERENCES community_games (guild_id, game_key) ON DELETE CASCADE
);
CREATE INDEX community_applications_1_idx ON community_applications (guild_id, user_id);
CREATE INDEX community_applications_2_idx ON community_applications (guild_id, reviewer_user_id);
CREATE INDEX community_applications_3_idx ON community_applications (guild_id, status, created_at DESC, legacy_id);
CREATE INDEX community_applications_4_idx ON community_applications (guild_id, game_key);

CREATE TABLE community_events (
    guild_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    game_key TEXT NOT NULL,
    organizer_user_id TEXT,
    title TEXT NOT NULL,
    details JSONB NOT NULL DEFAULT '{}'::JSONB,
    starts_at TIMESTAMPTZ NOT NULL,
    ends_at TIMESTAMPTZ,
    PRIMARY KEY (guild_id, legacy_id),
    FOREIGN KEY (guild_id, game_key) REFERENCES community_games (guild_id, game_key) ON DELETE CASCADE,
    CHECK (ends_at IS NULL OR ends_at >= starts_at)
);
CREATE INDEX community_events_1_idx ON community_events (guild_id, starts_at, legacy_id);
CREATE INDEX community_events_2_idx ON community_events (guild_id, organizer_user_id);
CREATE INDEX community_events_3_idx ON community_events (guild_id, game_key);

CREATE TABLE community_event_signups (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    event_id BIGINT NOT NULL,
    signup_status TEXT NOT NULL,
    signed_up_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, event_id, user_id),
    FOREIGN KEY (guild_id, event_id) REFERENCES community_events (guild_id, legacy_id) ON DELETE CASCADE
);
CREATE INDEX community_event_signups_1_idx ON community_event_signups (guild_id, user_id);

CREATE TABLE community_squads (
    guild_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    game_key TEXT NOT NULL,
    name TEXT NOT NULL,
    leader_user_id TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, legacy_id),
    FOREIGN KEY (guild_id, game_key) REFERENCES community_games (guild_id, game_key) ON DELETE CASCADE
);
CREATE INDEX community_squads_1_idx ON community_squads (guild_id, leader_user_id);
CREATE INDEX community_squads_2_idx ON community_squads (guild_id, game_key);

CREATE TABLE community_squad_members (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    squad_id BIGINT NOT NULL,
    joined_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, squad_id, user_id),
    FOREIGN KEY (guild_id, squad_id) REFERENCES community_squads (guild_id, legacy_id) ON DELETE CASCADE
);
CREATE INDEX community_squad_members_1_idx ON community_squad_members (guild_id, user_id);

CREATE TABLE community_staff_shifts (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    starts_at TIMESTAMPTZ NOT NULL,
    ends_at TIMESTAMPTZ,
    PRIMARY KEY (guild_id, legacy_id),
    CHECK (ends_at IS NULL OR ends_at >= starts_at)
);
CREATE INDEX community_staff_shifts_1_idx ON community_staff_shifts (guild_id, user_id, starts_at DESC, legacy_id);
CREATE INDEX community_staff_shifts_2_idx ON community_staff_shifts (starts_at, legacy_id);

CREATE TABLE custom_commands (
    guild_id TEXT NOT NULL,
    name TEXT NOT NULL,
    created_by_user_id TEXT,
    definition JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, name)
);
CREATE INDEX custom_commands_1_idx ON custom_commands (guild_id, created_by_user_id);

CREATE TABLE welcome_recruitment_messages (
    guild_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    config JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, message_id)
);
CREATE INDEX welcome_recruitment_messages_1_idx ON welcome_recruitment_messages (guild_id, channel_id);

CREATE TABLE webhook_registry (
    guild_id TEXT NOT NULL,
    webhook_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    token TEXT NOT NULL CHECK (token ~ '^enc:v1:[^:]+:[0-9a-f]{24}:[0-9a-f]{32,}$'),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, webhook_id)
);
CREATE INDEX webhook_registry_1_idx ON webhook_registry (guild_id, channel_id);
