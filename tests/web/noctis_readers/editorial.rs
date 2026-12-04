use super::{GUILD, OTHER, fixture, random_id, read, status, web};
use reqwest::{Method, StatusCode, header};
use serde_json::json;
use sqlx::{AssertSqlSafe, PgPool};

fn fixture_guilds() -> (&'static str, &'static str) {
    match std::env::var("NOCTIS_PUBLIC_GUILD_ID").as_deref() {
        Ok(GUILD) => (GUILD, OTHER),
        Ok(OTHER) => (OTHER, GUILD),
        _ => panic!("The public guild must be one of the synthetic test guilds."),
    }
}

struct ImportedEntry<'a> {
    legacy_id: i64,
    slug: &'a str,
    author: &'a str,
}

impl ImportedEntry<'_> {
    async fn seed_cms(&self, pool: &PgPool, guild: &str, title: &str, old_body: &str) {
        let current_body = format!("{title} imported draft");
        let mut tx = pool.begin().await.unwrap();
        sqlx::query(
            "INSERT INTO cms_posts (guild_id, legacy_id, slug, title, body, author_user_id)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(guild)
        .bind(self.legacy_id)
        .bind(self.slug)
        .bind(title)
        .bind(&current_body)
        .bind(self.author)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO cms_post_revisions (guild_id, post_id, revision, editor_user_id, title, body)
             VALUES ($1, $2, 4, $3, $4, $5), ($1, $2, 7, $3, $4, $6)",
        )
        .bind(guild)
        .bind(self.legacy_id)
        .bind(self.author)
        .bind(title)
        .bind(old_body)
        .bind(current_body)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE cms_posts SET status = 'published', draft_revision = 7, published_revision = 4,
             published_at = NOW() - INTERVAL '1 day' WHERE guild_id = $1 AND legacy_id = $2",
        )
        .bind(guild)
        .bind(self.legacy_id)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    async fn seed_wiki(&self, pool: &PgPool, guild: &str, title: &str) {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query(
            "INSERT INTO knowledge_pages (guild_id, legacy_id, slug, title, body, author_user_id)
             VALUES ($1, $2, $3, $4, $4, $5)",
        )
        .bind(guild)
        .bind(self.legacy_id)
        .bind(self.slug)
        .bind(title)
        .bind(self.author)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO knowledge_page_revisions (guild_id, page_id, revision, editor_user_id, title, body)
             VALUES ($1, $2, 1, $3, $4, $4)",
        )
        .bind(guild)
        .bind(self.legacy_id)
        .bind(self.author)
        .bind(title)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    async fn link_wiki_source(&self, pool: &PgPool, guild: &str, game: &str, key: &str) {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query(
            "UPDATE knowledge_page_revisions
             SET source_revision_id = $3, source_summary = body,
                 source_revision_note = 'Private revision note'
             WHERE guild_id = $1 AND page_id = $2 AND revision = 1",
        )
        .bind(guild)
        .bind(self.legacy_id)
        .bind(u64::MAX.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE knowledge_pages SET source_game_slug = $3, source_key = $4,
             source_slug = 'fixture-source-slug', source_published_revision = 1,
             source_published_at = NOW() - INTERVAL '1 day' WHERE guild_id = $1 AND legacy_id = $2",
        )
        .bind(guild)
        .bind(self.legacy_id)
        .bind(game)
        .bind(key)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
}

#[tokio::test]
async fn cms_replay_edits_only_the_scoped_draft_then_changes_the_live_revision() {
    let Some((pool, crypto)) = fixture().await else {
        return;
    };
    let web = web(&pool, crypto, false).await;
    let (manager, member) = (&web.alice, &web.bob);
    let (guild, other_guild) = fixture_guilds();
    let slug = format!("fixture-post-{}", uuid::Uuid::new_v4().simple());
    let entry = ImportedEntry {
        legacy_id: random_id() as i64,
        slug: &slug,
        author: &member.id,
    };
    entry
        .seed_cms(&pool, guild, "First", "Public from replay")
        .await;
    entry
        .seed_cms(&pool, other_guild, "Second", "Other server public")
        .await;
    let editor = format!("/api/guilds/{guild}/portal/posts/{slug}");
    let other = format!("/api/guilds/{other_guild}/portal/posts/{slug}");
    let public_list = format!("{}/api/public/cms/posts", web.base);
    let public = format!("{public_list}/{slug}");
    let history = format!("{editor}/revisions");
    let preview = format!("{history}/4");

    let live = read(web.client.get(&public)).await;
    assert_eq!(live["body"], "Public from replay");
    assert_eq!(live["status"], "published");
    assert!(live.get("author_user_id").is_none());
    assert!(live.get("draft_revision").is_none());
    let listing = read(web.client.get(&public_list)).await;
    let listed = listing
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["slug"] == slug)
        .unwrap();
    assert_eq!(listed["title"], "First");
    status(
        web.client.get(format!("{}{preview}", web.base)),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    status(
        member.request(&web, Method::GET, &preview),
        StatusCode::FORBIDDEN,
    )
    .await;
    let old = status(manager.request(&web, Method::GET, &preview), StatusCode::OK).await;
    assert_eq!(old.headers()[header::CACHE_CONTROL], "private, no-store");
    let old: serde_json::Value = old.json().await.unwrap();
    assert_eq!(old["body"], live["body"]);
    assert!(old.get("editor_user_id").is_none());
    assert_eq!(
        read(manager.request(&web, Method::GET, &format!("{other}/revisions/4"))).await["body"],
        "Other server public",
    );

    let draft = read(manager.request(&web, Method::GET, &editor)).await;
    assert_eq!(draft["body"], "First imported draft");
    assert_eq!(draft["draft_revision"], 7);
    assert_eq!(draft["published_revision"], 4);
    let update = json!({
        "title": "Amended", "body": "New public text", "expected_updated_at": draft["updated_at"]
    });
    status(
        web.client
            .put(format!("{}{editor}", web.base))
            .header(header::COOKIE, &manager.cookie)
            .json(&update),
        StatusCode::FORBIDDEN,
    )
    .await;
    status(
        member.request(&web, Method::PUT, &editor).json(&update),
        StatusCode::FORBIDDEN,
    )
    .await;
    let saved = read(manager.request(&web, Method::PUT, &editor).json(&update)).await;
    assert_eq!(saved["draft_revision"], 8);
    assert_eq!(saved["published_revision"], 4);
    assert_eq!(read(web.client.get(&public)).await, live);
    let publish = format!("{history}/8/publish");
    status(
        manager
            .request(&web, Method::POST, &publish)
            .json(&json!({"expected_updated_at": draft["updated_at"]})),
        StatusCode::CONFLICT,
    )
    .await;
    read(
        manager
            .request(&web, Method::POST, &publish)
            .json(&json!({"expected_updated_at": saved["updated_at"]})),
    )
    .await;
    assert_eq!(
        read(web.client.get(&public)).await["body"],
        "New public text"
    );
    let other_draft = read(manager.request(&web, Method::GET, &other)).await;
    assert_eq!(other_draft["body"], "Second imported draft");
    assert_eq!(other_draft["published_revision"], 4);
}

#[tokio::test]
async fn wiki_replay_previews_historical_publication_and_requires_explicit_approval() {
    let Some((pool, crypto)) = fixture().await else {
        return;
    };
    let web = web(&pool, crypto, false).await;
    let (manager, editor) = (&web.alice, &web.bob);
    let (guild, other_guild) = fixture_guilds();
    let id = random_id() as i64;
    let slug = format!("legacy-wiki-{id}");
    let entry = ImportedEntry {
        legacy_id: id,
        slug: &slug,
        author: &editor.id,
    };
    let source_key = format!("fixture-{id}");
    entry
        .seed_wiki(&pool, guild, "Historical Wiki publication")
        .await;
    entry
        .seed_wiki(&pool, other_guild, "Other server Wiki")
        .await;
    let source_schema: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_attribute WHERE attrelid = 'knowledge_pages'::regclass
            AND attname = 'source_key' AND NOT attisdropped)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    if source_schema {
        entry
            .link_wiki_source(&pool, guild, "poe2", &source_key)
            .await;
        entry
            .link_wiki_source(&pool, other_guild, "poe2", &source_key)
            .await;
    }
    let grant_source = if source_schema { ", source_grant" } else { "" };
    let grant_value = if source_schema { ", true" } else { "" };
    sqlx::query(AssertSqlSafe(format!(
        "INSERT INTO knowledge_editors (guild_id, user_id, permission{grant_source}) VALUES ($1, $2, 'edit'{grant_value})"
    )))
    .bind(guild)
    .bind(&editor.id)
    .execute(&pool)
    .await
    .unwrap();

    let editor_list = format!("/api/guilds/{guild}/portal/knowledge");
    let page = format!("{editor_list}/{slug}");
    let other = format!("/api/guilds/{other_guild}/portal/knowledge/{slug}");
    let public = format!("{}/api/v1/knowledge/pages/{slug}", web.base);
    let alias = format!(
        "{}/api/v1/knowledge/games/poe2/pages/{source_key}",
        web.base
    );
    let historical = format!("{page}/revisions/1");
    let restore = format!("{historical}/restore");
    let other_restore = format!("{other}/revisions/1/restore");
    let other_page = read(manager.request(&web, Method::GET, &other)).await;
    let other_draft = read(
        manager
            .request(&web, Method::POST, &other_restore)
            .json(&json!({"expected_updated_at": other_page["updated_at"]})),
    )
    .await;
    read(
        manager
            .request(&web, Method::POST, &format!("{other}/revisions/2/publish"))
            .json(&json!({"expected_updated_at": other_draft["updated_at"]})),
    )
    .await;
    status(web.client.get(&public), StatusCode::NOT_FOUND).await;
    status(web.client.get(&alias), StatusCode::NOT_FOUND).await;

    let initial = read(editor.request(&web, Method::GET, &page)).await;
    assert_eq!(initial["draft_revision"], serde_json::Value::Null);
    assert_eq!(initial["published_revision"], serde_json::Value::Null);
    assert_eq!(initial["can_publish"], false);
    let preview = read(editor.request(&web, Method::GET, &historical)).await;
    assert_eq!(preview["body"], "Historical Wiki publication");
    assert!(preview.get("source_revision_note").is_none());
    status(
        editor.request(&web, Method::GET, &format!("{other}/revisions/1")),
        StatusCode::FORBIDDEN,
    )
    .await;
    status(
        editor.request(&web, Method::GET, &format!("{page}/revisions/2")),
        StatusCode::NOT_FOUND,
    )
    .await;
    let before = read(editor.request(&web, Method::GET, &format!("{page}/revisions"))).await;
    assert_eq!(before[0]["is_published"], false);
    if source_schema {
        assert_eq!(before[0]["is_source_publication"], true);
        let list = read(editor.request(&web, Method::GET, &editor_list)).await;
        let row = list
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["slug"] == slug)
            .unwrap();
        assert_eq!(row["source_game_slug"], "poe2");
        assert_eq!(row["source_key"], source_key);
    }
    let restored = read(
        editor
            .request(&web, Method::POST, &restore)
            .json(&json!({"expected_updated_at": initial["updated_at"]})),
    )
    .await;
    assert_eq!(restored["draft_revision"], 2);
    assert_eq!(restored["body"], "Historical Wiki publication");
    status(web.client.get(&public), StatusCode::NOT_FOUND).await;
    let publish = format!("{page}/revisions/2/publish");
    let expected = json!({"expected_updated_at": restored["updated_at"]});
    status(
        editor.request(&web, Method::POST, &publish).json(&expected),
        StatusCode::FORBIDDEN,
    )
    .await;
    let publication = read(
        manager
            .request(&web, Method::POST, &publish)
            .json(&expected),
    )
    .await;
    let approved = read(web.client.get(&public)).await;
    assert_eq!(approved["body"], "Historical Wiki publication");
    if source_schema {
        assert_eq!(read(web.client.get(&alias)).await, approved);
        let wrong_game = alias.replace("/poe2/", "/poe1/");
        status(web.client.get(wrong_game), StatusCode::NOT_FOUND).await;
    } else {
        status(web.client.get(&alias), StatusCode::NOT_FOUND).await;
    }
    let next = read(editor.request(&web, Method::PUT, &page).json(&json!({
        "title": "Amended Wiki", "body": "Reviewed update",
        "expected_updated_at": publication["updated_at"],
    })))
    .await;
    assert_eq!(next["draft_revision"], 3);
    assert_eq!(read(web.client.get(&public)).await, approved);
    read(
        manager
            .request(&web, Method::POST, &format!("{page}/revisions/3/publish"))
            .json(&json!({"expected_updated_at": next["updated_at"]})),
    )
    .await;
    assert_eq!(
        read(web.client.get(&public)).await["body"],
        "Reviewed update"
    );
    if source_schema {
        assert_eq!(
            read(web.client.get(&alias)).await["body"],
            "Reviewed update"
        );
    }
    assert_eq!(
        read(manager.request(&web, Method::GET, &format!("{other}/revisions/1"))).await["body"],
        "Other server Wiki",
    );
}
