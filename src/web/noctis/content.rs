use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::HeaderMap,
    middleware,
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgConnection};

use crate::{
    datetime::Timestamp,
    session::Session,
    web::{
        WebState,
        auth::{authenticate, ensure_guild_access, ensure_guild_member_access, verify_csrf},
        routes::ApiError,
    },
};

use super::{PageQuery, database, prevent_caching, public_guild, store_error, validate_slug};

pub(super) fn router() -> Router<WebState> {
    Router::new()
        .route("/api/public/cms/posts", get(public_posts))
        .route("/api/public/cms/posts/{slug}", get(public_post))
        .route("/api/v1/knowledge/pages", get(public_pages))
        .route("/api/v1/knowledge/pages/{slug}", get(public_page))
        .route(
            "/api/v1/knowledge/games/{game}/pages/{source_key}",
            get(public_page_by_source),
        )
        .route("/api/guilds/{guild_id}/portal/{kind}", get(admin_list))
        .route(
            "/api/guilds/{guild_id}/portal/{kind}/{slug}",
            get(admin_detail).put(admin_save),
        )
        .route(
            "/api/guilds/{guild_id}/portal/{kind}/{slug}/revisions",
            get(admin_revisions),
        )
        .route(
            "/api/guilds/{guild_id}/portal/{kind}/{slug}/revisions/{revision}",
            get(admin_revision),
        )
        .route(
            "/api/guilds/{guild_id}/portal/{kind}/{slug}/revisions/{revision}/restore",
            post(restore_revision),
        )
        .route(
            "/api/guilds/{guild_id}/portal/{kind}/{slug}/revisions/{revision}/publish",
            post(publish_revision),
        )
        .route(
            "/api/guilds/{guild_id}/portal/{kind}/{slug}/unpublish",
            post(unpublish),
        )
        .layer(middleware::from_fn(prevent_caching))
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Content {
    Posts,
    Knowledge,
}

impl Content {
    fn table(self) -> &'static str {
        match self {
            Self::Posts => "cms_posts",
            Self::Knowledge => "knowledge_pages",
        }
    }

    fn revisions(self) -> (&'static str, &'static str) {
        match self {
            Self::Posts => ("cms_post_revisions", "post_id"),
            Self::Knowledge => ("knowledge_page_revisions", "page_id"),
        }
    }

    fn audit_table(self) -> &'static str {
        match self {
            Self::Posts => "cms_audit",
            Self::Knowledge => "knowledge_audit",
        }
    }

    fn approved(self) -> String {
        let table = self.table();
        let (revisions, key) = self.revisions();
        format!(
            "FROM {table} AS p JOIN {revisions} AS r
             ON r.guild_id = p.guild_id AND r.{key} = p.legacy_id
                                      AND r.revision = p.published_revision
             WHERE p.guild_id = $1 AND p.published_revision IS NOT NULL AND p.published_at <= NOW()"
        )
    }

    async fn list_public(
        self,
        state: &WebState,
        page: &PageQuery,
    ) -> Result<Json<Vec<Value>>, ApiError> {
        let (limit, offset) = page.bounds()?;
        let sql = format!(
            "SELECT jsonb_build_object('slug', p.slug, 'title', LEFT(r.title, 200),
                'status', 'published', 'updated_at', p.published_at) {}
             ORDER BY p.published_at DESC, p.legacy_id DESC LIMIT $2 OFFSET $3",
            self.approved(),
        );
        sqlx::query_scalar(AssertSqlSafe(sql))
            .bind(public_guild()?)
            .bind(limit)
            .bind(offset)
            .fetch_all(database(state)?)
            .await
            .map(Json)
            .map_err(store_error)
    }

    async fn public_detail(
        self,
        state: &WebState,
        entry: PublicEntry<'_>,
    ) -> Result<Json<Value>, ApiError> {
        let filter = match entry {
            PublicEntry::Slug(slug) => {
                validate_slug(slug)?;
                "p.slug = $2"
            }
            PublicEntry::WikiSource { game, key } => {
                validate_wiki_source_identity(game, key)?;
                "p.source_game_slug = $2 AND p.source_key = $3"
            }
        };
        let guild = public_guild()?;
        let mut conn = database(state)?.acquire().await.map_err(store_error)?;
        if matches!(entry, PublicEntry::WikiSource { .. })
            && !wiki_source_columns(&mut conn).await?
        {
            return Err(entry_not_found());
        }
        let sql = format!(
            "SELECT jsonb_build_object('slug', p.slug, 'title', LEFT(r.title, 200),
                'body', LEFT(r.body, 65536), 'status', 'published', 'updated_at', p.published_at,
                'body_truncated', OCTET_LENGTH(r.body) > 65536) {} AND {filter}",
            self.approved(),
        );
        let query = sqlx::query_scalar(AssertSqlSafe(sql)).bind(guild);
        let query = match entry {
            PublicEntry::Slug(slug) => query.bind(slug),
            PublicEntry::WikiSource { game, key } => query.bind(game).bind(key),
        };
        query
            .fetch_optional(&mut *conn)
            .await
            .map_err(store_error)?
            .map(Json)
            .ok_or_else(entry_not_found)
    }

    fn revision_history(self) -> String {
        let table = self.table();
        let (revisions, key) = self.revisions();
        format!(
            "FROM {table} AS p JOIN {revisions} AS r
            ON p.guild_id = r.guild_id AND p.legacy_id = r.{key}
            WHERE p.guild_id = $1 AND p.slug = $2"
        )
    }

    async fn session(
        self,
        state: &WebState,
        headers: &HeaderMap,
        guild: &str,
        write: bool,
    ) -> Result<ContentSession, ApiError> {
        let (_, actor) = authenticate(state, headers).await?;
        if write {
            verify_csrf(headers, &actor)?;
        }
        let manager = match ensure_guild_access(state, &actor, guild).await {
            Ok(()) => true,
            Err(error)
                if matches!(self, Self::Knowledge)
                    && error.status == axum::http::StatusCode::FORBIDDEN =>
            {
                ensure_guild_member_access(state, &actor, guild).await?;
                false
            }
            Err(error) => return Err(error),
        };
        Ok(ContentSession { actor, manager })
    }

    async fn editor_detail(
        self,
        conn: &mut PgConnection,
        guild: &str,
        slug: &str,
        can_publish: bool,
    ) -> Result<Json<Value>, ApiError> {
        validate_slug(slug)?;
        let sql = format!(
            "SELECT jsonb_build_object('slug', slug, 'title', LEFT(title, 200),
                'body', LEFT(body, 65536), 'status', {EDITOR_STATUS}, 'updated_at', updated_at,
                'draft_revision', draft_revision, 'published_revision', published_revision,
                'can_publish', $3::boolean, 'body_truncated', OCTET_LENGTH(body) > 65536)
             FROM {} WHERE guild_id = $1 AND slug = $2",
            self.table(),
        );
        sqlx::query_scalar(AssertSqlSafe(sql))
            .bind(guild)
            .bind(slug)
            .bind(can_publish)
            .fetch_optional(conn)
            .await
            .map_err(store_error)?
            .map(Json)
            .ok_or_else(entry_not_found)
    }
}

enum PublicEntry<'a> {
    Slug(&'a str),
    WikiSource { game: &'a str, key: &'a str },
}

fn validate_wiki_source_identity(game: &str, key: &str) -> Result<(), ApiError> {
    for (segment, limit) in [(game, 8), (key, 64)] {
        if segment.trim().is_empty()
            || segment.chars().count() > limit
            || segment.chars().any(char::is_control)
        {
            return Err(ApiError::bad_request("Invalid Wiki source identity."));
        }
    }
    Ok(())
}

// The portal also runs against databases that do not yet have the Wiki replay schema.
async fn wiki_source_columns(conn: &mut PgConnection) -> Result<bool, ApiError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_attribute WHERE attrelid = 'knowledge_pages'::regclass
            AND attname = 'source_key' AND NOT attisdropped)",
    )
    .fetch_one(conn)
    .await
    .map_err(store_error)
}

// Request values never enter formatted SQL, only fixed table names and fragments.
const EDITOR_STATUS: &str = "CASE WHEN published_revision = draft_revision THEN 'published'
    WHEN status = 'archived' THEN 'archived' ELSE 'draft' END";

struct ContentSession {
    actor: Session,
    manager: bool,
}

impl ContentSession {
    async fn can_publish(&self, conn: &mut PgConnection, guild: &str) -> Result<bool, ApiError> {
        if self.manager {
            return Ok(true);
        }
        let grant = sqlx::query_scalar::<_, String>(
            "SELECT permission FROM knowledge_editors WHERE guild_id = $1 AND user_id = $2 FOR SHARE"
        )
        .bind(guild)
        .bind(&self.actor.user.id)
        .fetch_optional(conn)
        .await
        .map_err(store_error)?;
        match grant.as_deref() {
            Some("publish" | "admin") => Ok(true),
            Some("edit") => Ok(false),
            _ => Err(ApiError::forbidden("Wiki editor access is required.")),
        }
    }
}

async fn public_posts(
    State(state): State<WebState>,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    Content::Posts.list_public(&state, &page).await
}

async fn public_pages(
    State(state): State<WebState>,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    Content::Knowledge.list_public(&state, &page).await
}

async fn public_post(
    State(state): State<WebState>,
    Path(slug): Path<String>,
) -> Result<Json<Value>, ApiError> {
    Content::Posts
        .public_detail(&state, PublicEntry::Slug(&slug))
        .await
}

async fn public_page(
    State(state): State<WebState>,
    Path(slug): Path<String>,
) -> Result<Json<Value>, ApiError> {
    Content::Knowledge
        .public_detail(&state, PublicEntry::Slug(&slug))
        .await
}

async fn public_page_by_source(
    State(state): State<WebState>,
    Path((game, key)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    Content::Knowledge
        .public_detail(
            &state,
            PublicEntry::WikiSource {
                game: &game,
                key: &key,
            },
        )
        .await
}

async fn admin_list(
    State(state): State<WebState>,
    Path((guild, kind)): Path<(String, Content)>,
    headers: HeaderMap,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let actor = kind.session(&state, &headers, &guild, false).await?;
    let (limit, offset) = page.bounds()?;
    let mut tx = database(&state)?.begin().await.map_err(store_error)?;
    actor.can_publish(&mut tx, &guild).await?;
    let source_identity =
        if matches!(kind, Content::Knowledge) && wiki_source_columns(&mut tx).await? {
            ", 'source_game_slug', source_game_slug, 'source_key', source_key"
        } else {
            ""
        };
    let rows = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT jsonb_build_object('slug', slug, 'title', LEFT(title, 200),
            'status', {EDITOR_STATUS}, 'updated_at', updated_at{source_identity})
         FROM {} WHERE guild_id = $1
         ORDER BY updated_at DESC, legacy_id DESC LIMIT $2 OFFSET $3",
        kind.table(),
    )))
    .bind(&guild)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *tx)
    .await
    .map_err(store_error)?;
    tx.commit().await.map_err(store_error)?;
    Ok(Json(rows))
}

async fn admin_detail(
    State(state): State<WebState>,
    Path((guild, kind, slug)): Path<(String, Content, String)>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let actor = kind.session(&state, &headers, &guild, false).await?;
    let mut tx = database(&state)?.begin().await.map_err(store_error)?;
    let can_publish = actor.can_publish(&mut tx, &guild).await?;
    let detail = kind
        .editor_detail(&mut tx, &guild, &slug, can_publish)
        .await?;
    tx.commit().await.map_err(store_error)?;
    Ok(detail)
}

async fn admin_revisions(
    State(state): State<WebState>,
    Path((guild, kind, slug)): Path<(String, Content, String)>,
    headers: HeaderMap,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let actor = kind.session(&state, &headers, &guild, false).await?;
    validate_slug(&slug)?;
    let (limit, offset) = page.bounds()?;
    let mut tx = database(&state)?.begin().await.map_err(store_error)?;
    actor.can_publish(&mut tx, &guild).await?;
    let source_publication =
        if matches!(kind, Content::Knowledge) && wiki_source_columns(&mut tx).await? {
            ", 'is_source_publication', COALESCE(r.revision = p.source_published_revision, false)"
        } else {
            ""
        };
    let rows = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT jsonb_build_object('revision', r.revision, 'title', LEFT(r.title, 200),
            'created_at', r.created_at, 'is_draft', COALESCE(r.revision = p.draft_revision, false),
            'is_published', COALESCE(r.revision = p.published_revision, false){source_publication})
         {} ORDER BY r.revision DESC LIMIT $3 OFFSET $4",
        kind.revision_history(),
    )))
    .bind(&guild)
    .bind(&slug)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *tx)
    .await
    .map_err(store_error)?;
    tx.commit().await.map_err(store_error)?;
    Ok(Json(rows))
}

async fn admin_revision(
    State(state): State<WebState>,
    Path((guild, kind, slug, revision)): Path<(String, Content, String, i32)>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let actor = kind.session(&state, &headers, &guild, false).await?;
    validate_slug(&slug)?;
    let mut tx = database(&state)?.begin().await.map_err(store_error)?;
    actor.can_publish(&mut tx, &guild).await?;
    let detail = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT jsonb_build_object('revision', r.revision, 'title', LEFT(r.title, 200),
            'body', LEFT(r.body, 65536), 'created_at', r.created_at,
            'can_restore', OCTET_LENGTH(r.title) <= 200 AND OCTET_LENGTH(r.body) <= 65536)
         {} AND r.revision = $3",
        kind.revision_history(),
    )))
    .bind(&guild)
    .bind(&slug)
    .bind(revision)
    .fetch_optional(&mut *tx)
    .await
    .map_err(store_error)?
    .ok_or_else(|| ApiError::not_found("Portal revision was not found."))?;
    tx.commit().await.map_err(store_error)?;
    Ok(Json(detail))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExpectedEntry {
    expected_updated_at: Timestamp,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveContent {
    title: String,
    body: String,
    expected_updated_at: Option<Timestamp>,
    // The old draft request remains valid. Publication always has its own route.
    status: Option<String>,
}

fn validate_content(title: &str, body: &str, publish: bool) -> Result<(), ApiError> {
    if title.is_empty() || title.len() > 200 || title.chars().any(char::is_control) {
        return Err(ApiError::bad_request(
            "Enter a title of 1–200 bytes without control characters.",
        ));
    }
    if body.len() > 65_536 || body.contains('\0') || (publish && body.trim().is_empty()) {
        return Err(ApiError::bad_request(
            "Published entries require text. The maximum is 64 KiB.",
        ));
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Draft {
    legacy_id: i64,
    updated_at: Timestamp,
    draft_revision: Option<i32>,
    published_revision: Option<i32>,
    title: String,
    body: String,
}

struct Entry<'a> {
    kind: Content,
    guild: &'a str,
    slug: &'a str,
}

impl Entry<'_> {
    async fn lock(&self, conn: &mut PgConnection) -> Result<Option<Draft>, ApiError> {
        validate_slug(self.slug)?;
        sqlx::query_as(AssertSqlSafe(format!(
            "SELECT legacy_id, updated_at, draft_revision, published_revision, title, body FROM {}
             WHERE guild_id = $1 AND slug = $2 FOR UPDATE",
            self.kind.table(),
        )))
        .bind(self.guild)
        .bind(self.slug)
        .fetch_optional(conn)
        .await
        .map_err(store_error)
    }

    async fn insert_revision(
        &self,
        conn: &mut PgConnection,
        id: i64,
        actor: Option<&str>,
        title: &str,
        body: &str,
    ) -> Result<i32, ApiError> {
        let (revisions, key) = self.kind.revisions();
        sqlx::query_scalar(AssertSqlSafe(format!(
            "INSERT INTO {revisions} (guild_id, {key}, revision, editor_user_id, title, body)
             SELECT $1, $2, COALESCE(MAX(revision), 0) + 1, $3, $4, $5
             FROM {revisions} WHERE guild_id = $1 AND {key} = $2 RETURNING revision"
        )))
        .bind(self.guild)
        .bind(id)
        .bind(actor)
        .bind(title)
        .bind(body)
        .fetch_one(conn)
        .await
        .map_err(store_error)
    }

    async fn preserve_unversioned_draft(
        &self,
        conn: &mut PgConnection,
        draft: &Draft,
    ) -> Result<(), ApiError> {
        if draft.draft_revision.is_some() {
            return Ok(());
        }
        let (revisions, key) = self.kind.revisions();
        let captured: bool = sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT EXISTS (SELECT 1 FROM {revisions}
             WHERE guild_id = $1 AND {key} = $2 AND title = $3 AND body = $4)"
        )))
        .bind(self.guild)
        .bind(draft.legacy_id)
        .bind(&draft.title)
        .bind(&draft.body)
        .fetch_one(&mut *conn)
        .await
        .map_err(store_error)?;
        if !captured {
            self.insert_revision(conn, draft.legacy_id, None, &draft.title, &draft.body)
                .await?;
        }
        Ok(())
    }

    async fn read_revision(
        &self,
        conn: &mut PgConnection,
        id: i64,
        revision: i32,
    ) -> Result<(String, String), ApiError> {
        let (revisions, key) = self.kind.revisions();
        sqlx::query_as(AssertSqlSafe(format!(
            "SELECT title, body FROM {revisions} WHERE guild_id = $1 AND {key} = $2 AND revision = $3
               AND OCTET_LENGTH(title) <= 200 AND OCTET_LENGTH(body) <= 65536"
        )))
        .bind(self.guild)
        .bind(id)
        .bind(revision)
        .fetch_optional(conn)
        .await
        .map_err(store_error)?
        .ok_or_else(|| ApiError::not_found("Portal revision was not found or exceeds the editor limits."))
    }

    async fn set_draft(
        &self,
        conn: &mut PgConnection,
        id: i64,
        revision: i32,
        title: &str,
        body: &str,
    ) -> Result<(), ApiError> {
        sqlx::query(AssertSqlSafe(format!(
            "UPDATE {} SET draft_revision = $3, title = $4, body = $5, status = 'draft',
                updated_at = GREATEST(clock_timestamp(), updated_at + INTERVAL '1 microsecond')
             WHERE guild_id = $1 AND legacy_id = $2",
            self.kind.table(),
        )))
        .bind(self.guild)
        .bind(id)
        .bind(revision)
        .bind(title)
        .bind(body)
        .execute(conn)
        .await
        .map_err(store_error)?;
        Ok(())
    }

    async fn set_publication(
        &self,
        conn: &mut PgConnection,
        id: i64,
        revision: Option<i32>,
        actor: &str,
    ) -> Result<(), ApiError> {
        sqlx::query(AssertSqlSafe(format!(
            "UPDATE {} SET published_revision = $3,
                status = CASE WHEN $3 IS NULL THEN 'archived' ELSE 'published' END,
                published_at = CASE WHEN $3 IS NOT NULL THEN clock_timestamp() END,
                updated_at = GREATEST(clock_timestamp(), updated_at + INTERVAL '1 microsecond')
             WHERE guild_id = $1 AND legacy_id = $2",
            self.kind.table(),
        )))
        .bind(self.guild)
        .bind(id)
        .bind(revision)
        .execute(&mut *conn)
        .await
        .map_err(store_error)?;
        sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO {} (guild_id, legacy_id, actor_user_id, event_kind)
             VALUES ($1, $2, $3, $4)",
            self.kind.audit_table()
        )))
        .bind(self.guild)
        .bind(new_id())
        .bind(actor)
        .bind(if revision.is_some() {
            "published"
        } else {
            "unpublished"
        })
        .execute(conn)
        .await
        .map_err(store_error)?;
        Ok(())
    }
}

fn new_id() -> i64 {
    (uuid::Uuid::new_v4().as_u128() >> 65) as i64
}

fn entry_not_found() -> ApiError {
    ApiError::not_found("Portal entry was not found.")
}

fn check_updated_at(actual: Timestamp, expected: Option<Timestamp>) -> Result<(), ApiError> {
    if expected != Some(actual) {
        return Err(ApiError::conflict(
            "This entry changed. Reload it before continuing.",
        ));
    }
    Ok(())
}

async fn admin_save(
    State(state): State<WebState>,
    Path((guild, kind, slug)): Path<(String, Content, String)>,
    headers: HeaderMap,
    Json(input): Json<SaveContent>,
) -> Result<Json<Value>, ApiError> {
    let actor = kind.session(&state, &headers, &guild, true).await?;
    let title = input.title.trim();
    validate_content(title, &input.body, false)?;
    if input.status.as_deref().is_some_and(|s| s != "draft") {
        return Err(ApiError::bad_request(
            "Use the explicit publication routes.",
        ));
    }

    let entry = Entry {
        kind,
        guild: &guild,
        slug: &slug,
    };
    let mut tx = database(&state)?.begin().await.map_err(store_error)?;
    let can_publish = actor.can_publish(&mut tx, &guild).await?;
    let user_id = &actor.actor.user.id;
    let id = if let Some(current) = entry.lock(&mut tx).await? {
        check_updated_at(current.updated_at, input.expected_updated_at)?;
        entry.preserve_unversioned_draft(&mut tx, &current).await?;
        current.legacy_id
    } else {
        if input.expected_updated_at.is_some() {
            return Err(ApiError::conflict(
                "This entry was removed. Reload the list.",
            ));
        }
        let id = new_id();
        let result = sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO {} (guild_id, legacy_id, slug, title, body, author_user_id)
             VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT DO NOTHING",
            kind.table(),
        )))
        .bind(&guild)
        .bind(id)
        .bind(&slug)
        .bind(title)
        .bind(&input.body)
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(store_error)?;
        if result.rows_affected() != 1 {
            return Err(ApiError::conflict(
                "An entry already exists. Reload the list.",
            ));
        }
        id
    };
    let revision = entry
        .insert_revision(&mut tx, id, Some(user_id), title, &input.body)
        .await?;
    entry
        .set_draft(&mut tx, id, revision, title, &input.body)
        .await?;
    let detail = kind
        .editor_detail(&mut tx, &guild, &slug, can_publish)
        .await?;
    tx.commit().await.map_err(store_error)?;
    Ok(detail)
}

async fn restore_revision(
    State(state): State<WebState>,
    Path((guild, kind, slug, revision)): Path<(String, Content, String, i32)>,
    headers: HeaderMap,
    Json(input): Json<ExpectedEntry>,
) -> Result<Json<Value>, ApiError> {
    let actor = kind.session(&state, &headers, &guild, true).await?;
    let entry = Entry {
        kind,
        guild: &guild,
        slug: &slug,
    };
    let mut tx = database(&state)?.begin().await.map_err(store_error)?;
    let can_publish = actor.can_publish(&mut tx, &guild).await?;
    let current = entry.lock(&mut tx).await?.ok_or_else(entry_not_found)?;
    check_updated_at(current.updated_at, Some(input.expected_updated_at))?;
    let id = current.legacy_id;
    let (title, body) = entry.read_revision(&mut tx, id, revision).await?;
    validate_content(&title, &body, false)?;
    entry.preserve_unversioned_draft(&mut tx, &current).await?;
    let restored = entry
        .insert_revision(&mut tx, id, Some(&actor.actor.user.id), &title, &body)
        .await?;
    entry
        .set_draft(&mut tx, id, restored, &title, &body)
        .await?;
    let detail = kind
        .editor_detail(&mut tx, &guild, &slug, can_publish)
        .await?;
    tx.commit().await.map_err(store_error)?;
    Ok(detail)
}

async fn publish_revision(
    State(state): State<WebState>,
    Path((guild, kind, slug, revision)): Path<(String, Content, String, i32)>,
    headers: HeaderMap,
    Json(input): Json<ExpectedEntry>,
) -> Result<Json<Value>, ApiError> {
    update_publication(
        &state,
        &headers,
        Entry {
            kind,
            guild: &guild,
            slug: &slug,
        },
        Some(revision),
        input,
    )
    .await
}

async fn unpublish(
    State(state): State<WebState>,
    Path((guild, kind, slug)): Path<(String, Content, String)>,
    headers: HeaderMap,
    Json(input): Json<ExpectedEntry>,
) -> Result<Json<Value>, ApiError> {
    update_publication(
        &state,
        &headers,
        Entry {
            kind,
            guild: &guild,
            slug: &slug,
        },
        None,
        input,
    )
    .await
}

async fn update_publication(
    state: &WebState,
    headers: &HeaderMap,
    entry: Entry<'_>,
    revision: Option<i32>,
    input: ExpectedEntry,
) -> Result<Json<Value>, ApiError> {
    let actor = entry
        .kind
        .session(state, headers, entry.guild, true)
        .await?;
    let mut tx = database(state)?.begin().await.map_err(store_error)?;
    if !actor.can_publish(&mut tx, entry.guild).await? {
        return Err(ApiError::forbidden("Publication permission is required."));
    }
    let current = entry.lock(&mut tx).await?.ok_or_else(entry_not_found)?;
    check_updated_at(current.updated_at, Some(input.expected_updated_at))?;
    if let Some(revision) = revision {
        if current.draft_revision != Some(revision) {
            return Err(ApiError::conflict("Approve the current draft revision."));
        }
        let (title, body) = entry
            .read_revision(&mut tx, current.legacy_id, revision)
            .await?;
        if title != current.title || body != current.body {
            return Err(ApiError::conflict(
                "The draft differs from this revision. Save it again.",
            ));
        }
        validate_content(&title, &body, true)?;
    }
    if current.published_revision != revision {
        entry
            .set_publication(&mut tx, current.legacy_id, revision, &actor.actor.user.id)
            .await?;
    }
    let detail = entry
        .kind
        .editor_detail(&mut tx, entry.guild, entry.slug, true)
        .await?;
    tx.commit().await.map_err(store_error)?;
    Ok(detail)
}
