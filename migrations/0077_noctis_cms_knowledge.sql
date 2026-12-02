CREATE TABLE cms_site_settings (
    guild_id TEXT NOT NULL,
    branding JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id)
);

CREATE TABLE cms_game_pages (
    guild_id TEXT NOT NULL,
    game_key TEXT NOT NULL,
    page JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, game_key)
);

CREATE TABLE cms_posts (
    guild_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    author_user_id TEXT,
    slug TEXT NOT NULL,
    title TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'published', 'archived')),
    body TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    published_at TIMESTAMPTZ,
    PRIMARY KEY (guild_id, legacy_id),
    UNIQUE (guild_id, slug)
);
CREATE INDEX cms_posts_1_idx ON cms_posts (guild_id, status, published_at DESC, legacy_id);
CREATE INDEX cms_posts_2_idx ON cms_posts (guild_id, author_user_id);

CREATE TABLE cms_post_revisions (
    guild_id TEXT NOT NULL,
    post_id BIGINT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0),
    editor_user_id TEXT,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, post_id, revision),
    FOREIGN KEY (guild_id, post_id) REFERENCES cms_posts (guild_id, legacy_id) ON DELETE CASCADE
);
CREATE INDEX cms_post_revisions_1_idx ON cms_post_revisions (guild_id, editor_user_id);
CREATE INDEX cms_post_revisions_2_idx ON cms_post_revisions (created_at);

CREATE TABLE cms_taxonomies (
    guild_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    kind TEXT NOT NULL,
    slug TEXT NOT NULL,
    label TEXT NOT NULL,
    PRIMARY KEY (guild_id, legacy_id),
    UNIQUE (guild_id, kind, slug)
);

CREATE TABLE cms_posts_taxonomies (
    guild_id TEXT NOT NULL,
    post_id BIGINT NOT NULL,
    taxonomy_id BIGINT NOT NULL,
    PRIMARY KEY (guild_id, post_id, taxonomy_id),
    FOREIGN KEY (guild_id, post_id) REFERENCES cms_posts (guild_id, legacy_id) ON DELETE CASCADE,
    FOREIGN KEY (guild_id, taxonomy_id) REFERENCES cms_taxonomies (guild_id, legacy_id) ON DELETE CASCADE
);
CREATE INDEX cms_posts_taxonomies_1_idx ON cms_posts_taxonomies (guild_id, taxonomy_id);

CREATE TABLE cms_menus (
    guild_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    slug TEXT NOT NULL,
    title TEXT NOT NULL,
    PRIMARY KEY (guild_id, legacy_id),
    UNIQUE (guild_id, slug)
);

CREATE TABLE cms_menu_items (
    guild_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    menu_id BIGINT NOT NULL,
    parent_id BIGINT,
    position INTEGER NOT NULL CHECK (position >= 0),
    title TEXT NOT NULL,
    href TEXT NOT NULL,
    PRIMARY KEY (guild_id, legacy_id),
    UNIQUE (guild_id, menu_id, legacy_id),
    FOREIGN KEY (guild_id, menu_id) REFERENCES cms_menus (guild_id, legacy_id) ON DELETE CASCADE,
    FOREIGN KEY (guild_id, menu_id, parent_id) REFERENCES cms_menu_items (guild_id, menu_id, legacy_id) ON DELETE CASCADE,
    CHECK (parent_id IS DISTINCT FROM legacy_id)
);
CREATE INDEX cms_menu_items_1_idx ON cms_menu_items (guild_id, menu_id, parent_id, position, legacy_id);

CREATE TABLE cms_media (
    guild_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    uploader_user_id TEXT,
    storage_key TEXT NOT NULL,
    filename TEXT NOT NULL,
    content_type TEXT NOT NULL,
    byte_size BIGINT NOT NULL CHECK (byte_size >= 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, legacy_id),
    UNIQUE (guild_id, storage_key)
);
CREATE INDEX cms_media_1_idx ON cms_media (guild_id, uploader_user_id);
CREATE INDEX cms_media_2_idx ON cms_media (guild_id, created_at DESC, legacy_id);

CREATE TABLE cms_bot_settings (
    guild_id TEXT NOT NULL,
    config JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id)
);

CREATE TABLE cms_audit (
    guild_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    actor_user_id TEXT,
    event_kind TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, legacy_id)
);
CREATE INDEX cms_audit_1_idx ON cms_audit (guild_id, actor_user_id);
CREATE INDEX cms_audit_2_idx ON cms_audit (guild_id, created_at DESC, legacy_id);
CREATE INDEX cms_audit_3_idx ON cms_audit (created_at);

CREATE TABLE discord_cms_templates (
    guild_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    name TEXT NOT NULL,
    template JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, legacy_id),
    UNIQUE (guild_id, name)
);

CREATE TABLE discord_cms_interaction_logs (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    interaction_id TEXT NOT NULL,
    template_id BIGINT NOT NULL,
    event_kind TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, interaction_id),
    FOREIGN KEY (guild_id, template_id) REFERENCES discord_cms_templates (guild_id, legacy_id) ON DELETE CASCADE
);
CREATE INDEX discord_cms_interaction_logs_1_idx ON discord_cms_interaction_logs (guild_id, user_id);
CREATE INDEX discord_cms_interaction_logs_2_idx ON discord_cms_interaction_logs (guild_id, template_id);
CREATE INDEX discord_cms_interaction_logs_3_idx ON discord_cms_interaction_logs (created_at);

CREATE TABLE knowledge_pages (
    guild_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    author_user_id TEXT,
    slug TEXT NOT NULL,
    title TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'published', 'archived')),
    body TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    published_at TIMESTAMPTZ,
    PRIMARY KEY (guild_id, legacy_id),
    UNIQUE (guild_id, slug)
);
CREATE INDEX knowledge_pages_1_idx ON knowledge_pages (guild_id, status, published_at DESC, legacy_id);
CREATE INDEX knowledge_pages_2_idx ON knowledge_pages (guild_id, author_user_id);

CREATE TABLE knowledge_page_revisions (
    guild_id TEXT NOT NULL,
    page_id BIGINT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0),
    editor_user_id TEXT,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, page_id, revision),
    FOREIGN KEY (guild_id, page_id) REFERENCES knowledge_pages (guild_id, legacy_id) ON DELETE CASCADE
);
CREATE INDEX knowledge_page_revisions_1_idx ON knowledge_page_revisions (guild_id, editor_user_id);
CREATE INDEX knowledge_page_revisions_2_idx ON knowledge_page_revisions (created_at);

CREATE TABLE knowledge_editors (
    guild_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    permission TEXT NOT NULL CHECK (permission IN ('edit', 'publish', 'admin')),
    granted_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, user_id)
);

CREATE TABLE knowledge_audit (
    guild_id TEXT NOT NULL,
    legacy_id BIGINT NOT NULL,
    actor_user_id TEXT,
    event_kind TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (guild_id, legacy_id)
);
CREATE INDEX knowledge_audit_1_idx ON knowledge_audit (guild_id, actor_user_id);
CREATE INDEX knowledge_audit_2_idx ON knowledge_audit (guild_id, created_at DESC, legacy_id);
CREATE INDEX knowledge_audit_3_idx ON knowledge_audit (created_at);
