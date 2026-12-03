CREATE TABLE logging_channel_state (
    guild_id BIGINT UNSIGNED NOT NULL, channel_id BIGINT UNSIGNED NOT NULL, payload MEDIUMTEXT NOT NULL,
    updated_at TIMESTAMP NOT NULL, PRIMARY KEY (guild_id, channel_id)
) ENGINE=InnoDB;

CREATE TABLE logging_guild_state (
    guild_id BIGINT UNSIGNED NOT NULL, payload MEDIUMTEXT NOT NULL,
    updated_at TIMESTAMP NOT NULL, PRIMARY KEY (guild_id)
) ENGINE=InnoDB;

CREATE TABLE logging_member_state (
    guild_id BIGINT UNSIGNED NOT NULL, user_id BIGINT UNSIGNED NOT NULL, payload MEDIUMTEXT NOT NULL,
    updated_at TIMESTAMP NOT NULL, PRIMARY KEY (guild_id, user_id)
) ENGINE=InnoDB;

CREATE TABLE logging_role_state (
    guild_id BIGINT UNSIGNED NOT NULL, role_id BIGINT UNSIGNED NOT NULL, payload MEDIUMTEXT NOT NULL,
    updated_at TIMESTAMP NOT NULL, PRIMARY KEY (guild_id, role_id)
) ENGINE=InnoDB;

INSERT INTO logging_channel_state VALUES (1101, 2118,
    '{"name":"Synthetic channel","parent_id":301,"nsfw":false,"position":1,"permission_overwrites":[{"id":2120}]}',
    '2025-01-03 12:00:00');
INSERT INTO logging_guild_state VALUES (1101,
    '{"name":"Synthetic guild","verification_level":2,"icon":"unneeded value"}', '2025-01-03 12:00:00');
INSERT INTO logging_member_state VALUES (1101, 1111,
    '{"nick":"Synthetic nickname","roles":[302,"301"],"user":{"global_name":"Unneeded member data"}}',
    '2025-01-03 12:00:00');
INSERT INTO logging_role_state VALUES (1101, 301,
    '{"name":"Synthetic role","position":3,"permissions":"4096","mentionable":false,"managed":false}',
    '2025-01-03 12:00:00');
