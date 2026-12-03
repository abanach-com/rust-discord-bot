-- Legacy tiers are identified by their source row and carry an independent category
-- and mod group. They do not refer to an invented crafting-affix foreign key.
CREATE TABLE noctis_poe2_affix_tiers (
    legacy_id NUMERIC(20, 0) PRIMARY KEY,
    game VARCHAR(8) NOT NULL,
    category VARCHAR(64) NOT NULL,
    affix_group VARCHAR(96) NOT NULL,
    affix_side TEXT NOT NULL CHECK (affix_side IN ('prefix', 'suffix')),
    tier_index INTEGER NOT NULL,
    required_ilvl INTEGER NOT NULL,
    weight INTEGER NOT NULL,
    value_min INTEGER NOT NULL,
    value_max INTEGER NOT NULL,
    tags VARCHAR(255) NOT NULL,
    description VARCHAR(384) NOT NULL,
    source VARCHAR(16) NOT NULL,
    enabled BOOLEAN NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX noctis_poe2_affix_tiers_category_idx
    ON noctis_poe2_affix_tiers (game, category, affix_side, affix_group, tier_index, legacy_id)
    WHERE enabled;

-- poe.ninja market identifiers belong to each league and have no foreign key
-- to the independent crafting currency catalog.
CREATE TABLE noctis_poe2_economy_quotes (
    league_name VARCHAR(64) NOT NULL,
    currency_id VARCHAR(64) NOT NULL,
    name VARCHAR(96) NOT NULL,
    divine DOUBLE PRECISION NOT NULL CHECK (divine >= 0 AND divine < 'Infinity'::DOUBLE PRECISION),
    volume BIGINT NOT NULL,
    change7d DOUBLE PRECISION CHECK (change7d > '-Infinity'::DOUBLE PRECISION AND change7d < 'Infinity'::DOUBLE PRECISION),
    updated_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (league_name, currency_id)
);
CREATE INDEX noctis_poe2_economy_quotes_volume_idx
    ON noctis_poe2_economy_quotes (league_name, volume DESC, name, currency_id);
