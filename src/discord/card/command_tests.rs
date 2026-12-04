use std::path::Path;

use resvg::tiny_skia::{ColorU8, Pixmap};
use serde_json::{Value, json};
use serenity::all::{EventHandler, Message, Permissions};

use crate::{
    AppState,
    discord::{
        Handler, prefix,
        test_gateway::{
            self, APP_OWNER, CHANNEL, GUILD, GUILD_OWNER, Gateway, GuildUpload, OTHER_CHANNEL,
            OTHER_GUILD,
        },
    },
    policy::{CommandPolicyRule, PolicyEffect, PolicyResource},
    storage::UpdateModuleSettingsParams,
};

async fn enable_community(state: &AppState, guild: &str) {
    state
        .storage
        .update_module_settings_with_audit(UpdateModuleSettingsParams {
            guild_id: guild,
            module_id: "community",
            enabled: true,
            config: json!({}),
            actor_id: Some(GUILD_OWNER),
            audit_event: "synthetic_setup",
            audit_data: json!({}),
        })
        .await
        .unwrap();
}

fn split_bytes<'a>(input: &'a [u8], delimiter: &[u8]) -> (&'a [u8], &'a [u8]) {
    let index = input
        .windows(delimiter.len())
        .position(|window| window == delimiter)
        .expect("multipart delimiter");
    (&input[..index], &input[index + delimiter.len()..])
}

fn check_attachment(upload: &GuildUpload, channel: &str) -> Pixmap {
    assert_eq!(upload.channel_id, channel);
    let boundary = upload
        .content_type
        .strip_prefix("multipart/form-data; boundary=")
        .expect("Discord attachment boundary");
    let opening = format!("--{boundary}\r\n");
    let separator = format!("\r\n--{boundary}");
    let closing = b"--\r\n";
    let mut body = upload.body.strip_prefix(opening.as_bytes()).unwrap();
    let mut png = None;
    let mut payload = None;
    loop {
        let (headers, remaining) = split_bytes(body, b"\r\n\r\n");
        let (value, next) = split_bytes(remaining, separator.as_bytes());
        let headers = std::str::from_utf8(headers).unwrap();
        if headers.contains("name=\"files[0]\"; filename=\"card.png\"") {
            assert!(
                headers
                    .to_ascii_lowercase()
                    .contains("content-type: image/png")
            );
            assert!(value.starts_with(b"\x89PNG\r\n\x1a\n"));
            assert!(png.replace(Pixmap::decode_png(value).unwrap()).is_none());
        } else {
            assert!(headers.contains("name=\"payload_json\""), "{headers}");
            assert!(
                payload
                    .replace(serde_json::from_slice::<Value>(value).unwrap())
                    .is_none()
            );
        }
        if next == closing {
            break;
        }
        body = next.strip_prefix(b"\r\n").unwrap();
    }

    let payload = payload.expect("Discord attachment metadata");
    let attachments = payload["attachments"].as_array().expect("attachment list");
    assert_eq!(attachments.len(), 1);
    assert_eq!(attachments[0]["id"], 0);
    assert_eq!(attachments[0]["filename"], "card.png");
    for key in ["parse", "users", "roles"] {
        assert_eq!(payload["allowed_mentions"][key], json!([]));
    }
    let image = png.expect("Discord attachment bytes");
    assert_eq!((image.width(), image.height()), (640, 224));
    image
}

async fn check_private_reply(gateway: &Gateway, expected: &str) {
    let replies = gateway.discord.direct_messages.lock().await;
    let reply = replies.last().expect("private prefix reply");
    assert!(
        reply["content"].as_str().unwrap().contains(expected),
        "{reply}"
    );
    assert_eq!(reply["allowed_mentions"]["parse"], json!([]));
}

#[tokio::test]
async fn blessing_card_delivers_a_real_png_and_enforces_guild_scope() {
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts");
    let state = test_gateway::bootstrap(&scripts, None).await;
    let handler = Handler::new(state.clone());
    let gateway = Gateway::start().await;
    let send = Permissions::SEND_MESSAGES;
    let attach = send | Permissions::ATTACH_FILES;
    for guild in [GUILD, OTHER_GUILD] {
        gateway
            .discord
            .set_channel_permissions(guild, attach, attach)
            .await;
    }

    let prefix = |id, guild, input| {
        test_gateway::dispatch(&handler, &gateway.ctx, id, APP_OWNER, guild, input)
    };
    prefix("511", GUILD, "!card").await;
    assert!(gateway.discord.guild_uploads.lock().await.is_empty());

    prefix::set_enabled(&state.storage, GUILD, GUILD_OWNER, true)
        .await
        .unwrap();
    prefix("512", GUILD, "!card").await;
    check_private_reply(&gateway, "This module has been disabled").await;
    assert!(gateway.discord.guild_uploads.lock().await.is_empty());

    enable_community(&state, GUILD).await;
    prefix("513", GUILD, "!card <@330>").await;
    check_private_reply(&gateway, "Invalid command arguments").await;
    assert!(gateway.discord.guild_uploads.lock().await.is_empty());
    prefix("514", GUILD, "!card").await;
    prefix("515", OTHER_GUILD, "!card").await;

    let first = {
        let uploads = gateway.discord.guild_uploads.lock().await;
        assert_eq!(uploads.len(), 1);
        check_attachment(&uploads[0], CHANNEL)
    };
    assert_eq!(
        first.pixel(84, 112).unwrap().demultiply(),
        ColorU8::from_rgba(244, 198, 121, 255)
    );
    // The F in the fixture user's name has a short third row and a full top row.
    assert_eq!(
        first.pixel(181, 101).unwrap().demultiply(),
        ColorU8::from_rgba(255, 245, 218, 255)
    );
    assert_eq!(
        first.pixel(181, 107).unwrap().demultiply(),
        ColorU8::from_rgba(32, 27, 53, 255)
    );

    handler
        .interaction_create(
            gateway.ctx.clone(),
            test_gateway::interaction("516", GUILD, "blessing", Some("card"), vec![]),
        )
        .await;
    {
        let uploads = gateway.discord.guild_uploads.lock().await;
        assert_eq!(uploads.len(), 2);
        assert_eq!(check_attachment(&uploads[1], CHANNEL).data(), first.data());
    }

    prefix::set_enabled(&state.storage, OTHER_GUILD, GUILD_OWNER, true)
        .await
        .unwrap();
    enable_community(&state, OTHER_GUILD).await;
    for (id, actor, bot) in [("517", send, attach), ("518", attach, send)] {
        let dm_count = gateway.discord.direct_messages.lock().await.len();
        gateway
            .discord
            .set_channel_permissions(OTHER_GUILD, actor, bot)
            .await;
        prefix(id, OTHER_GUILD, "!card").await;
        check_private_reply(&gateway, "This action could not be completed.").await;
        assert_eq!(
            gateway.discord.direct_messages.lock().await.len(),
            dm_count + 1
        );
        assert_eq!(gateway.discord.guild_uploads.lock().await.len(), 2);
    }
    gateway
        .discord
        .set_channel_permissions(OTHER_GUILD, attach, attach)
        .await;

    // Even an event with a mismatched guild and channel must not upload.
    let mut message = test_gateway::message(OTHER_CHANNEL, APP_OWNER, "!card");
    message["id"] = json!("519");
    message["guild_id"] = json!(GUILD);
    handler
        .message(
            gateway.ctx.clone(),
            serde_json::from_value::<Message>(message).unwrap(),
        )
        .await;
    assert_eq!(gateway.discord.guild_uploads.lock().await.len(), 2);

    let deny = CommandPolicyRule::new_guild_rule(
        GUILD.into(),
        PolicyResource::Command {
            module_id: "community".into(),
            command_name: "card".into(),
        },
        PolicyEffect::Deny,
        0,
        GUILD_OWNER.into(),
    )
    .unwrap();
    state
        .storage
        .upsert_policy_rule(deny, Some(GUILD_OWNER))
        .await
        .unwrap();
    let dm_count = gateway.discord.direct_messages.lock().await.len();
    prefix("520", GUILD, "!card").await;
    assert_eq!(
        gateway.discord.direct_messages.lock().await.len(),
        dm_count + 1
    );
    assert_eq!(gateway.discord.guild_uploads.lock().await.len(), 2);

    prefix("521", OTHER_GUILD, "!card").await;
    {
        let uploads = gateway.discord.guild_uploads.lock().await;
        assert_eq!(uploads.len(), 3);
        assert_eq!(
            check_attachment(&uploads[2], OTHER_CHANNEL).data(),
            first.data()
        );
    }
    gateway.stop().await;
}
