-- Leave unavailable authorization facts unknown. These roster tables record
-- the source state; a consumer making permission decisions must query Discord.
ALTER TABLE guild_roster_roles ALTER COLUMN permissions DROP NOT NULL,
    ALTER COLUMN managed DROP NOT NULL;
ALTER TABLE guild_roster_members ADD COLUMN last_seen_at TIMESTAMPTZ,
    ADD COLUMN left_at TIMESTAMPTZ, ALTER COLUMN updated_at DROP NOT NULL;
CREATE TABLE guild_roster_member_roles (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    role_id TEXT NOT NULL,
    PRIMARY KEY (guild_id, user_id, role_id),
    FOREIGN KEY (guild_id, user_id) REFERENCES guild_roster_members (guild_id, user_id) ON DELETE CASCADE,
    FOREIGN KEY (guild_id, role_id) REFERENCES guild_roster_roles (guild_id, role_id) ON DELETE CASCADE
);
CREATE INDEX guild_roster_member_roles_by_role_idx ON guild_roster_member_roles (guild_id, role_id);
ALTER TABLE guild_roster_sync ADD COLUMN legacy_status TEXT,
    ADD COLUMN legacy_last_synced_at TIMESTAMPTZ, ADD COLUMN legacy_member_count BIGINT,
    ADD COLUMN legacy_last_error TEXT;

ALTER TABLE carry_lfg_requests ALTER COLUMN channel_id DROP NOT NULL,
    ALTER COLUMN game DROP NOT NULL, ALTER COLUMN description DROP NOT NULL,
    ADD COLUMN activity TEXT, ADD COLUMN closed_at TIMESTAMPTZ;

ALTER TABLE member_progress ADD COLUMN noctis_reputation_updated_at TIMESTAMPTZ;
ALTER TABLE reputation_events ALTER COLUMN amount DROP NOT NULL, ADD COLUMN reason TEXT;

ALTER TABLE temp_voice_creators ADD COLUMN legacy_id BIGINT UNIQUE,
    ADD COLUMN interface_channel_id TEXT, ADD COLUMN ownerless BOOLEAN,
    ADD COLUMN delete_delay_seconds BIGINT, ALTER COLUMN updated_at DROP NOT NULL;
ALTER TABLE temp_voice_channels ADD COLUMN user_limit BIGINT, ADD COLUMN privacy_mode TEXT,
    ADD COLUMN last_empty_at TIMESTAMPTZ, ADD COLUMN waiting_room BOOLEAN,
    ADD CHECK (privacy_mode IN ('public', 'locked', 'hidden'));
ALTER TABLE temp_voice_user_profiles ADD COLUMN legacy_creator_channel_id TEXT,
    ADD FOREIGN KEY (guild_id, legacy_creator_channel_id)
        REFERENCES temp_voice_creators (guild_id, channel_id) ON DELETE CASCADE;
ALTER TABLE temp_voice_interface_messages ADD COLUMN posted_by_user_id TEXT,
    ADD COLUMN updated_at TIMESTAMPTZ;
CREATE INDEX temp_voice_interface_messages_poster_idx
    ON temp_voice_interface_messages (guild_id, posted_by_user_id) WHERE posted_by_user_id IS NOT NULL;

ALTER TABLE arpg_steam_league_memory ADD COLUMN legacy_season_id BIGINT UNIQUE
    REFERENCES arpg_seasons (legacy_id) ON DELETE CASCADE,
    ADD COLUMN player_count BIGINT CHECK (player_count >= 0),
    ADD COLUMN measurement_kind TEXT, ADD COLUMN source TEXT, ADD COLUMN source_url TEXT,
    ADD COLUMN note TEXT, ADD COLUMN created_at TIMESTAMPTZ, ADD COLUMN updated_at TIMESTAMPTZ;

ALTER TABLE arpg_steam_discord_monitors ADD COLUMN display_name TEXT,
    ADD COLUMN last_channel_name TEXT, ADD COLUMN last_panel_at TIMESTAMPTZ,
    ADD COLUMN last_success_at TIMESTAMPTZ, ADD COLUMN last_error_at TIMESTAMPTZ,
    ADD COLUMN consecutive_failures INTEGER, ADD COLUMN last_error TEXT,
    ADD COLUMN created_at TIMESTAMPTZ, ADD COLUMN updated_at TIMESTAMPTZ;

-- A source observation is keyed by its provider, granularity and start time.
-- Legacy decimal averages retain scale; a sampled count is unavailable.
ALTER TABLE arpg_steam_player_aggregates DROP CONSTRAINT arpg_steam_player_aggregates_pkey,
    ALTER COLUMN sample_count DROP NOT NULL, ALTER COLUMN average_players DROP NOT NULL,
    ADD COLUMN source TEXT NOT NULL DEFAULT 'runtime',
    ADD COLUMN granularity TEXT NOT NULL DEFAULT 'sample',
    ADD COLUMN period_end TIMESTAMPTZ, ADD COLUMN decimal_average NUMERIC(14, 2),
    ADD COLUMN source_url TEXT, ADD COLUMN retrieved_at TIMESTAMPTZ,
    ADD COLUMN source_snapshot_sha256 TEXT, ADD COLUMN dataset_sha256 TEXT,
    ADD COLUMN created_at TIMESTAMPTZ,
    ADD PRIMARY KEY (game_key, source, granularity, bucket_at),
    ADD CHECK (period_end IS NULL OR period_end >= bucket_at);

ALTER TABLE arpg_steam_player_records ALTER COLUMN recorded_at DROP NOT NULL,
    ADD COLUMN source TEXT, ADD COLUMN source_url TEXT, ADD COLUMN retrieved_at TIMESTAMPTZ,
    ADD COLUMN source_snapshot_sha256 TEXT, ADD COLUMN note TEXT,
    ADD COLUMN created_at TIMESTAMPTZ, ADD COLUMN updated_at TIMESTAMPTZ;

ALTER TABLE poe2_mods ADD COLUMN category TEXT, ADD COLUMN token TEXT, ADD COLUMN mod_text TEXT,
    ADD COLUMN mod_name TEXT, ADD COLUMN sort_order INTEGER, ADD COLUMN enabled BOOLEAN,
    ADD COLUMN updated_at TIMESTAMPTZ;
ALTER TABLE poe2_omens ADD COLUMN effect TEXT, ADD COLUMN affected_currency TEXT,
    ADD COLUMN enabled BOOLEAN, ADD COLUMN updated_at TIMESTAMPTZ;
ALTER TABLE poe2_trade_stats ADD COLUMN stat_group TEXT, ADD COLUMN updated_at TIMESTAMPTZ;
ALTER TABLE poe2_affixes ADD COLUMN category TEXT, ADD COLUMN affix_group TEXT, ADD COLUMN affix_side TEXT,
    ADD COLUMN tags TEXT, ADD COLUMN weight INTEGER, ADD COLUMN max_ilvl INTEGER,
    ADD COLUMN tier_count INTEGER, ADD COLUMN value_min INTEGER, ADD COLUMN value_max INTEGER,
    ADD COLUMN source TEXT, ADD COLUMN enabled BOOLEAN, ADD COLUMN updated_at TIMESTAMPTZ,
    ADD CHECK (affix_side IN ('prefix', 'suffix'));
ALTER TABLE poe2_currencies ADD COLUMN mechanic_class TEXT, ADD COLUMN min_mods INTEGER,
    ADD COLUMN max_mods INTEGER, ADD COLUMN min_mod_level INTEGER, ADD COLUMN config JSONB,
    ADD COLUMN enabled BOOLEAN, ADD COLUMN updated_at TIMESTAMPTZ, ADD COLUMN value_exalt BIGINT,
    ADD COLUMN value_divine DOUBLE PRECISION, ADD COLUMN change_7d DOUBLE PRECISION,
    ADD COLUMN price_updated_at TIMESTAMPTZ;
ALTER TABLE poe2_meta_league ADD COLUMN mode TEXT, ADD COLUMN label TEXT,
    ADD COLUMN characters INTEGER, ADD COLUMN ascendancies INTEGER, ADD COLUMN active BOOLEAN,
    ADD COLUMN last_seen_at TIMESTAMPTZ, ADD COLUMN updated_at TIMESTAMPTZ;
ALTER TABLE poe2_meta_build ALTER COLUMN updated_at DROP NOT NULL,
    ADD COLUMN rank INTEGER, ADD COLUMN tier TEXT, ADD COLUMN class TEXT,
    ADD COLUMN ascendancy_name TEXT, ADD COLUMN ascendancy_slug TEXT, ADD COLUMN skill TEXT,
    ADD COLUMN popularity DOUBLE PRECISION, ADD COLUMN delta DOUBLE PRECISION,
    ADD COLUMN sample_size INTEGER, ADD COLUMN tag TEXT;
ALTER TABLE poe2_economy_meta ADD COLUMN primary_currency TEXT, ADD COLUMN secondary_currency TEXT,
    ADD COLUMN rate_exalted DOUBLE PRECISION, ADD COLUMN rate_chaos DOUBLE PRECISION;
