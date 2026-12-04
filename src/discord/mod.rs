pub mod afk;
pub mod birthdays;
pub(crate) mod commands;
pub mod companion;
pub mod components;
mod custom_commands;
mod daily_blessing;
pub mod delete_queue;
mod poe_commands;
mod prefix;
mod tempvoice_commands;
pub use delete_queue::{DeleteCoordinator, DeleteOutcome, DeleteRequest, run_delete_queue_janitor};
mod card;
pub mod economy;
pub mod event_voice;
pub mod events;
pub mod executor;
pub mod giveaway;
pub mod handler;
mod host_actions;
mod modmail;
pub use handler::Handler;
pub mod moderation_cases;
pub mod music;
mod noctis_catalog;
pub(crate) mod noctis_community;
mod noctis_modmail;
pub mod noctis_recurring;
mod noctis_tiers;
mod noctis_xp;
pub(crate) mod operator;
mod probot_log;
pub mod progression;
pub mod quotes;
pub mod reaction_roles;
pub mod scheduler;
pub mod starboard;
pub mod sticky;
pub use sticky::{StickyCoordinator, StickyRefresh};
pub mod tags;
mod tempvoice;
mod tempvoice_acl;
#[cfg(test)]
mod test_gateway;
pub mod tickets;

/// Validates whether a Discord channel type can accept direct text message creation.
/// Rejects categories, forum parents, media channels, and directories.
pub fn ensure_send_message_channel_type(kind: serenity::all::ChannelType) -> Result<()> {
    match kind {
        serenity::all::ChannelType::Category => {
            anyhow::bail!("channel categories cannot be the target of messages");
        }
        serenity::all::ChannelType::Forum => {
            anyhow::bail!(
                "forum channels do not accept direct messages; create a thread or post instead"
            );
        }
        serenity::all::ChannelType::Directory | serenity::all::ChannelType::Unknown(16) => {
            anyhow::bail!("media and directory channels cannot be the target of messages");
        }
        _ => Ok(()),
    }
}

use std::sync::Arc;

use anyhow::Result;
use serenity::all::{ApplicationId, ClientBuilder, GatewayIntents, Http};
use songbird::SerenityInit;

use crate::AppState;

pub async fn run(state: AppState) -> Result<()> {
    let (_tx, rx) = tokio::sync::broadcast::channel(1);
    run_with_shutdown(state, rx).await
}

pub async fn run_with_shutdown(
    state: AppState,
    mut shutdown_rx: tokio::sync::broadcast::Receiver<()>,
) -> Result<()> {
    if state.config.is_offline_mode() {
        tracing::warn!("offline/mock test mode active: skipping live Discord Gateway connection");
        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_secs(86400 * 365)) => {}
            _ = shutdown_rx.recv() => {
                tracing::info!("offline discord worker received shutdown signal");
            }
        }
        return Ok(());
    }

    let http = Http::new(&state.config.discord_token);
    run_online(state, shutdown_rx, http).await
}

async fn run_online(
    state: AppState,
    mut shutdown_rx: tokio::sync::broadcast::Receiver<()>,
    http: Http,
) -> Result<()> {
    let intents = GatewayIntents::GUILDS
        | GatewayIntents::GUILD_MESSAGES
        | GatewayIntents::DIRECT_MESSAGES
        | GatewayIntents::GUILD_MESSAGE_REACTIONS
        | GatewayIntents::GUILD_MEMBERS
        | GatewayIntents::GUILD_MODERATION
        | GatewayIntents::GUILD_VOICE_STATES
        | GatewayIntents::MESSAGE_CONTENT;

    let noctis = noctis_community::migration_pool(&state.storage).await?;
    let community_enabled = noctis.is_some();
    let (noctis_shutdown, noctis_rx) = tokio::sync::watch::channel(false);
    let handler = handler::Handler::new(state.clone()).with_noctis(noctis, noctis_rx);
    let mut client = ClientBuilder::new_with_http(http, intents)
        .application_id(ApplicationId::new(state.config.discord_application_id))
        .event_handler(handler)
        .register_songbird()
        .await?;

    let market_worker = tokio::spawn(
        crate::integrations::providers::gaming_hub::market::run_worker(
            state.clone(),
            Arc::clone(&client.http),
            shutdown_rx.resubscribe(),
        ),
    );

    let scheduler_worker = tokio::spawn(crate::scheduler::run_worker(
        Arc::clone(&client.http),
        state.clone(),
    ));

    let giveaway_worker = tokio::spawn(giveaway::run_giveaway_worker(
        Arc::clone(&client.http),
        state.clone(),
    ));

    let recurring_worker = state.config.discord_dev_guild_id.is_none().then(|| {
        let cache = Arc::clone(&client.cache);
        let http = Arc::clone(&client.http);
        let shards = Arc::clone(&client.shard_manager);
        let storage = state.storage.clone();
        let shutdown = shutdown_rx.resubscribe();
        tokio::spawn(async move {
            let community = community_enabled
                .then(|| noctis_recurring::CommunityDiscord::new(&cache, &http, &shards));
            crate::scheduler::recurring::run_live_worker(storage, community, shutdown).await;
        })
    });

    let shard_manager = Arc::clone(&client.shard_manager);
    tokio::spawn(async move {
        let _ = shutdown_rx.recv().await;
        tracing::info!("discord client received shutdown signal, shutting down shards");
        shard_manager.shutdown_all().await;
    });

    let client_result = client.start_autosharded().await;
    let _ = noctis_shutdown.send(true);
    if let Some(worker) = recurring_worker {
        worker.abort();
        let _ = worker.await;
    }
    market_worker.abort();
    let _ = market_worker.await;
    scheduler_worker.abort();
    giveaway_worker.abort();
    client_result?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serenity::all::ChannelType;

    #[tokio::test]
    async fn discord_worker_registers_and_answers_lua_ping_over_loopback() {
        use std::{path::Path, time::Duration};

        let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts");
        let state = test_gateway::bootstrap(&scripts, None).await;
        let (mock, server) = test_gateway::Discord::start(true).await;
        let (shutdown, receiver) = tokio::sync::broadcast::channel(1);
        let worker = tokio::spawn(run_online(state.clone(), receiver, mock.http()));

        let result = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Some(reply) = mock.interaction_messages.lock().await.first().cloned() {
                    break reply;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
        let _ = shutdown.send(());
        tokio::time::timeout(Duration::from_secs(10), worker)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        server.abort();

        let reply = result.expect("local gateway delivered no Lua command reply");
        assert_eq!(
            reply["content"],
            "Pong. Rust core and Lua sandbox are operating normally."
        );
        assert_eq!(reply["flags"].as_u64().unwrap() & 64, 64);
        assert!(
            state
                .is_gateway_ready
                .load(std::sync::atomic::Ordering::SeqCst)
        );
    }

    #[test]
    fn test_ensure_send_message_channel_type_issue_388() {
        // Allowed channel types for direct message creation
        assert!(ensure_send_message_channel_type(ChannelType::Text).is_ok());
        assert!(ensure_send_message_channel_type(ChannelType::Voice).is_ok());
        assert!(ensure_send_message_channel_type(ChannelType::News).is_ok());
        assert!(ensure_send_message_channel_type(ChannelType::Stage).is_ok());
        assert!(ensure_send_message_channel_type(ChannelType::PublicThread).is_ok());
        assert!(ensure_send_message_channel_type(ChannelType::PrivateThread).is_ok());
        assert!(ensure_send_message_channel_type(ChannelType::NewsThread).is_ok());

        // Disallowed channel types for direct message creation
        let err_cat = ensure_send_message_channel_type(ChannelType::Category).unwrap_err();
        assert!(
            err_cat
                .to_string()
                .contains("channel categories cannot be the target of messages")
        );

        let err_forum = ensure_send_message_channel_type(ChannelType::Forum).unwrap_err();
        assert!(
            err_forum
                .to_string()
                .contains("forum channels do not accept direct messages")
        );

        let err_dir = ensure_send_message_channel_type(ChannelType::Directory).unwrap_err();
        assert!(
            err_dir
                .to_string()
                .contains("media and directory channels cannot be the target of messages")
        );

        let err_media = ensure_send_message_channel_type(ChannelType::Unknown(16)).unwrap_err();
        assert!(
            err_media
                .to_string()
                .contains("media and directory channels cannot be the target of messages")
        );
    }
}
