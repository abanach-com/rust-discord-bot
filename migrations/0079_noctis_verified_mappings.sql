ALTER TABLE level_rewards
    ADD COLUMN remove_previous BOOLEAN NOT NULL DEFAULT FALSE;

-- Some legacy affinity pairs have no recorded last meeting time.
ALTER TABLE voice_affinity ALTER COLUMN updated_at DROP NOT NULL;

ALTER TABLE welcome_recruitment_messages
    ADD COLUMN user_id TEXT,
    ADD COLUMN created_at TIMESTAMPTZ;
CREATE UNIQUE INDEX welcome_recruitment_messages_subject_channel_idx
    ON welcome_recruitment_messages (guild_id, user_id, channel_id)
    WHERE user_id IS NOT NULL;

ALTER TABLE arpg_games
    ADD COLUMN legacy_id BIGINT UNIQUE,
    ADD COLUMN created_at TIMESTAMPTZ,
    ADD COLUMN updated_at TIMESTAMPTZ;

ALTER TABLE arpg_seasons
    ADD COLUMN created_at TIMESTAMPTZ,
    ADD COLUMN updated_at TIMESTAMPTZ;

ALTER TABLE arpg_steam_player_samples ADD COLUMN created_at TIMESTAMPTZ;
