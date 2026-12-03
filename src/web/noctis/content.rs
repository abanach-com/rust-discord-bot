use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::HeaderMap,
    routing::{get, post},
};
use serde::Deserialize;
// Dynamic SQL interpolates only fixed application constants. Request values are bound.
use serde_json::Value;
use sqlx::AssertSqlSafe;

use crate::datetime::Timestamp;

use super::{PageQuery, admin, database, public_guild, store_error, validate_slug};
use crate::web::{WebState, routes::ApiError};

pub(super) fn router() -> Router<WebState> {
    Router::new()
        .route("/api/public/cms/posts", get(public_posts))
        .route("/api/public/cms/posts/{slug}", get(public_post))
        .route("/api/v1/knowledge/pages", get(public_pages))
        .route("/api/v1/knowledge/pages/{slug}", get(public_page))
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
            "/api/guilds/{guild_id}/portal/{kind}/{slug}/revisions/{revision}/restore",
            post(restore_revision),
        )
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

    async fn list(
        self,
        state: &WebState,
        guild: &str,
        page: &PageQuery,
        published_only: bool,
    ) -> Result<Json<Vec<Value>>, ApiError> {
        let (limit, offset) = page.bounds()?;
        let filter = if published_only {
            "AND status = 'published' AND published_at <= NOW()"
        } else {
            ""
        };
        let sql = format!(
            "SELECT jsonb_build_object('slug', slug, 'title', LEFT(title, 200),
                'status', status, 'updated_at', updated_at)
             FROM {} WHERE guild_id = $1 {filter}
             ORDER BY published_at DESC NULLS LAST, legacy_id DESC LIMIT $2 OFFSET $3",
            self.table(),
        );
        sqlx::query_scalar(AssertSqlSafe(sql))
            .bind(guild)
            .bind(limit)
            .bind(offset)
            .fetch_all(database(state)?)
            .await
            .map(Json)
            .map_err(store_error)
    }

    async fn detail(
        self,
        state: &WebState,
        guild: &str,
        slug: &str,
        published_only: bool,
    ) -> Result<Json<Value>, ApiError> {
        validate_slug(slug)?;
        let filter = if published_only {
            "AND status = 'published' AND published_at <= NOW()"
        } else {
            ""
        };
        let sql = format!(
            "SELECT jsonb_build_object('slug', slug, 'title', LEFT(title, 200),
                'body', LEFT(body, 65536), 'status', status, 'updated_at', updated_at,
                'body_truncated', OCTET_LENGTH(body) > 65536)
             FROM {} WHERE guild_id = $1 AND slug = $2 {filter}",
            self.table(),
        );
        sqlx::query_scalar(AssertSqlSafe(sql))
            .bind(guild)
            .bind(slug)
            .fetch_optional(database(state)?)
            .await
            .map_err(store_error)?
            .map(Json)
            .ok_or_else(|| ApiError::not_found("Portal entry was not found."))
    }
}

async fn public_posts(
    State(state): State<WebState>,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    Content::Posts
        .list(&state, &public_guild()?, &page, true)
        .await
}

async fn public_pages(
    State(state): State<WebState>,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    Content::Knowledge
        .list(&state, &public_guild()?, &page, true)
        .await
}

async fn public_post(
    State(state): State<WebState>,
    Path(slug): Path<String>,
) -> Result<Json<Value>, ApiError> {
    Content::Posts
        .detail(&state, &public_guild()?, &slug, true)
        .await
}

async fn public_page(
    State(state): State<WebState>,
    Path(slug): Path<String>,
) -> Result<Json<Value>, ApiError> {
    Content::Knowledge
        .detail(&state, &public_guild()?, &slug, true)
        .await
}

async fn admin_list(
    State(state): State<WebState>,
    Path((guild, kind)): Path<(String, Content)>,
    headers: HeaderMap,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    admin(&state, &headers, &guild, false).await?;
    kind.list(&state, &guild, &page, false).await
}

async fn admin_detail(
    State(state): State<WebState>,
    Path((guild, kind, slug)): Path<(String, Content, String)>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    admin(&state, &headers, &guild, false).await?;
    kind.detail(&state, &guild, &slug, false).await
}

async fn admin_revisions(
    State(state): State<WebState>,
    Path((guild, kind, slug)): Path<(String, Content, String)>,
    headers: HeaderMap,
    Query(page): Query<PageQuery>,
) -> Result<Json<Vec<Value>>, ApiError> {
    admin(&state, &headers, &guild, false).await?;
    validate_slug(&slug)?;
    let (limit, offset) = page.bounds()?;
    let table = kind.table();
    let (revisions, foreign_key) = kind.revisions();
    sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT jsonb_build_object('revision', r.revision, 'title', LEFT(r.title, 200),
            'created_at', r.created_at)
         FROM {table} AS p JOIN {revisions} AS r
            ON p.guild_id = r.guild_id AND p.legacy_id = r.{foreign_key}
         WHERE p.guild_id = $1 AND p.slug = $2
         ORDER BY r.revision DESC LIMIT $3 OFFSET $4"
    )))
    .bind(guild)
    .bind(slug)
    .bind(limit)
    .bind(offset)
    .fetch_all(database(&state)?)
    .await
    .map(Json)
    .map_err(store_error)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RestoreRevision {
    expected_updated_at: Timestamp,
}

async fn restore_revision(
    State(state): State<WebState>,
    Path((guild, kind, slug, revision)): Path<(String, Content, String, i32)>,
    headers: HeaderMap,
    Json(input): Json<RestoreRevision>,
) -> Result<Json<Value>, ApiError> {
    let actor = admin(&state, &headers, &guild, true).await?;
    validate_slug(&slug)?;
    if revision < 1 {
        return Err(ApiError::bad_request("Revision must be positive."));
    }
    let table = kind.table();
    let (revisions, foreign_key) = kind.revisions();
    let (title, body): (String, String) = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT r.title, r.body FROM {table} AS p JOIN {revisions} AS r
            ON p.guild_id = r.guild_id AND p.legacy_id = r.{foreign_key}
         WHERE p.guild_id = $1 AND p.slug = $2 AND r.revision = $3
           AND OCTET_LENGTH(r.title) <= 200 AND OCTET_LENGTH(r.body) <= 65536"
    )))
    .bind(&guild)
    .bind(&slug)
    .bind(revision)
    .fetch_optional(database(&state)?)
    .await
    .map_err(store_error)?
    .ok_or_else(|| ApiError::not_found("Publishable revision was not found."))?;

    save_content(
        &state,
        &guild,
        kind,
        &slug,
        &actor.user.id,
        SaveContent {
            title,
            body,
            status: Status::Draft,
            expected_updated_at: Some(input.expected_updated_at),
        },
    )
    .await
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Draft,
    Published,
    Archived,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Published => "published",
            Self::Archived => "archived",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveContent {
    title: String,
    body: String,
    status: Status,
    expected_updated_at: Option<Timestamp>,
}

async fn admin_save(
    State(state): State<WebState>,
    Path((guild, kind, slug)): Path<(String, Content, String)>,
    headers: HeaderMap,
    Json(input): Json<SaveContent>,
) -> Result<Json<Value>, ApiError> {
    let actor = admin(&state, &headers, &guild, true).await?;
    save_content(&state, &guild, kind, &slug, &actor.user.id, input).await
}

async fn save_content(
    state: &WebState,
    guild: &str,
    kind: Content,
    slug: &str,
    user_id: &str,
    input: SaveContent,
) -> Result<Json<Value>, ApiError> {
    validate_slug(slug)?;
    let title = input.title.trim();
    if title.is_empty() || title.len() > 200 || title.chars().any(char::is_control) {
        return Err(ApiError::bad_request(
            "Enter a title of 1–200 bytes without control characters.",
        ));
    }
    if input.body.len() > 65_536
        || input.body.contains('\0')
        || (matches!(input.status, Status::Published) && input.body.trim().is_empty())
    {
        return Err(ApiError::bad_request(
            "Published entries require text. The maximum is 64 KiB.",
        ));
    }

    let table = kind.table();
    let mut tx = database(state)?.begin().await.map_err(store_error)?;
    let current: Option<(i64, Timestamp, String, String)> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT legacy_id, updated_at, title, body FROM {table}
         WHERE guild_id = $1 AND slug = $2 FOR UPDATE"
    )))
    .bind(guild)
    .bind(slug)
    .fetch_optional(&mut *tx)
    .await
    .map_err(store_error)?;

    let status = input.status.as_str();
    if let Some((id, updated_at, previous_title, previous_body)) = current {
        if input.expected_updated_at != Some(updated_at) {
            return Err(ApiError::conflict(
                "This entry changed. Reload it before saving.",
            ));
        }
        let (revisions, foreign_key) = kind.revisions();
        sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO {revisions} (guild_id, {foreign_key}, revision, editor_user_id, title, body)
             SELECT $1, $2, COALESCE(MAX(revision), 0) + 1, $3, $4, $5
             FROM {revisions} WHERE guild_id = $1 AND {foreign_key} = $2"
        )))
        .bind(guild)
        .bind(id)
        .bind(user_id)
        .bind(previous_title)
        .bind(previous_body)
        .execute(&mut *tx)
        .await
        .map_err(store_error)?;
        sqlx::query(AssertSqlSafe(format!(
            "UPDATE {table} SET title = $3, body = $4, status = $5,
                updated_at = GREATEST(clock_timestamp(), updated_at + INTERVAL '1 microsecond'),
                published_at = CASE WHEN $5 = 'published' THEN COALESCE(published_at, NOW()) END
             WHERE guild_id = $1 AND legacy_id = $2"
        )))
        .bind(guild)
        .bind(id)
        .bind(title)
        .bind(&input.body)
        .bind(status)
        .execute(&mut *tx)
        .await
        .map_err(store_error)?;
    } else {
        if input.expected_updated_at.is_some() {
            return Err(ApiError::conflict(
                "This entry was removed. Reload the list.",
            ));
        }
        let id = (uuid::Uuid::new_v4().as_u128() >> 65) as i64;
        let result = sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO {table}
                (guild_id, legacy_id, slug, title, body, status, author_user_id, published_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, CASE WHEN $6 = 'published' THEN NOW() END)
             ON CONFLICT DO NOTHING"
        )))
        .bind(guild)
        .bind(id)
        .bind(slug)
        .bind(title)
        .bind(&input.body)
        .bind(status)
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(store_error)?;
        if result.rows_affected() != 1 {
            return Err(ApiError::conflict(
                "An entry already exists. Reload the list.",
            ));
        }
    }
    let saved = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT jsonb_build_object('slug', slug, 'title', title, 'body', body,
            'status', status, 'updated_at', updated_at)
         FROM {table} WHERE guild_id = $1 AND slug = $2"
    )))
    .bind(guild)
    .bind(slug)
    .fetch_one(&mut *tx)
    .await
    .map_err(store_error)?;
    tx.commit().await.map_err(store_error)?;
    Ok(Json(saved))
}
