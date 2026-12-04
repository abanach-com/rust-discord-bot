use anyhow::{Context, Result, ensure};
use serde_json::Value;
use sqlx::{Row, mysql::MySqlRow};

use super::{Dataset, Kind::*, Record};

// Both projections use the same local numbering, independent of the order in
// which the head and its history are inserted into PostgreSQL.
macro_rules! ranked_revisions {
    ($query:literal) => {
        concat!(
            "WITH ranked AS (
                 SELECT r.*, ROW_NUMBER() OVER (PARTITION BY page_id ORDER BY id) AS revision
                 FROM knowledge_page_revisions r
             ) ",
            $query
        )
    };
}

pub(super) const DATASETS: &[Dataset] = &[
    Dataset {
        source: "knowledge_pages",
        target: "knowledge_pages",
        query: ranked_revisions!(
            "SELECT CAST(g.guild_id AS CHAR) AS guild_id, CAST(p.id AS CHAR) AS legacy_id,
                    CONCAT('legacy-wiki-', p.id) AS slug,
                    COALESCE(d.title, h.title) AS title,
                    CASE WHEN d.id IS NOT NULL THEN COALESCE(d.summary, '')
                         ELSE COALESCE(h.summary, '') END AS body,
                    'draft' AS status,
                    CAST(p.created_by AS CHAR) AS author_user_id,
                    CAST(p.created_at AS CHAR) AS created_at, CAST(p.updated_at AS CHAR) AS updated_at,
                    NULL AS published_at, NULL AS published_revision,
                    CAST(d.revision AS CHAR) AS draft_revision,
                    p.game_slug AS source_game_slug, p.source_key, p.source_slug,
                    CAST(d.revision AS CHAR) AS source_draft_revision,
                    CAST(h.revision AS CHAR) AS source_published_revision,
                    CAST(p.published_at AS CHAR) AS source_published_at,
                    CAST(p.updated_by AS CHAR) AS source_updated_by_user_id,
                    CAST(p.published_by AS CHAR) AS source_published_by_user_id,
                    CAST((p.draft_revision_id IS NULL OR d.id IS NOT NULL)
                         AND (p.published_revision_id IS NULL OR h.id IS NOT NULL) AS CHAR)
                        AS source_pointers_valid
             FROM knowledge_pages p
             LEFT JOIN guilds g ON g.guild_id = p.guild_id
             LEFT JOIN ranked d ON d.id = p.draft_revision_id AND d.page_id = p.id
             LEFT JOIN ranked h ON h.id = p.published_revision_id AND h.page_id = p.id
             ORDER BY p.guild_id, p.id LIMIT ? OFFSET ?"
        ),
        keys: &["guild_id", "legacy_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("legacy_id", Bigint),
            ("slug", Text),
            ("title", OptionalText),
            ("body", Text),
            ("status", Text),
            ("author_user_id", Snowflake),
            ("created_at", Timestamp),
            ("updated_at", Timestamp),
            ("published_at", OptionalTimestamp),
            ("published_revision", OptionalInteger),
            ("draft_revision", OptionalInteger),
            ("source_game_slug", Text),
            ("source_key", Text),
            ("source_slug", OptionalText),
            ("source_draft_revision", OptionalInteger),
            ("source_published_revision", OptionalInteger),
            ("source_published_at", OptionalTimestamp),
            ("source_updated_by_user_id", Snowflake),
            ("source_published_by_user_id", OptionalSnowflake),
        ],
    },
    Dataset {
        source: "knowledge_page_revisions",
        target: "knowledge_page_revisions",
        query: ranked_revisions!(
            "SELECT CAST(p.guild_id AS CHAR) AS guild_id, CAST(r.page_id AS CHAR) AS page_id,
                    CAST(r.revision AS CHAR) AS revision, CAST(r.id AS CHAR) AS source_revision_id,
                    CAST(r.changed_by AS CHAR) AS editor_user_id,
                    r.title, COALESCE(r.summary, '') AS body, r.summary AS source_summary,
                    r.revision_note AS source_revision_note,
                    CAST(r.created_at AS CHAR) AS created_at,
                    CASE WHEN JSON_VALID(r.sections_json) THEN
                        CAST(JSON_TYPE(r.sections_json) = 'ARRAY' AND JSON_LENGTH(r.sections_json) = 0 AS CHAR)
                    END AS empty_sections
             FROM ranked r LEFT JOIN knowledge_pages p ON p.id = r.page_id
             ORDER BY p.guild_id, r.page_id, r.revision LIMIT ? OFFSET ?"
        ),
        keys: &["guild_id", "page_id", "revision"],
        fields: &[
            ("guild_id", Snowflake),
            ("page_id", Bigint),
            ("revision", Integer),
            ("source_revision_id", Snowflake),
            ("editor_user_id", Snowflake),
            ("title", Text),
            ("body", Text),
            ("source_summary", OptionalText),
            ("source_revision_note", OptionalText),
            ("created_at", Timestamp),
        ],
    },
    Dataset {
        source: "knowledge_editors",
        target: "knowledge_editors",
        query: "SELECT CAST(g.guild_id AS CHAR) AS guild_id, CAST(e.user_id AS CHAR) AS user_id,
                       'edit' AS permission, '1' AS source_grant,
                       CAST(e.granted_by AS CHAR) AS source_granted_by_user_id,
                       CAST(e.created_at AS CHAR) AS granted_at
                FROM knowledge_editors e LEFT JOIN guilds g ON g.guild_id = e.guild_id
                ORDER BY e.guild_id, e.user_id LIMIT ? OFFSET ?",
        keys: &["guild_id", "user_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("user_id", Snowflake),
            ("permission", Text),
            ("granted_at", Timestamp),
            ("source_grant", Boolean),
            ("source_granted_by_user_id", OptionalSnowflake),
        ],
    },
];

pub(super) fn initial_replay_only(table: &str) -> bool {
    matches!(
        table,
        "knowledge_pages" | "knowledge_page_revisions" | "knowledge_editors"
    )
}

pub(super) fn validate(table: &str, source: &MySqlRow, record: &Record) -> Result<()> {
    match table {
        "knowledge_pages" => {
            ensure!(
                source
                    .try_get::<String, _>("source_pointers_valid")
                    .ok()
                    .as_deref()
                    == Some("1"),
                "Wiki head points to a missing revision or a revision on a different page"
            );
            ensure!(
                record["legacy_id"].as_i64().is_some_and(|id| id > 0),
                "invalid Wiki page ID"
            );
            for name in ["source_game_slug", "source_key"] {
                ensure!(
                    record[name].as_str().is_some_and(
                        |key| !key.trim().is_empty() && !key.chars().any(char::is_control)
                    ),
                    "invalid Wiki source identity"
                );
            }
            ensure!(
                record["source_published_revision"].is_null()
                    == record["source_published_at"].is_null(),
                "inconsistent Wiki publication metadata"
            );
            validate_text(record)?;
        }
        "knowledge_page_revisions" => {
            ensure!(
                source
                    .try_get::<Option<String>, _>("empty_sections")
                    .ok()
                    .flatten()
                    .as_deref()
                    == Some("1"),
                "Wiki sections need a verified renderer; only empty arrays are supported"
            );
            validate_text(record)?;
        }
        _ => {}
    }
    Ok(())
}

fn validate_text(record: &Record) -> Result<()> {
    let title = record
        .get("title")
        .and_then(Value::as_str)
        .context("Wiki entry has no source revision")?;
    let body = record["body"].as_str().context("missing Wiki body")?;
    ensure!(
        !title.trim().is_empty() && title.len() <= 200 && !title.chars().any(char::is_control),
        "Wiki revision title exceeds the editorial text contract"
    );
    ensure!(
        body.len() <= 65_536,
        "Wiki revision body exceeds the editorial text contract"
    );
    Ok(())
}
