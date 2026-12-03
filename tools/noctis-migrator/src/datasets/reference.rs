use anyhow::{Context, Result, ensure};
use serde_json::Value;
use sqlx::{Row, mysql::MySqlRow};

use super::{Dataset, Kind::*, Record};

pub(super) const DATASETS: &[Dataset] = &[
    Dataset {
        source: "poe2_meta_history",
        target: "noctis_poe2_meta_history",
        query: "SELECT CAST(id AS CHAR) AS legacy_id, league_slug AS league,
                       CAST(t AS CHAR) AS sampled_at, CAST(total AS CHAR) AS total, shares AS shares
                FROM poe2_meta_history
                ORDER BY id LIMIT ? OFFSET ?",
        keys: &["legacy_id"],
        fields: &[
            ("legacy_id", Unsigned),
            ("league", Text),
            ("sampled_at", Timestamp),
            ("total", Integer),
            ("shares", OptionalJson),
        ],
    },
    Dataset {
        source: "poe2_mod_exclusions",
        target: "noctis_poe2_exclusion_sets",
        query: "SELECT CAST(id AS CHAR) AS legacy_id, game AS game, group_id AS group_id,
                       description AS description, patterns AS patterns,
                       CAST(enabled AS CHAR) AS enabled, CAST(updated_at AS CHAR) AS updated_at
                FROM poe2_mod_exclusions
                ORDER BY id LIMIT ? OFFSET ?",
        keys: &["legacy_id"],
        fields: &[
            ("legacy_id", Unsigned),
            ("game", Text),
            ("group_id", Text),
            ("description", Text),
            ("patterns", TextArray),
            ("enabled", Boolean),
            ("updated_at", Timestamp),
        ],
    },
    Dataset {
        source: "poe2_recipes",
        target: "noctis_poe2_system_recipes",
        query: "SELECT CAST(id AS CHAR) AS legacy_id, owner AS owner, name AS name, game AS game,
                       goal AS goal, steps_json AS recipe, CAST(created_at AS CHAR) AS created_at
                FROM poe2_recipes
                ORDER BY id LIMIT ? OFFSET ?",
        keys: &["legacy_id"],
        fields: &[
            ("legacy_id", Unsigned),
            ("owner", Text),
            ("name", Text),
            ("game", Text),
            ("goal", Text),
            ("recipe", JsonObject),
            ("created_at", Timestamp),
        ],
    },
    Dataset {
        source: "poe2_build_asset",
        target: "noctis_poe2_asset_observations",
        query: "SELECT akey AS asset_key, version AS version, etag AS etag,
                       CAST(fetched_at AS CHAR) AS fetched_at
                FROM poe2_build_asset
                ORDER BY akey LIMIT ? OFFSET ?",
        keys: &["asset_key"],
        fields: &[
            ("asset_key", Text),
            ("version", Text),
            ("etag", OptionalText),
            ("fetched_at", Timestamp),
        ],
    },
    Dataset {
        source: "poe2_build",
        target: "noctis_poe2_reconstructed_builds",
        query: "SELECT asc_slug AS ascendancy_key, league_slug AS league, name AS title,
                       author AS author, description AS description, ascendancy AS ascendancy,
                       build_min AS build_min, pob_export AS pob_export, quality AS quality,
                       source_account AS source_account, source_name AS source_name,
                       source_url AS source_url, CAST(updated_at AS CHAR) AS updated_at
                FROM poe2_build
                ORDER BY asc_slug LIMIT ? OFFSET ?",
        keys: &["ascendancy_key"],
        fields: &[
            ("ascendancy_key", Text),
            ("league", Text),
            ("title", Text),
            ("author", Text),
            ("description", OptionalText),
            ("ascendancy", Text),
            ("build_min", OptionalText),
            ("pob_export", OptionalText),
            ("quality", OptionalJson),
            ("source_account", Text),
            ("source_name", Text),
            ("source_url", OptionalText),
            ("updated_at", Timestamp),
        ],
    },
    Dataset {
        source: "community_games",
        target: "noctis_community_game_catalog",
        query: "SELECT slug AS slug, name AS name, category AS category, description AS description,
                       icon_url AS icon_url, banner_url AS banner_url, accent_color AS accent_color,
                       CAST(recruitment_open AS CHAR) AS recruitment_open,
                       CAST(visible AS CHAR) AS visible, CAST(sort_order AS CHAR) AS sort_order,
                       CAST(created_at AS CHAR) AS created_at, CAST(updated_at AS CHAR) AS updated_at,
                       CAST(discord_role_id IS NOT NULL OR announcement_channel_id IS NOT NULL AS CHAR) AS has_bindings
                FROM community_games
                ORDER BY slug LIMIT ? OFFSET ?",
        keys: &["slug"],
        fields: &[
            ("slug", Text),
            ("name", Text),
            ("category", Text),
            ("description", OptionalText),
            ("icon_url", OptionalText),
            ("banner_url", OptionalText),
            ("accent_color", OptionalText),
            ("recruitment_open", Boolean),
            ("visible", Boolean),
            ("sort_order", SignedInt),
            ("created_at", Timestamp),
            ("updated_at", Timestamp),
        ],
    },
    Dataset {
        source: "message_backfill_status",
        target: "noctis_archive_backfill_runs",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id, status AS status,
                       CAST(since_days AS CHAR) AS since_days,
                       CAST(channels_total AS CHAR) AS channels_total,
                       CAST(channels_done AS CHAR) AS channels_done,
                       CAST(messages_archived AS CHAR) AS messages_archived,
                       CAST(started_at AS CHAR) AS started_at, CAST(finished_at AS CHAR) AS finished_at,
                       CAST(updated_at AS CHAR) AS updated_at,
                       CAST(last_error <> '' AS CHAR) AS has_diagnostic
                FROM message_backfill_status
                ORDER BY guild_id LIMIT ? OFFSET ?",
        keys: &["guild_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("status", Text),
            ("since_days", Integer),
            ("channels_total", Integer),
            ("channels_done", Integer),
            ("messages_archived", Bigint),
            ("started_at", OptionalTimestamp),
            ("finished_at", OptionalTimestamp),
            ("updated_at", Timestamp),
        ],
    },
];

pub(super) fn validate(table: &str, row: &MySqlRow, record: &Record) -> Result<()> {
    match table {
        "noctis_community_game_catalog" => ensure!(
            row.try_get::<String, _>("has_bindings").ok().as_deref() == Some("0"),
            "global community catalog has a Discord binding requiring verified guild attribution"
        ),
        "noctis_archive_backfill_runs" => ensure!(
            record["status"] == "done"
                && row.try_get::<String, _>("has_diagnostic").ok().as_deref() == Some("0"),
            "archive backfill needs verified completion and a diagnostic retention policy"
        ),
        "noctis_poe2_meta_history" => {
            if let Some(shares) = record["shares"].as_object() {
                ensure!(
                    shares.iter().all(|(key, share)| !key.is_empty()
                        && share
                            .as_f64()
                            .is_some_and(|share| (0.0..=100.0).contains(&share))),
                    "invalid ascendancy share series"
                );
            } else {
                ensure!(record["shares"].is_null(), "invalid ascendancy share map");
            }
        }
        "noctis_poe2_system_recipes" => {
            ensure!(
                record["owner"] == "system",
                "recipe ownership needs an authorized mapping"
            );
            validate_recipe(&record["recipe"])?;
        }
        "noctis_poe2_reconstructed_builds" => {
            if let Some(body) = record["build_min"].as_str() {
                let build: Value =
                    serde_json::from_str(body).context("invalid PoE2 build import shape")?;
                let strings = ["name", "author", "ascendancy"];
                let lists = ["inventory_slots", "passives", "skills"];
                ensure!(
                    strings.iter().all(|key| build[*key].is_string())
                        && lists.iter().all(|key| build[*key]
                            .as_array()
                            .is_some_and(|items| items.iter().all(Value::is_object)))
                        && record["quality"]["isLoadable"] == true,
                    "invalid or unverified PoE2 build import shape"
                );
            }
        }
        _ => {}
    }
    Ok(())
}

fn validate_recipe(recipe: &Value) -> Result<()> {
    let steps = recipe["steps"]
        .as_array()
        .context("missing crafting recipe steps")?;
    for step in steps {
        ensure!(
            step["step"].is_number() && step["action"].is_string(),
            "invalid crafting recipe step"
        );
        if let Some(conditions) = step.get("conditions") {
            ensure!(
                conditions
                    .as_array()
                    .is_some_and(|conditions| conditions
                        .iter()
                        .all(|condition| condition["type"].is_string()
                            && condition["value"].is_string()
                            && condition["goto"].is_number())),
                "invalid crafting recipe condition"
            );
        }
    }
    for key in [
        "name",
        "game",
        "goal",
        "base",
        "category",
        "source",
        "starting_state",
        "target",
    ] {
        ensure!(
            recipe.get(key).is_none_or(Value::is_string),
            "invalid crafting recipe metadata"
        );
    }
    ensure!(
        recipe.get("notes").is_none_or(|notes| notes
            .as_array()
            .is_some_and(|notes| notes.iter().all(Value::is_string))),
        "invalid crafting recipe notes"
    );
    ensure!(
        recipe.get("cost_analysis").is_none_or(|costs| costs
            .as_object()
            .is_some_and(|costs| costs.values().all(Value::is_string))),
        "invalid crafting recipe costs"
    );
    Ok(())
}
