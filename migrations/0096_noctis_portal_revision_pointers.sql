-- The current and public versions must resolve within the same guild and entry.
-- Earlier status flags do not populate the public pointer. Editors review and
-- approve such entries through the same endpoint as newly saved drafts.
ALTER TABLE cms_posts
    ADD COLUMN draft_revision INTEGER,
    ADD COLUMN published_revision INTEGER,
    ADD CONSTRAINT cms_posts_draft_revision_fk FOREIGN KEY (guild_id, legacy_id, draft_revision)
        REFERENCES cms_post_revisions (guild_id, post_id, revision),
    ADD CONSTRAINT cms_posts_published_revision_fk FOREIGN KEY (guild_id, legacy_id, published_revision)
        REFERENCES cms_post_revisions (guild_id, post_id, revision);
CREATE INDEX cms_posts_public_revision_idx ON cms_posts (guild_id, published_at DESC, legacy_id DESC)
    WHERE published_revision IS NOT NULL AND published_at IS NOT NULL;

ALTER TABLE knowledge_pages
    ADD COLUMN draft_revision INTEGER,
    ADD COLUMN published_revision INTEGER,
    ADD CONSTRAINT knowledge_pages_draft_revision_fk FOREIGN KEY (guild_id, legacy_id, draft_revision)
        REFERENCES knowledge_page_revisions (guild_id, page_id, revision),
    ADD CONSTRAINT knowledge_pages_published_revision_fk FOREIGN KEY (guild_id, legacy_id, published_revision)
        REFERENCES knowledge_page_revisions (guild_id, page_id, revision);
CREATE INDEX knowledge_pages_public_revision_idx ON knowledge_pages (guild_id, published_at DESC, legacy_id DESC)
    WHERE published_revision IS NOT NULL AND published_at IS NOT NULL;
