use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use axum::{
    Json, Router,
    extract::{Path, State},
    routing::get,
};
use reqwest::{Method, StatusCode, header};
use rusty_discord_bot::{datetime::Timestamp, storage::Storage, web::WebState};
use serde_json::{Value, json};

use super::{
    Actor, DashboardGuild, DashboardUser, GUILD, OTHER, WebFixture, days, fixture, random_id, read,
    start_web, status, test_web_state,
};

async fn actor(state: &WebState, name: &str, managed_guild: &str) -> Actor {
    let id = random_id().to_string();
    let session_id = uuid::Uuid::new_v4().to_string();
    let csrf = uuid::Uuid::new_v4().to_string();
    state
        .app
        .sessions
        .save_session(
            &session_id,
            DashboardUser {
                id: id.clone(),
                username: name.to_owned(),
                global_name: None,
                avatar: None,
            },
            [GUILD, OTHER]
                .map(|guild| DashboardGuild {
                    id: guild.to_owned(),
                    name: format!("Fixture {guild}"),
                    icon: None,
                    owner: false,
                    permissions: if guild == managed_guild { "32" } else { "0" }.to_owned(),
                })
                .to_vec(),
            csrf.clone(),
            Timestamp::now() + days(1),
            None,
        )
        .await
        .unwrap();
    Actor {
        id,
        csrf,
        cookie: format!("rusty_discord_bot_session={session_id}"),
    }
}

struct Discord {
    manager: String,
    foreign_manager: String,
    editor: String,
    publisher: String,
    foreign_member: String,
    manager_active: AtomicBool,
    editor_in_first_guild: AtomicBool,
}

impl Discord {
    async fn permissions(
        State(discord): State<Arc<Self>>,
        Path((guild, user)): Path<(String, String)>,
    ) -> Json<Value> {
        let bits = if guild == GUILD
            && user == discord.manager
            && discord.manager_active.load(Ordering::SeqCst)
        {
            "32"
        } else if guild == OTHER && user == discord.foreign_manager {
            "8"
        } else {
            "0"
        };
        Json(json!({"permissions": bits}))
    }

    async fn member(
        State(discord): State<Arc<Self>>,
        Path((guild, user)): Path<(String, String)>,
    ) -> StatusCode {
        if (guild == OTHER && (user == discord.foreign_member || user == discord.editor))
            || (guild == GUILD
                && (user == discord.foreign_manager
                    || user == discord.publisher
                    || (user == discord.editor
                        && discord.editor_in_first_guild.load(Ordering::SeqCst))))
        {
            StatusCode::OK
        } else {
            StatusCode::NOT_FOUND
        }
    }
}

async fn listed_grant(
    web: &WebFixture,
    manager: &Actor,
    path: &str,
    user_id: &str,
) -> Option<Value> {
    let response = status(
        manager.request(web, Method::GET, &format!("{path}?limit=100")),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    let rows: Vec<Value> = response.json().await.unwrap();
    rows.into_iter().find(|row| row["user_id"] == user_id)
}

#[tokio::test]
async fn wiki_editor_grants_http_apply_and_revoke_edit_in_only_the_managed_guild() {
    let Some((pool, crypto)) = fixture().await else {
        return;
    };
    let (mut state, _) = test_web_state().await;
    state.app.storage = Storage::postgres_with_crypto(pool.clone(), Some(crypto));
    let alice = actor(&state, "Manager", GUILD).await;
    let bob = actor(&state, "Editor", "").await;
    let foreign = actor(&state, "Other manager", OTHER).await;
    let discord = Arc::new(Discord {
        manager: alice.id.clone(),
        foreign_manager: foreign.id.clone(),
        editor: bob.id.clone(),
        publisher: random_id().to_string(),
        foreign_member: random_id().to_string(),
        manager_active: AtomicBool::new(true),
        editor_in_first_guild: AtomicBool::new(true),
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = Arc::make_mut(&mut state.app.config);
    config.discord_token = format!("fixture-{}", uuid::Uuid::new_v4());
    config.discord_api_base_url = format!("http://{}", listener.local_addr().unwrap());
    assert!(!config.is_offline_mode());
    let mock = Router::new()
        .route(
            "/guilds/{guild}/permissions/member/{user}",
            get(Discord::permissions),
        )
        .route("/guilds/{guild}/members/{user}", get(Discord::member))
        .with_state(discord.clone());
    let upstream = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
    let web = start_web(state, alice, bob).await;
    let (manager, editor) = (&web.alice, &web.bob);

    sqlx::query(
        "INSERT INTO knowledge_editors (guild_id, user_id, permission, source_grant, source_granted_by_user_id)
         VALUES ($1, $2, 'edit', true, $3), ($4, $3, 'admin', false, NULL), ($4, $5, 'publish', false, NULL)",
    )
    .bind(OTHER)
    .bind(&editor.id)
    .bind(&foreign.id)
    .bind(GUILD)
    .bind(&discord.publisher)
    .execute(&pool)
    .await
    .unwrap();
    let first = format!("/api/guilds/{GUILD}/portal/knowledge-editors");
    let second = format!("/api/guilds/{OTHER}/portal/knowledge-editors");
    let first_revoke = format!("{first}/{}", editor.id);
    let second_revoke = format!("{second}/{}", editor.id);
    let slug = format!("wiki-editor-fixture-{}", uuid::Uuid::new_v4().simple());
    let draft_path = format!("/api/guilds/{GUILD}/portal/knowledge/{slug}");
    let other_draft_path = format!("/api/guilds/{OTHER}/portal/knowledge/{slug}");
    let public = format!("{}/api/v1/knowledge/pages/{slug}", web.base);
    let payload = json!({"user_id": editor.id});
    let draft = json!({"title": "Wiki grant fixture", "body": "Public Wiki text"});
    let entry = read(manager.request(&web, Method::PUT, &draft_path).json(&draft)).await;
    let publish = format!("{draft_path}/revisions/{}/publish", entry["draft_revision"]);
    let approved = read(
        manager
            .request(&web, Method::POST, &publish)
            .json(&json!({"expected_updated_at": entry["updated_at"]})),
    )
    .await;
    read(
        foreign
            .request(&web, Method::PUT, &other_draft_path)
            .json(&draft),
    )
    .await;

    status(
        web.client.get(format!("{}{first}", web.base)),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    status(
        web.client
            .post(format!("{}{first}", web.base))
            .header(header::COOKIE, &manager.cookie)
            .json(&payload),
        StatusCode::FORBIDDEN,
    )
    .await;
    status(
        manager.request(&web, Method::GET, &second),
        StatusCode::FORBIDDEN,
    )
    .await;
    status(
        manager.request(&web, Method::DELETE, &second_revoke),
        StatusCode::FORBIDDEN,
    )
    .await;
    status(
        foreign.request(&web, Method::GET, &first),
        StatusCode::FORBIDDEN,
    )
    .await;
    status(
        editor.request(&web, Method::GET, &draft_path),
        StatusCode::FORBIDDEN,
    )
    .await;
    assert_eq!(
        read(editor.request(&web, Method::GET, &other_draft_path)).await["can_publish"],
        false
    );
    assert!(
        listed_grant(&web, manager, &first, &editor.id)
            .await
            .is_none()
    );
    status(
        manager
            .request(&web, Method::POST, &first)
            .json(&json!({"user_id": editor.id, "permission": "publish"})),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    status(
        manager
            .request(&web, Method::POST, &first)
            .json(&json!({"user_id": "001"})),
        StatusCode::BAD_REQUEST,
    )
    .await;
    status(
        manager
            .request(&web, Method::POST, &first)
            .json(&json!({"user_id": discord.foreign_member})),
        StatusCode::FORBIDDEN,
    )
    .await;
    for protected in [&discord.publisher, &foreign.id] {
        status(
            manager
                .request(&web, Method::POST, &first)
                .json(&json!({"user_id": protected})),
            StatusCode::CONFLICT,
        )
        .await;
        status(
            manager.request(&web, Method::DELETE, &format!("{first}/{protected}")),
            StatusCode::CONFLICT,
        )
        .await;
    }

    let create = || {
        status(
            manager.request(&web, Method::POST, &first).json(&payload),
            StatusCode::NO_CONTENT,
        )
    };
    tokio::join!(create(), create());
    let listed = listed_grant(&web, manager, &first, &editor.id)
        .await
        .unwrap();
    assert_eq!(listed["source_grant"], false);
    assert_eq!(listed.as_object().unwrap().len(), 3);
    status(
        editor.request(&web, Method::GET, &first),
        StatusCode::FORBIDDEN,
    )
    .await;
    status(
        editor.request(&web, Method::POST, &first).json(&payload),
        StatusCode::FORBIDDEN,
    )
    .await;
    status(
        editor.request(&web, Method::DELETE, &first_revoke),
        StatusCode::FORBIDDEN,
    )
    .await;
    let update = json!({
        "title":"Editor draft", "body":"Private Wiki text", "expected_updated_at":approved["updated_at"],
    });
    let saved = read(editor.request(&web, Method::PUT, &draft_path).json(&update)).await;
    assert_eq!(saved["can_publish"], false);
    let expected = json!({"expected_updated_at": saved["updated_at"]});
    status(
        editor
            .request(
                &web,
                Method::POST,
                &format!("{draft_path}/revisions/{}/publish", saved["draft_revision"]),
            )
            .json(&expected),
        StatusCode::FORBIDDEN,
    )
    .await;
    status(
        editor
            .request(&web, Method::POST, &format!("{draft_path}/unpublish"))
            .json(&expected),
        StatusCode::FORBIDDEN,
    )
    .await;
    let snapshot = read(web.client.get(&public)).await;
    assert_eq!(snapshot["body"], "Public Wiki text");
    assert!(!snapshot.to_string().contains(&editor.id));

    discord.manager_active.store(false, Ordering::SeqCst);
    status(
        manager.request(&web, Method::GET, &first),
        StatusCode::FORBIDDEN,
    )
    .await;
    status(
        manager.request(&web, Method::DELETE, &first_revoke),
        StatusCode::FORBIDDEN,
    )
    .await;
    discord.manager_active.store(true, Ordering::SeqCst);
    status(
        web.client
            .delete(format!("{}{first_revoke}", web.base))
            .header(header::COOKIE, &manager.cookie),
        StatusCode::FORBIDDEN,
    )
    .await;
    discord.editor_in_first_guild.store(false, Ordering::SeqCst);
    for _ in 0..2 {
        status(
            manager.request(&web, Method::DELETE, &first_revoke),
            StatusCode::NO_CONTENT,
        )
        .await;
    }
    discord.editor_in_first_guild.store(true, Ordering::SeqCst);
    assert!(
        listed_grant(&web, manager, &first, &editor.id)
            .await
            .is_none()
    );
    status(
        editor.request(&web, Method::GET, &draft_path),
        StatusCode::FORBIDDEN,
    )
    .await;
    status(
        editor.request(&web, Method::PUT, &draft_path).json(&update),
        StatusCode::FORBIDDEN,
    )
    .await;
    assert_eq!(read(web.client.get(&public)).await, snapshot);

    let imported = listed_grant(&web, &foreign, &second, &editor.id)
        .await
        .unwrap();
    assert_eq!(imported["source_grant"], true);
    assert_eq!(imported.as_object().unwrap().len(), 3);
    status(
        foreign.request(&web, Method::POST, &second).json(&payload),
        StatusCode::NO_CONTENT,
    )
    .await;
    assert_eq!(
        listed_grant(&web, &foreign, &second, &editor.id).await,
        Some(imported)
    );
    status(
        foreign.request(&web, Method::DELETE, &second_revoke),
        StatusCode::CONFLICT,
    )
    .await;
    assert_eq!(
        read(editor.request(&web, Method::GET, &other_draft_path)).await["can_publish"],
        false
    );
    status(
        foreign.request(
            &web,
            Method::DELETE,
            &format!("{second_revoke}?confirm_import_seal=true"),
        ),
        StatusCode::NO_CONTENT,
    )
    .await;
    assert!(
        listed_grant(&web, &foreign, &second, &editor.id)
            .await
            .is_none()
    );
    status(
        editor.request(&web, Method::GET, &other_draft_path),
        StatusCode::FORBIDDEN,
    )
    .await;
    assert!(
        sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM public.noctis_etl_seal)")
            .fetch_one(&pool)
            .await
            .unwrap()
    );
    status(
        foreign.request(&web, Method::POST, &second).json(&payload),
        StatusCode::NO_CONTENT,
    )
    .await;
    let replaced = listed_grant(&web, &foreign, &second, &editor.id)
        .await
        .unwrap();
    assert_eq!(replaced["source_grant"], false);
    assert_eq!(
        read(editor.request(&web, Method::GET, &other_draft_path)).await["can_publish"],
        false
    );
    status(
        editor.request(&web, Method::GET, &draft_path),
        StatusCode::FORBIDDEN,
    )
    .await;
    status(
        foreign.request(&web, Method::DELETE, &second_revoke),
        StatusCode::NO_CONTENT,
    )
    .await;
    assert!(
        listed_grant(&web, &foreign, &second, &editor.id)
            .await
            .is_none()
    );
    status(
        editor.request(&web, Method::GET, &other_draft_path),
        StatusCode::FORBIDDEN,
    )
    .await;
    let audit: Vec<(String, String)> = sqlx::query_as(
        "SELECT guild_id, event_kind FROM knowledge_audit
         WHERE actor_user_id IN ($1, $2) AND event_kind IN ('editor_granted', 'editor_revoked')
         ORDER BY guild_id, event_kind",
    )
    .bind(&manager.id)
    .bind(&foreign.id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        audit,
        [
            (GUILD.to_owned(), "editor_granted".to_owned()),
            (GUILD.to_owned(), "editor_revoked".to_owned()),
            (OTHER.to_owned(), "editor_granted".to_owned()),
            (OTHER.to_owned(), "editor_revoked".to_owned()),
            (OTHER.to_owned(), "editor_revoked".to_owned()),
        ]
    );
    upstream.abort();
}
