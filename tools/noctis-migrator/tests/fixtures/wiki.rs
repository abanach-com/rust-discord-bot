use std::process::Output;

use rusty_discord_bot::storage::Storage;
use sqlx::{MySqlConnection, PgPool};

pub(super) async fn check_rejection(
    source: &mut MySqlConnection,
    target: &PgPool,
    run: &impl Fn(&str) -> Output,
) {
    sqlx::raw_sql(include_str!("../wiki_source_rows.sql"))
        .execute(&mut *source)
        .await
        .expect("seed the synthetic Wiki records");

    for (mutation, restore, error) in [
        (
            "UPDATE knowledge_page_revisions SET sections_json = '[{\"fixture\":true}]' WHERE id = 400",
            "UPDATE knowledge_page_revisions SET sections_json = '[]' WHERE id = 400",
            "only empty arrays are supported",
        ),
        (
            "UPDATE knowledge_pages SET published_revision_id = 4000 WHERE id = 40",
            "UPDATE knowledge_pages SET published_revision_id = 400 WHERE id = 40",
            "Wiki head points to a missing revision or a revision on a different page",
        ),
    ] {
        sqlx::query(mutation).execute(&mut *source).await.unwrap();
        for mode in ["--dry-run", "--apply"] {
            reject(run(mode), error);
        }
        for table in [
            "guilds",
            "knowledge_pages",
            "knowledge_page_revisions",
            "knowledge_editors",
            "noctis_etl_runs",
        ] {
            assert_eq!(super::count(target, table).await, 0, "{table}");
        }
        sqlx::query(restore).execute(&mut *source).await.unwrap();
    }
}

pub(super) async fn check_replay(target: &PgPool, run: &impl Fn(&str) -> Output) {
    type WikiSnapshot = (i64, String, String, Option<i32>, Option<i32>, Option<i32>);
    let rows: Vec<WikiSnapshot> = sqlx::query_as(
        "SELECT legacy_id, title, body, draft_revision, source_draft_revision, source_published_revision
         FROM knowledge_pages
         WHERE status = 'draft' AND published_revision IS NULL AND published_at IS NULL
         ORDER BY legacy_id",
    )
    .fetch_all(target)
    .await
    .unwrap();
    assert_eq!(
        rows,
        [
            (
                40,
                "Fixture private draft".into(),
                "Private summary".into(),
                Some(2),
                Some(2),
                Some(1)
            ),
            (
                41,
                "Fixture other guild".into(),
                "Other guild summary".into(),
                None,
                None,
                Some(1)
            ),
            (
                42,
                "Fixture second game".into(),
                String::new(),
                Some(1),
                Some(1),
                None
            ),
        ]
    );
    let source_metadata: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM knowledge_pages
             WHERE legacy_id = 40 AND guild_id = $1 AND slug = 'legacy-wiki-40'
               AND source_game_slug = 'poe1' AND source_key = 'shared-key'
               AND source_slug = 'fixture-reference' AND author_user_id = '1111'
               AND source_updated_by_user_id = '1112' AND source_published_by_user_id = '1113'
               AND source_published_at = '2025-01-03T14:00:00Z'::timestamptz)
         AND EXISTS (SELECT 1 FROM knowledge_page_revisions
             WHERE guild_id = $1 AND page_id = 40 AND revision = 2 AND source_revision_id = '420'
               AND editor_user_id = '1112' AND source_revision_note = 'Fixture revision note')
         AND EXISTS (SELECT 1 FROM knowledge_page_revisions
             WHERE guild_id = $1 AND page_id = 42 AND source_revision_id = $1 AND source_summary IS NULL)
         AND (SELECT count(*) FROM knowledge_editors
              WHERE permission = 'edit' AND source_grant AND user_id = '1114' AND source_granted_by_user_id = '1112') = 2",
    )
    .bind(u64::MAX.to_string())
    .fetch_one(target)
    .await
    .unwrap();
    assert!(source_metadata);

    // Revision 2 exists on page 40 in a different guild.
    let bad_reference = sqlx::query(
        "UPDATE knowledge_pages SET source_published_revision = 2 WHERE legacy_id = 41",
    )
    .execute(target)
    .await;
    assert_eq!(
        bad_reference
            .unwrap_err()
            .as_database_error()
            .unwrap()
            .code()
            .as_deref(),
        Some("23503"),
    );

    sqlx::query("UPDATE knowledge_editors SET permission = 'publish' WHERE guild_id = '1102'")
        .execute(target)
        .await
        .unwrap();
    reject(
        run("--apply"),
        "knowledge_editors -> knowledge_editors: table checksum mismatch",
    );
    let permission: String =
        sqlx::query_scalar("SELECT permission FROM knowledge_editors WHERE guild_id = '1102'")
            .fetch_one(target)
            .await
            .unwrap();
    assert_eq!(permission, "publish");
    sqlx::query("UPDATE knowledge_editors SET permission = 'edit' WHERE guild_id = '1102'")
        .execute(target)
        .await
        .unwrap();
}

pub(super) async fn check_erasure(store: &Storage, target: &PgPool, guild_id: &str) {
    let export = store
        .export_noctis_user_data(guild_id, "1112")
        .await
        .unwrap();
    assert_eq!(export["knowledge_pages"].len(), 2);
    assert_eq!(export["knowledge_page_revisions"].len(), 2);
    assert_eq!(export["knowledge_editors"].len(), 1);
    for user in ["1111", "1112", "1113", "1114"] {
        store.erase_guild_user_data(guild_id, user).await.unwrap();
    }
    let erased: bool = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM knowledge_pages
                  WHERE guild_id = $1 AND author_user_id IS NULL
                    AND source_updated_by_user_id IS NULL AND source_published_by_user_id IS NULL) = 2
         AND (SELECT count(*) FROM knowledge_page_revisions
              WHERE guild_id = $1 AND editor_user_id IS NULL) = 3
         AND NOT EXISTS (SELECT 1 FROM knowledge_editors WHERE guild_id = $1)
         AND EXISTS (SELECT 1 FROM knowledge_pages WHERE guild_id = $1 AND source_published_revision = 1)
         AND EXISTS (SELECT 1 FROM knowledge_pages WHERE guild_id = '1102' AND author_user_id = '1111')
         AND EXISTS (SELECT 1 FROM knowledge_editors WHERE guild_id = '1102' AND source_granted_by_user_id = '1112')",
    )
    .bind(guild_id)
    .fetch_one(target)
    .await
    .unwrap();
    assert!(erased);
}

fn reject(output: Output, expected: &str) {
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains(expected), "{error}");
    for fixture_text in ["Fixture private draft", "Historic summary", "shared-key"] {
        assert!(!error.contains(fixture_text));
    }
}
