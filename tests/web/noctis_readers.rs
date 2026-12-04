use std::sync::Arc;

use super::{DashboardGuild, DashboardUser, build_router, days, test_web_state};
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode, header};
use rusty_discord_bot::{datetime::Timestamp, integrations::CredentialCrypto, storage::Storage};
use serde_json::{Value, json};
use sqlx::PgPool;

#[path = "noctis_readers/editor_grants.rs"]
mod editor_grants;
#[path = "noctis_readers/editorial.rs"]
mod editorial;

const GUILD: &str = "901";
const OTHER: &str = "902";

async fn fixture() -> Option<(PgPool, Arc<CredentialCrypto>)> {
    let url = std::env::var("NOCTIS_TEST_DATABASE_URL").ok()?;
    let parsed = url::Url::parse(&url).unwrap();
    assert_eq!(parsed.host_str(), Some("127.0.0.1"));
    assert_eq!(parsed.path(), "/m06_fixture");
    let pool = PgPool::connect(&url).await.unwrap();
    Some((pool, Arc::new(CredentialCrypto::generate_ephemeral())))
}

struct Actor {
    id: String,
    cookie: String,
    csrf: String,
}

struct WebFixture {
    server: tokio::task::JoinHandle<()>,
    client: Client,
    base: String,
    alice: Actor,
    bob: Actor,
}

impl Drop for WebFixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Actor {
    fn request(&self, fixture: &WebFixture, method: Method, path: &str) -> RequestBuilder {
        fixture
            .client
            .request(method, format!("{}{path}", fixture.base))
            .header(header::COOKIE, &self.cookie)
            .header("x-csrf-token", &self.csrf)
    }
}

async fn web(pool: &PgPool, crypto: Arc<CredentialCrypto>, former_member: bool) -> WebFixture {
    let (mut state, _) = test_web_state().await;
    state.app.storage = Storage::postgres_with_crypto(pool.clone(), Some(crypto));
    let mut actors = Vec::new();
    for (name, permissions) in [("Alice", "32"), ("Bob", "0")] {
        let session_id = uuid::Uuid::new_v4().to_string();
        let id = random_id().to_string();
        let csrf = format!("fixture-{name}-{}", uuid::Uuid::new_v4());
        let guilds = if former_member && name == "Alice" {
            Vec::new()
        } else {
            [GUILD, OTHER]
                .map(|guild| DashboardGuild {
                    id: guild.into(),
                    name: format!("Fixture {guild}"),
                    icon: None,
                    owner: false,
                    permissions: permissions.into(),
                })
                .to_vec()
        };
        state
            .app
            .sessions
            .save_session(
                &session_id,
                DashboardUser {
                    id: id.clone(),
                    username: name.into(),
                    global_name: None,
                    avatar: None,
                },
                guilds,
                csrf.clone(),
                Timestamp::now() + days(1),
                None,
            )
            .await
            .unwrap();
        actors.push(Actor {
            id,
            cookie: format!("rusty_discord_bot_session={session_id}"),
            csrf,
        });
    }
    let bob = actors.pop().unwrap();
    let alice = actors.pop().unwrap();
    start_web(state, alice, bob).await
}

async fn start_web(
    state: rusty_discord_bot::web::WebState,
    alice: Actor,
    bob: Actor,
) -> WebFixture {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, build_router(state)).await.unwrap();
    });
    WebFixture {
        server,
        client: Client::new(),
        base,
        alice,
        bob,
    }
}

fn random_id() -> u64 {
    (uuid::Uuid::new_v4().as_u128() >> 65) as u64
}

async fn status(request: RequestBuilder, expected: StatusCode) -> Response {
    let response = request.send().await.unwrap();
    assert_eq!(response.status(), expected, "{}", response.url());
    response
}

async fn read(request: RequestBuilder) -> Value {
    status(request, StatusCode::OK).await.json().await.unwrap()
}

async fn seed_global_user(
    pool: &PgPool,
    crypto: &CredentialCrypto,
    actor: &Actor,
    label: &str,
    visibility: &str,
) -> (u64, String) {
    sqlx::query(
        "INSERT INTO noctis_global_users (user_id, username, bot, created_at, updated_at)
        VALUES ($1, $2, false, NOW(), NOW())",
    )
    .bind(&actor.id)
    .bind(label)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO noctis_global_blessing_recipients (user_id, times_blessed) VALUES ($1, 7)",
    )
    .bind(&actor.id)
    .execute(pool)
    .await
    .unwrap();
    for expired in [true, false] {
        let id = random_id().to_string();
        let text = if expired { "EXPIRED" } else { label };
        let encrypted = crypto
            .encrypt_field(
                "global-archive-author",
                "noctis_unscoped_archive",
                &format!("{}:{id}", actor.id),
                "content",
                text,
            )
            .unwrap();
        sqlx::query("INSERT INTO noctis_unscoped_archive (message_id, author_user_id, content, created_at, expires_at)
             VALUES ($1, $2, $3, NOW() - INTERVAL '2 days',
             CASE WHEN $4 THEN NOW() - INTERVAL '1 day' ELSE NOW() + INTERVAL '1 day' END)")
            .bind(id).bind(&actor.id).bind(encrypted).bind(expired).execute(pool).await.unwrap();
    }
    let id = random_id();
    let token = uuid::Uuid::new_v4().simple().to_string();
    let encrypted = crypto
        .encrypt_field(
            "global-pob-account",
            "noctis_global_pob_builds",
            &format!("{}:{id}", actor.id),
            "share_token",
            &token,
        )
        .unwrap();
    sqlx::query("INSERT INTO noctis_global_pob_builds
         (legacy_id, user_id, title, build_code, notes, created_at, updated_at, visibility, game,
          share_token, share_fingerprint, version_count, version_quota, fork_count)
         VALUES ($1::text::numeric, $2, $3, 'fixture-code', '', NOW(), NOW(), $4, 'poe2', $5,
                 encode(sha256(convert_to('noctis-pob-share-v1:' || $6, 'UTF8')), 'hex'), 1, 10, 0)")
        .bind(id.to_string()).bind(&actor.id).bind(label).bind(visibility).bind(encrypted).bind(&token)
        .execute(pool).await.unwrap();
    sqlx::query("INSERT INTO noctis_global_pob_versions
         (legacy_id, build_id, version_no, build_code, summary_json, author_id, source, note, created_at)
         VALUES ($1::text::numeric, $1::text::numeric, 1, 'fixture-code', '', $2, 'owner', 'fixture note', NOW())")
        .bind(id.to_string()).bind(&actor.id).execute(pool).await.unwrap();
    (id, token)
}

#[tokio::test]
async fn personal_archive_download_checks_session_owner_expiry_and_scope() {
    let Some((pool, crypto)) = fixture().await else {
        return;
    };
    let web = web(&pool, crypto, true).await;
    let base = "/api/account/privacy/attachments";
    let message = random_id().to_string();
    let file = random_id().to_string();
    let url = format!("{base}/{GUILD}/{file}");
    sqlx::query("INSERT INTO archived_messages (guild_id, channel_id, message_id, author_user_id, created_at)
                 VALUES ($1, '12', $2, $3, NOW())")
        .bind(GUILD).bind(&message).bind(&web.alice.id).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO archived_attachments
                 (guild_id, channel_id, message_id, author_user_id, attachment_id, filename, content_type,
                  byte_size, actual_byte_size, media_key, source_stored, media_bytes, media_sha256, manifest_sha256)
                 VALUES ($1, '12', $2, $3, $4, 'page.html', 'text/html', 91, 6, $4, true,
                         'sample'::bytea, sha256('sample'::bytea), sha256('manifest'::bytea))")
        .bind(GUILD).bind(&message).bind(&web.alice.id).bind(&file).execute(&pool).await.unwrap();
    status(
        web.client.get(format!("{}{base}", web.base)),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    let inventory = read(web.alice.request(&web, Method::GET, base)).await;
    assert_eq!(
        inventory["files"],
        json!([{"guild_id": GUILD, "attachment_id": file, "filename": "page.html", "actual_byte_size": 6}])
    );
    assert!(inventory["next"].is_null());
    assert_eq!(
        read(
            web.alice
                .request(&web, Method::GET, &format!("{base}?after={GUILD}.{file}"))
        )
        .await["files"],
        json!([])
    );
    assert_eq!(
        read(web.bob.request(&web, Method::GET, base)).await["files"],
        json!([])
    );
    status(
        web.client
            .post(format!("{}{url}", web.base))
            .header(header::COOKIE, &web.alice.cookie),
        StatusCode::FORBIDDEN,
    )
    .await;
    status(
        web.bob.request(&web, Method::POST, &url),
        StatusCode::NOT_FOUND,
    )
    .await;
    status(
        web.alice
            .request(&web, Method::POST, &format!("{base}/{OTHER}/{file}")),
        StatusCode::NOT_FOUND,
    )
    .await;
    let response = status(web.alice.request(&web, Method::POST, &url), StatusCode::OK).await;
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/octet-stream"
    );
    assert_eq!(
        response.headers()[header::X_CONTENT_TYPE_OPTIONS],
        "nosniff"
    );
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    assert_eq!(
        response.headers()[header::CONTENT_DISPOSITION],
        "attachment; filename=archive-attachment.bin"
    );
    assert_eq!(response.bytes().await.unwrap().as_ref(), b"sample");
    let storage = Storage::postgres_with_crypto(pool.clone(), None);
    let before = storage
        .export_noctis_user_data(GUILD, &web.alice.id)
        .await
        .unwrap();
    assert_eq!(before["archived_attachments"].len(), 1);
    sqlx::query(
        "UPDATE archived_messages SET expires_at = NOW() WHERE guild_id = $1 AND message_id = $2",
    )
    .bind(GUILD)
    .bind(&message)
    .execute(&pool)
    .await
    .unwrap();
    let expired = storage
        .export_noctis_user_data(GUILD, &web.alice.id)
        .await
        .unwrap();
    assert!(expired["archived_attachments"].is_empty());
    assert_eq!(
        read(web.alice.request(&web, Method::GET, base)).await["files"],
        json!([])
    );
    status(
        web.alice.request(&web, Method::POST, &url),
        StatusCode::NOT_FOUND,
    )
    .await;
}

#[tokio::test]
async fn global_account_http_requires_only_its_current_session() {
    let Some((pool, crypto)) = fixture().await else {
        return;
    };
    let web = web(&pool, crypto.clone(), true).await;
    let (alice, bob) = (&web.alice, &web.bob);
    let account = "/api/account/privacy";
    let export = "/api/account/privacy/export";
    let erase = "/api/account/privacy/delete";
    let (alice_build, alice_share) =
        seed_global_user(&pool, &crypto, alice, "Fixture Alice", "private").await;
    let (bob_build, bob_share) =
        seed_global_user(&pool, &crypto, bob, "Fixture Bob", "public").await;
    sqlx::query("UPDATE noctis_global_pob_builds
                   SET parent_build_id = $1::text::numeric, parent_version_id = $1::text::numeric, forked_from_user_id = $2
                 WHERE legacy_id = $3::text::numeric")
        .bind(alice_build.to_string()).bind(&alice.id).bind(bob_build.to_string())
        .execute(&pool).await.unwrap();
    sqlx::query(
        "UPDATE noctis_global_pob_versions SET author_id = $2 WHERE legacy_id = $1::text::numeric",
    )
    .bind(bob_build.to_string())
    .bind(&alice.id)
    .execute(&pool)
    .await
    .unwrap();
    status(
        web.client.get(format!("{}{account}", web.base)),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    status(
        alice.request(&web, Method::GET, "/api/guilds/901/privacy"),
        StatusCode::FORBIDDEN,
    )
    .await;
    status(
        web.client
            .post(format!("{}{export}", web.base))
            .header(header::COOKIE, &alice.cookie),
        StatusCode::FORBIDDEN,
    )
    .await;
    status(
        alice
            .request(&web, Method::POST, erase)
            .json(&json!({"confirm":true,"user_id":bob.id})),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    status(
        alice
            .request(&web, Method::POST, erase)
            .json(&json!({"confirm":false})),
        StatusCode::BAD_REQUEST,
    )
    .await;

    let summary = read(alice.request(&web, Method::GET, account)).await;
    assert_eq!(summary["user_id"], alice.id);
    assert_eq!(summary["data"]["profile"]["username"], "Fixture Alice");
    assert_eq!(summary["data"]["daily_blessing"]["times_blessed"], 7);

    let own_build = format!("/api/account/pob-builds/{alice_build}");
    let other_build = format!("/api/account/pob-builds/{bob_build}");
    assert_eq!(
        read(alice.request(&web, Method::GET, &own_build)).await["title"],
        "Fixture Alice"
    );
    status(
        bob.request(&web, Method::GET, &own_build),
        StatusCode::NOT_FOUND,
    )
    .await;
    status(
        alice.request(&web, Method::GET, &other_build),
        StatusCode::NOT_FOUND,
    )
    .await;
    let link = read(alice.request(&web, Method::GET, &format!("{own_build}/share-link"))).await;
    assert_eq!(link["path"], format!("/api/pob/b/{alice_share}"));
    status(
        bob.request(&web, Method::GET, &format!("{own_build}/share-link")),
        StatusCode::NOT_FOUND,
    )
    .await;
    status(
        web.client
            .get(format!("{}/api/pob/b/{alice_share}", web.base)),
        StatusCode::NOT_FOUND,
    )
    .await;
    assert_eq!(
        read(
            web.client
                .get(format!("{}/api/pob/b/{bob_share}", web.base))
        )
        .await["name"],
        "Fixture Bob"
    );

    let export_response = status(alice.request(&web, Method::POST, export), StatusCode::OK).await;
    assert_eq!(
        export_response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    assert!(
        export_response.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment")
    );
    let data: Value = export_response.json().await.unwrap();
    let datasets = &data["datasets"];
    assert_eq!(datasets["noctis_global_users"].as_array().unwrap().len(), 1);
    assert_eq!(
        datasets["noctis_global_pob_builds"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        datasets["noctis_global_pob_versions"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        datasets["noctis_unscoped_archive"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        datasets["noctis_unscoped_archive"][0]["content"],
        "Fixture Alice"
    );
    let serialized = data.to_string();
    for forbidden in [
        "Fixture Bob",
        "EXPIRED",
        "enc:v1:",
        "share_token",
        "guild_id",
        "channel_id",
    ] {
        assert!(!serialized.contains(forbidden), "{forbidden}");
    }

    let has_blessing_reservations: bool = sqlx::query_scalar(
        "SELECT to_regclass('public.noctis_blessing_pending_delivery') IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let receipt_key = uuid::Uuid::new_v4();
    if has_blessing_reservations {
        sqlx::query("INSERT INTO noctis_blessing_pending_delivery
            (guild_id, channel_id, scheduled_for, civil_day, next_run_at, catalog_id, recipient_id, receipt_key)
            VALUES ($1, 'fixture-channel', NOW(), CURRENT_DATE, NOW() + INTERVAL '1 day', 1, $2, $3)")
            .bind(GUILD).bind(&alice.id).bind(receipt_key).execute(&pool).await.unwrap();
        let reserved = read(alice.request(&web, Method::POST, export)).await;
        let pending = &reserved["datasets"]["noctis_blessing_pending_delivery"][0];
        assert_eq!(pending["guild_id"], GUILD);
        assert!(pending.get("receipt_key").is_none());
        let other = read(bob.request(&web, Method::POST, export)).await;
        assert_eq!(
            other["datasets"]["noctis_blessing_pending_delivery"],
            json!([])
        );
    }

    let deletion = || {
        alice
            .request(&web, Method::POST, erase)
            .json(&json!({"confirm":true}))
    };
    assert!(read(deletion()).await["affected_records"].as_u64().unwrap() >= 5);
    assert_eq!(read(deletion()).await["affected_records"], 0);
    if has_blessing_reservations {
        let reservation: (Option<String>, bool) = sqlx::query_as(
            "DELETE FROM noctis_blessing_pending_delivery WHERE receipt_key = $1
             RETURNING recipient_id, sent_at IS NULL",
        )
        .bind(receipt_key)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(reservation, (None, true));
    }

    assert_eq!(
        read(alice.request(&web, Method::GET, account)).await["data"],
        json!({
            "profile": null, "daily_blessing": null
        })
    );
    status(
        alice.request(&web, Method::GET, &own_build),
        StatusCode::NOT_FOUND,
    )
    .await;
    let unaffected = read(bob.request(&web, Method::POST, export)).await;
    assert_eq!(
        unaffected["datasets"]["noctis_unscoped_archive"][0]["content"],
        "Fixture Bob"
    );
    assert_eq!(
        unaffected["datasets"]["noctis_global_blessing_recipients"][0]["times_blessed"],
        7
    );
    let scrubbed: (bool, bool) = sqlx::query_as(
        "SELECT b.parent_build_id IS NULL AND b.forked_from_user_id IS NULL, v.author_id IS NULL AND v.note = ''
         FROM noctis_global_pob_builds b JOIN noctis_global_pob_versions v ON b.legacy_id = v.build_id
         WHERE b.legacy_id = $1::text::numeric"
    ).bind(bob_build.to_string()).fetch_one(&pool).await.unwrap();
    assert_eq!(scrubbed, (true, true));
    let sealed: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM noctis_etl_seal WHERE sealed)")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(sealed);
}

#[tokio::test]
async fn wiki_http_requires_the_correct_guild_grant_and_current_revision() {
    let Some((pool, crypto)) = fixture().await else {
        return;
    };
    assert_eq!(
        std::env::var("NOCTIS_PUBLIC_GUILD_ID").as_deref(),
        Ok(GUILD)
    );
    let web = web(&pool, crypto, false).await;
    let (alice, bob) = (&web.alice, &web.bob);
    let slug = format!("fixture-{}", uuid::Uuid::new_v4().simple());
    let entry = format!("/api/guilds/{GUILD}/portal/knowledge/{slug}");
    let other = format!("/api/guilds/{OTHER}/portal/knowledge/{slug}");
    let public = format!("{}/api/v1/knowledge/pages/{slug}", web.base);
    let payload = json!({"title":"Other guild","body":"Private tenant"});
    let other_draft = read(alice.request(&web, Method::PUT, &other).json(&payload)).await;
    read(
        alice
            .request(
                &web,
                Method::POST,
                &format!(
                    "{other}/revisions/{}/publish",
                    other_draft["draft_revision"]
                ),
            )
            .json(&json!({"expected_updated_at": other_draft["updated_at"]})),
    )
    .await;
    status(web.client.get(&public), StatusCode::NOT_FOUND).await;
    let draft = json!({"title":"First draft","body":"Public when approved"});
    status(
        bob.request(&web, Method::PUT, &entry).json(&draft),
        StatusCode::FORBIDDEN,
    )
    .await;
    sqlx::query(
        "INSERT INTO knowledge_editors (guild_id, user_id, permission) VALUES ($1, $2, 'edit')",
    )
    .bind(GUILD)
    .bind(&bob.id)
    .execute(&pool)
    .await
    .unwrap();
    status(
        bob.request(&web, Method::GET, &other),
        StatusCode::FORBIDDEN,
    )
    .await;
    status(
        bob.request(
            &web,
            Method::GET,
            &format!("/api/guilds/{GUILD}/portal/posts"),
        ),
        StatusCode::FORBIDDEN,
    )
    .await;
    let first = read(bob.request(&web, Method::PUT, &entry).json(&draft)).await;
    assert_eq!(first["can_publish"], false);
    assert_eq!(
        read(bob.request(&web, Method::GET, &entry)).await["title"],
        "First draft"
    );
    let first_path = format!("{entry}/revisions/{}/publish", first["draft_revision"]);
    let expected = json!({"expected_updated_at":first["updated_at"]});
    status(
        bob.request(&web, Method::POST, &first_path).json(&expected),
        StatusCode::FORBIDDEN,
    )
    .await;
    status(web.client.get(&public), StatusCode::NOT_FOUND).await;
    let published = read(
        alice
            .request(&web, Method::POST, &first_path)
            .json(&expected),
    )
    .await;
    assert_eq!(read(web.client.get(&public)).await["title"], "First draft");
    let next = read(bob.request(&web, Method::PUT, &entry).json(&json!({
        "title":"Second title",
        "body":"Private changes",
        "expected_updated_at":published["updated_at"]
    })))
    .await;
    let public_snapshot = read(web.client.get(&public)).await;
    assert_eq!(public_snapshot["title"], "First draft");
    assert_eq!(public_snapshot["body"], "Public when approved");
    assert_eq!(
        public_snapshot["updated_at"],
        read(web.client.get(&public)).await["updated_at"]
    );
    assert!(public_snapshot.get("draft_revision").is_none());
    status(
        alice.request(&web, Method::POST, &first_path).json(&json!({
            "expected_updated_at": next["updated_at"]
        })),
        StatusCode::CONFLICT,
    )
    .await;

    sqlx::query(
        "UPDATE knowledge_editors SET permission = 'publish' WHERE guild_id = $1 AND user_id = $2",
    )
    .bind(GUILD)
    .bind(&bob.id)
    .execute(&pool)
    .await
    .unwrap();
    let next_path = format!("{entry}/revisions/{}/publish", next["draft_revision"]);
    sqlx::query(
        "UPDATE knowledge_pages SET body = 'Inconsistent import' WHERE guild_id = $1 AND slug = $2",
    )
    .bind(GUILD)
    .bind(&slug)
    .execute(&pool)
    .await
    .unwrap();
    status(
        bob.request(&web, Method::POST, &next_path).json(&json!({
            "expected_updated_at": next["updated_at"]
        })),
        StatusCode::CONFLICT,
    )
    .await;
    sqlx::query(
        "UPDATE knowledge_pages SET body = 'Private changes' WHERE guild_id = $1 AND slug = $2",
    )
    .bind(GUILD)
    .bind(&slug)
    .execute(&pool)
    .await
    .unwrap();

    let response = read(bob.request(&web, Method::POST, &next_path).json(&json!({
        "expected_updated_at": next["updated_at"]
    })))
    .await;
    assert_eq!(response["published_revision"], next["draft_revision"]);
    assert_eq!(
        read(web.client.get(&public)).await["body"],
        "Private changes"
    );
    sqlx::query("DELETE FROM knowledge_editors WHERE guild_id = $1 AND user_id = $2")
        .bind(GUILD)
        .bind(&bob.id)
        .execute(&pool)
        .await
        .unwrap();
    status(
        bob.request(&web, Method::GET, &format!("{entry}/revisions")),
        StatusCode::FORBIDDEN,
    )
    .await;

    let unpublish = format!("{entry}/unpublish");
    read(
        alice
            .request(&web, Method::POST, &unpublish)
            .json(&json!({"expected_updated_at":response["updated_at"]})),
    )
    .await;
    status(web.client.get(&public), StatusCode::NOT_FOUND).await;
    assert_eq!(
        read(alice.request(&web, Method::GET, &other)).await["body"],
        "Private tenant"
    );
}
