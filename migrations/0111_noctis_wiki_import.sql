-- Historical publication stays separate from the live publication pointer.
ALTER TABLE knowledge_pages
    ADD COLUMN source_game_slug TEXT,
    ADD COLUMN source_key TEXT,
    ADD COLUMN source_slug TEXT,
    ADD COLUMN source_draft_revision INTEGER,
    ADD COLUMN source_published_revision INTEGER,
    ADD COLUMN source_published_at TIMESTAMPTZ,
    ADD COLUMN source_updated_by_user_id TEXT,
    ADD COLUMN source_published_by_user_id TEXT,
    ADD CONSTRAINT knowledge_pages_source_identity UNIQUE (guild_id, source_game_slug, source_key),
    ADD CONSTRAINT knowledge_pages_source_draft_fk
        FOREIGN KEY (guild_id, legacy_id, source_draft_revision)
        REFERENCES knowledge_page_revisions (guild_id, page_id, revision) DEFERRABLE,
    ADD CONSTRAINT knowledge_pages_source_publication_fk
        FOREIGN KEY (guild_id, legacy_id, source_published_revision)
        REFERENCES knowledge_page_revisions (guild_id, page_id, revision) DEFERRABLE,
    ALTER CONSTRAINT knowledge_pages_draft_revision_fk DEFERRABLE;

ALTER TABLE knowledge_page_revisions
    ADD COLUMN source_revision_id TEXT,
    ADD COLUMN source_summary TEXT,
    ADD COLUMN source_revision_note TEXT,
    ADD CONSTRAINT knowledge_page_revisions_source_identity UNIQUE (guild_id, page_id, source_revision_id);

ALTER TABLE knowledge_editors
    ADD COLUMN source_grant BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN source_granted_by_user_id TEXT;
