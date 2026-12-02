CREATE TABLE poe2_affixes (
    legacy_id BIGINT NOT NULL,
    affix_key TEXT NOT NULL,
    name TEXT NOT NULL,
    item_classes JSONB NOT NULL DEFAULT '{}'::JSONB,
    PRIMARY KEY (legacy_id),
    UNIQUE (affix_key)
);

CREATE TABLE poe2_affix_tiers (
    legacy_id BIGINT NOT NULL,
    affix_id BIGINT NOT NULL,
    tier INTEGER NOT NULL CHECK (tier > 0),
    minimum_item_level INTEGER NOT NULL CHECK (minimum_item_level >= 0),
    stats JSONB NOT NULL DEFAULT '{}'::JSONB,
    PRIMARY KEY (legacy_id),
    FOREIGN KEY (affix_id) REFERENCES poe2_affixes (legacy_id) ON DELETE CASCADE,
    UNIQUE (affix_id, tier)
);

CREATE TABLE poe2_build (
    legacy_id BIGINT NOT NULL,
    slug TEXT NOT NULL,
    title TEXT NOT NULL,
    data JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (legacy_id),
    UNIQUE (slug)
);

CREATE TABLE poe2_build_asset (
    legacy_id BIGINT NOT NULL,
    build_id BIGINT NOT NULL,
    asset_key TEXT NOT NULL,
    media_key TEXT NOT NULL,
    PRIMARY KEY (legacy_id),
    FOREIGN KEY (build_id) REFERENCES poe2_build (legacy_id) ON DELETE CASCADE,
    UNIQUE (build_id, asset_key)
);

CREATE TABLE poe2_currencies (
    legacy_id BIGINT NOT NULL,
    currency_key TEXT NOT NULL,
    name TEXT NOT NULL,
    data JSONB NOT NULL DEFAULT '{}'::JSONB,
    PRIMARY KEY (legacy_id),
    UNIQUE (currency_key)
);

CREATE TABLE poe2_economy_currency (
    league TEXT NOT NULL,
    currency_id BIGINT NOT NULL,
    sampled_at TIMESTAMPTZ NOT NULL,
    price DOUBLE PRECISION NOT NULL CHECK (price >= 0),
    PRIMARY KEY (league, currency_id, sampled_at),
    FOREIGN KEY (currency_id) REFERENCES poe2_currencies (legacy_id) ON DELETE CASCADE,
    CHECK (price > '-Infinity'::DOUBLE PRECISION AND price < 'Infinity'::DOUBLE PRECISION)
);
CREATE INDEX poe2_economy_currency_1_idx ON poe2_economy_currency (sampled_at);
CREATE INDEX poe2_economy_currency_2_idx ON poe2_economy_currency (currency_id);

CREATE TABLE poe2_economy_meta (
    league TEXT NOT NULL,
    market TEXT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    metadata JSONB NOT NULL DEFAULT '{}'::JSONB,
    PRIMARY KEY (league, market)
);

CREATE TABLE poe2_meta_league (
    league TEXT NOT NULL,
    display_name TEXT NOT NULL,
    starts_at TIMESTAMPTZ,
    ends_at TIMESTAMPTZ,
    PRIMARY KEY (league),
    CHECK (ends_at IS NULL OR starts_at IS NULL OR ends_at >= starts_at)
);

CREATE TABLE poe2_meta_build (
    legacy_id BIGINT NOT NULL,
    league TEXT NOT NULL,
    build_key TEXT NOT NULL,
    metadata JSONB NOT NULL DEFAULT '{}'::JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (legacy_id),
    FOREIGN KEY (league) REFERENCES poe2_meta_league (league) ON DELETE CASCADE,
    UNIQUE (league, build_key)
);

CREATE TABLE poe2_meta_history (
    build_id BIGINT NOT NULL,
    sampled_at TIMESTAMPTZ NOT NULL,
    share DOUBLE PRECISION NOT NULL CHECK (share >= 0 AND share <= 1),
    sample_size BIGINT NOT NULL CHECK (sample_size >= 0),
    PRIMARY KEY (build_id, sampled_at),
    FOREIGN KEY (build_id) REFERENCES poe2_meta_build (legacy_id) ON DELETE CASCADE
);
CREATE INDEX poe2_meta_history_1_idx ON poe2_meta_history (sampled_at);

CREATE TABLE poe2_mods (
    legacy_id BIGINT NOT NULL,
    mod_key TEXT NOT NULL,
    mod_group TEXT NOT NULL,
    stats JSONB NOT NULL DEFAULT '{}'::JSONB,
    PRIMARY KEY (legacy_id),
    UNIQUE (mod_key)
);
CREATE INDEX poe2_mods_1_idx ON poe2_mods (mod_group, legacy_id);

CREATE TABLE poe2_mod_exclusions (
    first_mod_id BIGINT NOT NULL,
    second_mod_id BIGINT NOT NULL,
    PRIMARY KEY (first_mod_id, second_mod_id),
    FOREIGN KEY (first_mod_id) REFERENCES poe2_mods (legacy_id) ON DELETE CASCADE,
    FOREIGN KEY (second_mod_id) REFERENCES poe2_mods (legacy_id) ON DELETE CASCADE,
    CHECK (first_mod_id < second_mod_id)
);
CREATE INDEX poe2_mod_exclusions_1_idx ON poe2_mod_exclusions (second_mod_id);

CREATE TABLE poe2_omens (
    legacy_id BIGINT NOT NULL,
    omen_key TEXT NOT NULL,
    name TEXT NOT NULL,
    effects JSONB NOT NULL DEFAULT '{}'::JSONB,
    PRIMARY KEY (legacy_id),
    UNIQUE (omen_key)
);

CREATE TABLE poe2_recipes (
    legacy_id BIGINT NOT NULL,
    recipe_key TEXT NOT NULL,
    ingredients JSONB NOT NULL DEFAULT '{}'::JSONB,
    result JSONB NOT NULL DEFAULT '{}'::JSONB,
    PRIMARY KEY (legacy_id),
    UNIQUE (recipe_key)
);

CREATE TABLE poe2_trade_stats (
    legacy_id BIGINT NOT NULL,
    stat_key TEXT NOT NULL,
    label TEXT NOT NULL,
    filters JSONB NOT NULL DEFAULT '{}'::JSONB,
    PRIMARY KEY (legacy_id),
    UNIQUE (stat_key)
);
