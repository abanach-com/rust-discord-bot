use std::sync::Arc;

use axum::{
    Json, Router,
    body::Bytes,
    extract::{State, WebSocketUpgrade, ws::Message as WsMessage},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use serenity::all::{
    ClientBuilder, EventHandler, GatewayIntents, GuildCreateEvent, HttpBuilder, Ready, VoiceState,
    VoiceStateUpdateEvent,
};
use tokio::sync::{Mutex, oneshot};

use super::*;

struct OnReady(Mutex<Option<oneshot::Sender<Context>>>);

#[serenity::async_trait]
impl EventHandler for OnReady {
    async fn ready(&self, ctx: Context, _: Ready) {
        if let Some(first) = self.0.lock().await.take() {
            let _ = first.send(ctx);
        }
    }
}

fn user(id: &str) -> Value {
    json!({"id": id, "username": "Synthetic", "discriminator": "0", "bot": id == "9100"})
}

fn member(id: &str) -> Value {
    json!({"user": user(id), "roles": [], "joined_at": "2026-01-01T00:00:00Z",
           "deaf": false, "mute": false, "flags": 0})
}

fn voice(guild: &str, room: &str, actor: &str) -> Value {
    json!({"guild_id":guild,"channel_id":room,"user_id":actor,"member":member(actor),
           "session_id":"fixture_voice","deaf":false,"mute":false,"self_deaf":false,
           "self_mute":false,"self_video":false,"suppress":false})
}

fn guild(id: &str) -> Value {
    json!({
        "id": id, "name": "Synthetic guild", "owner_id": "9100", "roles": [],
        "emojis": [], "stickers": [], "features": [], "verification_level": 0,
        "default_message_notifications": 0, "explicit_content_filter": 0,
        "afk_timeout": 300, "system_channel_flags": 0, "preferred_locale": "en-US",
        "mfa_level": 0, "nsfw_level": 0, "premium_tier": 0,
        "premium_progress_bar_enabled": false, "large": false, "unavailable": false,
        "member_count": 2, "joined_at": "2026-01-01T00:00:00Z", "threads": [],
        "presences": [], "stage_instances": [], "guild_scheduled_events": [],
        "channels": [], "members": [], "voice_states": []
    })
}

fn channel(guild: &str, id: &str, body: &Value) -> Value {
    let name = body["name"].as_str().unwrap_or("Synthetic channel");
    let overwrites = body["permission_overwrites"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    json!({"guild_id":guild,"id":id,"type":2,"name":name,"permission_overwrites":overwrites})
}

fn message(room: &str) -> Value {
    json!({
        "id":"9300","channel_id":room,"author":user("9100"),"content":"",
        "timestamp":"2026-01-01T00:00:00Z","tts":false,"mention_everyone":false,"mentions":[],
        "mention_roles":[],"attachments":[],"embeds":[],"pinned":false,"type":0
    })
}

fn interaction(guild: &str, room: &str, data: Value, id: &str) -> ComponentInteraction {
    let mut origin = message(room);
    if data["component_type"] == 5 {
        origin["webhook_id"] = json!("9100");
        origin["application_id"] = json!("9100");
        origin["flags"] = json!(64);
    }
    serde_json::from_value(json!({
        "id":id,"application_id":"9100","data":data,"guild_id":guild,
        "channel_id":room,"member":member("9101"),"token":"fixture_interaction","version":1,
        "message":origin,"locale":"en-US","entitlements":[],"attachment_size_limit":1048576
    }))
    .unwrap()
}

type Calls = Arc<Mutex<Vec<(Method, String, Value)>>>;

#[derive(Clone)]
struct Mock {
    gateway_url: String,
    calls: Calls,
}

async fn rest(State(mock): State<Mock>, method: Method, uri: Uri, bytes: Bytes) -> Response {
    let path = uri.path().trim_start_matches("/api/v10");
    let body = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
    mock.calls
        .lock()
        .await
        .push((method.clone(), path.to_owned(), body.clone()));
    match (method, path) {
        (Method::GET, "/gateway" | "/gateway/bot") => Json(json!({
            "url": mock.gateway_url,"shards":1,
            "session_start_limit":{"total":1000,"remaining":999,"reset_after":14400000,"max_concurrency":1}
        })).into_response(),
        (Method::GET, "/users/@me") => Json(user("9100")).into_response(),
        (Method::GET, "/guilds/9001") => Json(guild("9001")).into_response(),
        (Method::GET, "/guilds/9002") => Json(guild("9002")).into_response(),
        (Method::GET, "/guilds/9001/members/9100" | "/guilds/9002/members/9100") => {
            Json(member("9100")).into_response()
        }
        (Method::GET, "/guilds/9001/members/9101" | "/guilds/9002/members/9101") => {
            Json(member("9101")).into_response()
        }
        (Method::GET, "/guilds/9001/members/9102" | "/guilds/9002/members/9102") => {
            Json(member("9102")).into_response()
        }
        (Method::PATCH, "/guilds/9001/members/9101") => Json(member("9101")).into_response(),
        (Method::GET, "/channels/9201") => Json(channel("9001", "9201", &body)).into_response(),
        (Method::GET | Method::PATCH, "/channels/9202") => {
            Json(channel("9001", "9202", &body)).into_response()
        }
        (Method::GET, "/channels/9203") => Json(channel("9002", "9203", &body)).into_response(),
        (Method::POST, "/guilds/9001/channels") => Json(channel("9001", "9202", &body)).into_response(),
        (Method::POST, "/channels/9202/messages")
        | (Method::PATCH, "/webhooks/9100/fixture_interaction/messages/@original") => {
            Json(message("9202")).into_response()
        }
        (Method::POST, "/channels/9203/messages") => StatusCode::BAD_GATEWAY.into_response(),
        (Method::POST, path) if path.starts_with("/interactions/") => StatusCode::NO_CONTENT.into_response(),
        (Method::PUT, "/channels/9202/voice-status") => StatusCode::NO_CONTENT.into_response(),
        _ => (StatusCode::NOT_FOUND, Json(json!({"code": 0, "message": path}))).into_response(),
    }
}

async fn gateway(upgrade: WebSocketUpgrade) -> Response {
    upgrade.on_upgrade(|mut socket| async move {
        let hello = json!({"op":10,"d":{"heartbeat_interval":45000}});
        socket
            .send(WsMessage::Text(hello.to_string().into()))
            .await
            .unwrap();
        while let Some(Ok(WsMessage::Text(raw))) = socket.recv().await {
            if serde_json::from_str::<Value>(&raw).unwrap()["op"] == 2 {
                let ready = json!({"op":0,"s":1,"t":"READY","d":{
                    "v":10,"user":user("9100"),"guilds":[],"session_id":"fixture",
                    "resume_gateway_url":"ws://127.0.0.1",
                    "application":{"id":"9100","flags":0}
                }});
                socket
                    .send(WsMessage::Text(ready.to_string().into()))
                    .await
                    .unwrap();
                break;
            }
        }
        while socket.recv().await.is_some() {}
    })
}

fn update_voice(ctx: &Context, value: Value) -> VoiceState {
    let mut event = serde_json::from_value::<VoiceStateUpdateEvent>(value).unwrap();
    ctx.cache.update(&mut event);
    event.voice_state
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL fixture"]
async fn m05_monitor_tempvoice_discord_entries_scope_transfer_and_restore_the_panel_once() {
    use crate::discord::tempvoice;

    let db = crate::arpg::monitor_fixture().await;
    sqlx::raw_sql(
        "INSERT INTO temp_voice_creators (guild_id,channel_id,legacy_id,config) VALUES
            ('9001','9201',NULL,'{\"owner_native_admin\":true}'),
            ('9002','9204',9024,'{\"restore_imported_controls\":true}');
         INSERT INTO temp_voice_channels (guild_id,channel_id,creator_channel_id,owner_user_id,name)
            VALUES ('9002','9203','9204','9103','Other guild room');",
    )
    .execute(&db)
    .await
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let calls = Calls::default();
    let router = Router::new()
        .route("/ws", get(gateway))
        .fallback(rest)
        .with_state(Mock {
            gateway_url: format!("ws://{address}/ws"),
            calls: calls.clone(),
        });
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let (sender, ready) = oneshot::channel();
    let http = HttpBuilder::new("fixture")
        .proxy(format!("http://{address}"))
        .ratelimiter_disabled(true)
        .build();
    let mut client = ClientBuilder::new_with_http(
        http,
        GatewayIntents::GUILDS | GatewayIntents::GUILD_VOICE_STATES,
    )
    .application_id(serenity::all::ApplicationId::new(9100))
    .event_handler(OnReady(Mutex::new(Some(sender))))
    .await
    .unwrap();
    let shard = client.shard_manager.clone();
    let client = tokio::spawn(async move { client.start().await.unwrap() });
    let ctx = tokio::time::timeout(std::time::Duration::from_secs(8), ready)
        .await
        .unwrap()
        .unwrap();
    for guild_id in ["9001", "9002"] {
        let mut event = serde_json::from_value::<GuildCreateEvent>(guild(guild_id)).unwrap();
        ctx.cache.update(&mut event);
    }

    let first = GuildId::new(9001);
    let other = GuildId::new(9002);
    let incoming = update_voice(&ctx, voice("9001", "9201", "9101"));
    tempvoice::voice_changed(&ctx, &db, first, &incoming)
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_as::<_, (String, String)>(
            "SELECT owner_user_id, settings->>'controls_message_id' FROM temp_voice_channels
             WHERE guild_id = '9001' AND channel_id = '9202'",
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        ("9101".into(), "9300".into())
    );
    for (guild, room) in [("9001", "9202"), ("9002", "9203")] {
        for occupant in ["9101", "9102"] {
            update_voice(&ctx, voice(guild, room, occupant));
        }
    }
    let click = json!({"custom_id":TRANSFER,"component_type":2});
    let select = |owner: &str| json!({"custom_id":format!("{PICK}{owner}"),"component_type":5,"values":["9102"]});
    for (guild, room, owner, picker_id, select_id) in [
        ("9002", "9203", "9103", "9401", "9402"),
        ("9001", "9202", "9101", "9403", "9404"),
    ] {
        tempvoice::component(
            &ctx,
            &db,
            &interaction(guild, room, click.clone(), picker_id),
        )
        .await
        .unwrap();
        tempvoice::component(
            &ctx,
            &db,
            &interaction(guild, room, select(owner), select_id),
        )
        .await
        .unwrap();
    }
    let imported_join = update_voice(&ctx, voice("9002", "9203", "9103"));
    assert!(
        tempvoice::voice_changed(&ctx, &db, other, &imported_join)
            .await
            .is_err()
    );
    db.close().await;
    let restarted = crate::arpg::monitor_fixture().await;
    tempvoice::voice_changed(&ctx, &restarted, other, &imported_join)
        .await
        .unwrap();
    let owners: Vec<String> = sqlx::query_scalar(
        "SELECT owner_user_id FROM temp_voice_channels WHERE guild_id IN ('9001','9002') ORDER BY guild_id",
    ).fetch_all(&restarted).await.unwrap();
    assert_eq!(owners, ["9102", "9103"]);
    let calls = calls.lock().await;
    assert!(
        calls
            .iter()
            .any(|(method, path, body)| *method == Method::PATCH
                && path == "/guilds/9001/members/9101"
                && body["channel_id"] == "9202")
    );
    assert!(calls.iter().any(|(_, path, body)| path
        == "/interactions/9403/fixture_interaction/callback"
        && body["data"]["components"][0]["components"][0]["custom_id"] == format!("{PICK}9101")));
    assert!(calls.iter().any(|(_, path, body)| path
        == "/interactions/9401/fixture_interaction/callback"
        && body["data"]["components"].is_null()));
    assert!(
        calls
            .iter()
            .any(|(_, path, body)| path.ends_with("/@original")
                && body["content"] == "You do not have permission to transfer this room.")
    );
    assert!(calls.iter().any(|(_, path, body)| path == "/channels/9202"
        && body["permission_overwrites"].as_array().is_some_and(
            |overwrites| overwrites.iter().any(|entry| {
                entry["id"] == "9102"
                    && entry["allow"]
                        .as_str()
                        .and_then(|value| value.parse::<u64>().ok())
                        .is_some_and(|bits| bits & Permissions::MANAGE_CHANNELS.bits() != 0)
            }) && !overwrites.iter().any(|entry| entry["id"] == "9101")
        )));
    assert!(
        !calls
            .iter()
            .any(|(method, path, _)| *method == Method::PATCH && path == "/channels/9203")
    );
    assert_eq!(
        calls
            .iter()
            .filter(|(_, path, _)| path == "/channels/9203/messages")
            .count(),
        1
    );
    drop(calls);
    shard.shutdown_all().await;
    client.abort();
    server.abort();
}
