CREATE TABLE poe2_affix_tiers (
    id BIGINT UNSIGNED PRIMARY KEY,
    game VARCHAR(8) NOT NULL,
    category VARCHAR(64) NOT NULL,
    affix_group VARCHAR(96) NOT NULL,
    affix_side ENUM('prefix','suffix') NOT NULL,
    tier_index INT NOT NULL,
    required_ilvl INT NOT NULL,
    weight INT NOT NULL,
    value_min INT NOT NULL,
    value_max INT NOT NULL,
    tags VARCHAR(255) NOT NULL,
    description VARCHAR(384) NOT NULL,
    source VARCHAR(16) NOT NULL,
    enabled TINYINT NOT NULL,
    updated_at TIMESTAMP NOT NULL
) ENGINE=InnoDB;

CREATE TABLE poe2_economy_currency (
    league_name VARCHAR(64) NOT NULL,
    currency_id VARCHAR(64) NOT NULL,
    name VARCHAR(96) NOT NULL,
    divine DOUBLE NOT NULL,
    volume BIGINT NOT NULL,
    change7d DOUBLE NULL,
    updated_at TIMESTAMP NOT NULL,
    PRIMARY KEY (league_name, currency_id)
) ENGINE=InnoDB;

INSERT INTO poe2_affix_tiers VALUES
    (41, 'poe2', 'fixture-category', 'fixture-group', 'prefix', 1, 25, 16, -1, 40, 'fixture', 'Test tier', 'fixture', 1, '2025-01-03 12:00:00'),
    (42, 'poe2', 'fixture-category', 'fixture-group', 'prefix', 2, 35, 7, 0, 0, 'fixture', 'Disabled tier', 'fixture', 0, '2025-01-03 12:00:00');
INSERT INTO poe2_economy_currency VALUES
    ('fixture-league', 'market-only-id', 'Synthetic market name', 0.12345678901234568, 105, NULL, '2025-01-03 12:00:00'),
    ('fixture-league', 'another-market-id', 'Another currency', 1.005, 102, -7.625, '2025-01-03 12:00:00');
