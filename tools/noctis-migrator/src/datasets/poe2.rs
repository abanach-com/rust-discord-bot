use super::{Dataset, Kind::*};

pub(super) const DATASETS: &[Dataset] = &[
    Dataset {
        source: "poe2_affix_tiers",
        target: "noctis_poe2_affix_tiers",
        query: "SELECT CAST(id AS CHAR) AS legacy_id, game, category, affix_group, affix_side,
                       CAST(tier_index AS CHAR) AS tier_index, CAST(required_ilvl AS CHAR) AS required_ilvl,
                       CAST(weight AS CHAR) AS weight, CAST(value_min AS CHAR) AS value_min,
                       CAST(value_max AS CHAR) AS value_max, tags, description, source,
                       CAST(enabled AS CHAR) AS enabled, CAST(updated_at AS CHAR) AS updated_at
                FROM poe2_affix_tiers ORDER BY id LIMIT ? OFFSET ?",
        keys: &["legacy_id"],
        fields: &[
            ("legacy_id", Unsigned),
            ("game", Text),
            ("category", Text),
            ("affix_group", Text),
            ("affix_side", Text),
            ("tier_index", SignedInt),
            ("required_ilvl", SignedInt),
            ("weight", SignedInt),
            ("value_min", SignedInt),
            ("value_max", SignedInt),
            ("tags", Text),
            ("description", Text),
            ("source", Text),
            ("enabled", Boolean),
            ("updated_at", Timestamp),
        ],
    },
    Dataset {
        source: "poe2_economy_currency",
        target: "noctis_poe2_economy_quotes",
        query: "SELECT league_name, currency_id, name, divine, CAST(volume AS CHAR) AS volume,
                       change7d, CAST(updated_at AS CHAR) AS updated_at
                FROM poe2_economy_currency ORDER BY league_name, currency_id LIMIT ? OFFSET ?",
        keys: &["league_name", "currency_id"],
        fields: &[
            ("league_name", Text),
            ("currency_id", Text),
            ("name", Text),
            ("divine", NativeFloat),
            ("volume", SignedBigint),
            ("change7d", OptionalNativeFloat),
            ("updated_at", Timestamp),
        ],
    },
];
