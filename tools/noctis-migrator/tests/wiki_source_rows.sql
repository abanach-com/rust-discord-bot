-- Synthetic Wiki data for the replay and its historical publication boundary.
SET @fixture_wiki_guild = CAST(-1 AS UNSIGNED);
SET @fixture_last_revision = CAST(-1 AS UNSIGNED);
INSERT INTO guilds (guild_id, created_at, updated_at)
VALUES (1102, '2025-01-02 12:00:00', '2025-01-02 12:00:00');

INSERT INTO knowledge_pages VALUES
    (40, @fixture_wiki_guild, 'poe1', 'shared-key', 'fixture-reference', 420, 400, 1111, 1112, 1113,
     '2025-01-03 14:00:00', '2025-01-02 12:00:00', '2025-01-04 12:00:00'),
    (41, 1102, 'poe1', 'shared-key', 'fixture-reference', NULL, 4000, 1111, 1112, 1113,
     '2025-01-03 14:00:00', '2025-01-02 12:00:00', '2025-01-03 14:00:00'),
    (42, @fixture_wiki_guild, 'poe2', 'shared-key', NULL, @fixture_last_revision, NULL, 1111, 1112, NULL,
     NULL, '2025-01-02 12:00:00', '2025-01-03 13:00:00');

INSERT INTO knowledge_page_revisions VALUES
    (420, 40, 'Fixture private draft', 'Private summary', ' [ ] ', 1112, 'Fixture revision note', '2025-01-04 12:00:00'),
    (400, 40, 'Fixture historic publication', 'Historic summary', '[]', 1111, NULL, '2025-01-03 13:00:00'),
    (4000, 41, 'Fixture other guild', 'Other guild summary', '[]', 1111, NULL, '2025-01-03 13:00:00'),
    (@fixture_last_revision, 42, 'Fixture second game', NULL, '[]', 1112, NULL, '2025-01-03 13:00:00');

INSERT INTO knowledge_editors VALUES
    (@fixture_wiki_guild, 1114, 1112, '2025-01-02 12:00:00'),
    (1102, 1114, 1112, '2025-01-02 12:00:00');
