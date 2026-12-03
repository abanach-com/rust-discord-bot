ALTER TABLE archived_messages
    ADD COLUMN reply_message_id TEXT,
    ADD COLUMN reply_import_status TEXT NOT NULL DEFAULT 'none',
    ADD COLUMN had_unverified_embeds BOOLEAN NOT NULL DEFAULT FALSE,
    ADD CONSTRAINT archived_message_channel_key UNIQUE (guild_id, channel_id, message_id),
    ADD CONSTRAINT archived_message_author_key UNIQUE (guild_id, channel_id, message_id, author_user_id),
    ADD CONSTRAINT archived_reply_status CHECK (
        reply_import_status IN ('none', 'unresolved', 'verified_at_import')
        AND (reply_message_id IS NULL OR (
            reply_import_status = 'verified_at_import' AND reply_message_id <> message_id
        ))
    ),
    ADD CONSTRAINT archived_reply_source FOREIGN KEY (guild_id, channel_id, reply_message_id)
        REFERENCES archived_messages (guild_id, channel_id, message_id)
        ON DELETE SET NULL (reply_message_id) DEFERRABLE INITIALLY DEFERRED;

CREATE INDEX archived_reply_source_idx ON archived_messages (guild_id, channel_id, reply_message_id)
    WHERE reply_message_id IS NOT NULL;

ALTER TABLE archived_attachments
    ADD COLUMN channel_id TEXT,
    ADD COLUMN created_at TIMESTAMPTZ,
    ADD COLUMN source_stored BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN is_image BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN actual_byte_size BIGINT,
    ADD COLUMN media_sha256 BYTEA,
    ADD COLUMN manifest_sha256 BYTEA,
    ADD COLUMN media_bytes BYTEA,
    ADD CONSTRAINT archived_attachment_owner FOREIGN KEY (guild_id, channel_id, message_id, author_user_id)
        REFERENCES archived_messages (guild_id, channel_id, message_id, author_user_id) ON DELETE CASCADE,
    ADD CONSTRAINT archived_attachment_payload CHECK (
        (actual_byte_size IS NULL AND media_sha256 IS NULL AND manifest_sha256 IS NULL AND media_bytes IS NULL)
        OR (
            source_stored AND channel_id IS NOT NULL AND media_key IS NOT NULL
            AND media_bytes IS NOT NULL AND actual_byte_size IS NOT NULL
            AND media_sha256 IS NOT NULL AND manifest_sha256 IS NOT NULL
            AND actual_byte_size = octet_length(media_bytes)::BIGINT
            AND media_sha256 = sha256(media_bytes) AND octet_length(manifest_sha256) = 32
        )
    );
