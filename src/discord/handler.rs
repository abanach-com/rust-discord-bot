use crate::datetime::Timestamp;
use jiff::SignedDuration;
use std::sync::atomic::{AtomicBool, Ordering};

use std::time::{Duration, Instant};

use dashmap::DashMap;

use serde_json::{Map, Value, json};

use serenity::{
    all::{
        ChannelId, CommandDataOption, CommandDataOptionValue, CommandInteraction, GuildChannel,
        GuildId, Interaction, Member, Message, MessageId, MessageUpdateEvent, PartialGuildChannel,
        Permissions, Reaction, Ready, User, UserId, VoiceState,
    },
    async_trait,
    builder::{CreateAllowedMentions, CreateInteractionResponse, CreateInteractionResponseMessage},
    client::{Context, EventHandler},
};

use crate::{
    AppState,
    lua::{
        LuaAction, LuaCommandDefinition, LuaCommandRoute, LuaEngineError, LuaEventContext,
        LuaExecutionContext,
    },
};

use super::{
    commands,
    executor::{self, ActionOrigin},
    operator, prefix,
};

use crate::discord::{noctis_community, probot_log, tempvoice};

pub struct Handler {
    state: AppState,

    commands_registered: AtomicBool,

    recent_joins: DashMap<GuildId, Vec<Instant>>,
    noctis: Option<noctis_community::Runtime>,
}

impl Handler {
    pub fn new(state: AppState) -> Self {
        Self {
            state,

            commands_registered: AtomicBool::new(false),

            recent_joins: DashMap::new(),
            noctis: None,
        }
    }

    pub(super) fn with_noctis(
        mut self,
        pool: Option<sqlx::PgPool>,
        shutdown: tokio::sync::watch::Receiver<bool>,
    ) -> Self {
        self.noctis = pool.map(|pool| {
            noctis_community::Runtime::new(
                pool,
                shutdown,
                self.state.config.discord_dev_guild_id.map(GuildId::new),
            )
        });
        self
    }

    fn noctis_pool(&self, guild: GuildId) -> Option<&sqlx::PgPool> {
        self.noctis
            .as_ref()
            .filter(|runtime| runtime.allows(guild))
            .map(|runtime| &runtime.pool)
    }
}

#[async_trait]

impl EventHandler for Handler {
    async fn ready(&self, ctx: Context, ready: Ready) {
        self.state.is_gateway_ready.store(true, Ordering::SeqCst);
        if let Some(runtime) = &self.noctis {
            runtime.start(&ctx);
        }

        self.state
            .metrics
            .discord_events_total
            .fetch_add(1, Ordering::Relaxed);

        tracing::info!(

            user = %ready.user.name,

            guilds = ready.guilds.len(),

            "Discord gateway is ready"

        );

        if !self.commands_registered.swap(true, Ordering::AcqRel)
            && let Err(error) = commands::register(&ctx, &self.state).await
        {
            self.commands_registered.store(false, Ordering::Release);

            tracing::error!(?error, "failed to register application commands");
        }

        // Reconcile pending stuck softbans (#50)

        let state = self.state.clone();

        let http = ctx.http.clone();

        tokio::spawn(async move {
            let pending_banned = state
                .storage
                .list_pending_moderation_intents("softban", "banned")
                .await
                .unwrap_or_default();

            let pending_failed = state
                .storage
                .list_pending_moderation_intents("softban", "unban_failed")
                .await
                .unwrap_or_default();

            for intent in pending_banned.into_iter().chain(pending_failed) {
                if let (Ok(guild_num), Ok(user_num)) = (
                    intent.guild_id.parse::<u64>(),
                    intent.user_id.parse::<u64>(),
                ) {
                    let g_id = GuildId::new(guild_num);

                    let u_id = UserId::new(user_num);

                    match g_id.unban(&http, u_id).await {
                        Ok(()) => {
                            let _ = state
                                .storage
                                .update_moderation_intent_step(intent.id, "completed", None)
                                .await;

                            tracing::info!(

                                intent_id = %intent.id,

                                guild_id = %intent.guild_id,

                                user_id = %intent.user_id,

                                "Stuck softban reconciled: user unbanned successfully"

                            );
                        }

                        Err(err) => {
                            let _ = state
                                .storage
                                .update_moderation_intent_step(
                                    intent.id,
                                    "unban_failed",
                                    Some(&err.to_string()),
                                )
                                .await;

                            tracing::warn!(

                                intent_id = %intent.id,

                                guild_id = %intent.guild_id,

                                user_id = %intent.user_id,

                                ?err,

                                "Failed to reconcile stuck softban during startup"

                            );
                        }
                    }
                }
            }
        });

        // Companion channel reconciliation is deferred to `guild_create` once full guild
        // voice states are reliably populated in cache, preventing premature lease revoking (#161, #263).
    }

    async fn guild_create(&self, ctx: Context, guild: serenity::all::Guild, _is_new: Option<bool>) {
        let guild_id_str = guild.id.to_string();
        let now = Timestamp::now();

        // 1. Reconcile emojis (Issue #201: cold-start deactivates emojis removed offline)
        let emoji_items: Vec<crate::asset_analytics::AssetInventoryItem> = guild
            .emojis
            .values()
            .map(|e| crate::asset_analytics::AssetInventoryItem {
                guild_id: guild_id_str.clone(),
                asset_kind: "emoji".to_string(),
                asset_id: e.id.to_string(),
                name: Some(e.name.clone()),
                animated: e.animated,
                is_guild_owned: Some(true),
                is_active: true,
                first_seen_at: now,
                last_seen_at: now,
            })
            .collect();
        let emoji_ids: Vec<String> = emoji_items.iter().map(|i| i.asset_id.clone()).collect();
        self.state.asset_analytics.sync_active_assets(
            &guild_id_str,
            crate::asset_analytics::AssetKind::Emoji,
            &emoji_ids,
        );
        let _ = self
            .state
            .storage
            .reconcile_guild_inventory(
                &guild_id_str,
                crate::asset_analytics::AssetKind::Emoji,
                &emoji_items,
            )
            .await;

        // 2. Reconcile stickers
        let sticker_items: Vec<crate::asset_analytics::AssetInventoryItem> = guild
            .stickers
            .values()
            .map(|s| crate::asset_analytics::AssetInventoryItem {
                guild_id: guild_id_str.clone(),
                asset_kind: "sticker".to_string(),
                asset_id: s.id.to_string(),
                name: Some(s.name.clone()),
                animated: s.format_type != serenity::all::StickerFormatType::Png,
                is_guild_owned: Some(true),
                is_active: true,
                first_seen_at: now,
                last_seen_at: now,
            })
            .collect();
        let sticker_ids: Vec<String> = sticker_items.iter().map(|i| i.asset_id.clone()).collect();
        self.state.asset_analytics.sync_active_assets(
            &guild_id_str,
            crate::asset_analytics::AssetKind::Sticker,
            &sticker_ids,
        );
        let _ = self
            .state
            .storage
            .reconcile_guild_inventory(
                &guild_id_str,
                crate::asset_analytics::AssetKind::Sticker,
                &sticker_items,
            )
            .await;

        // 3. Reconcile voice companion channels with reliable guild voice states (#161, #263)
        let companion_state = self.state.clone();
        let companion_ctx = ctx.clone();
        let companion_gid = guild.id;
        let voice_states = guild.voice_states.clone();
        tokio::spawn(async move {
            if let Err(e) =
                crate::discord::companion::reconcile_guild_companion_channels_with_voice_states(
                    &companion_ctx,
                    &companion_state,
                    companion_gid,
                    voice_states,
                )
                .await
            {
                tracing::warn!(
                    guild_id = %companion_gid,
                    ?e,
                    "Failed companion channel reconciliation on guild create"
                );
            }
        });
    }

    async fn guild_emojis_update(
        &self,
        _ctx: Context,
        guild_id: GuildId,
        current_state: std::collections::HashMap<serenity::all::EmojiId, serenity::all::Emoji>,
    ) {
        let guild_id_str = guild_id.to_string();
        let now = Timestamp::now();
        let emoji_items: Vec<crate::asset_analytics::AssetInventoryItem> = current_state
            .values()
            .map(|e| crate::asset_analytics::AssetInventoryItem {
                guild_id: guild_id_str.clone(),
                asset_kind: "emoji".to_string(),
                asset_id: e.id.to_string(),
                name: Some(e.name.clone()),
                animated: e.animated,
                is_guild_owned: Some(true),
                is_active: true,
                first_seen_at: now,
                last_seen_at: now,
            })
            .collect();
        let emoji_ids: Vec<String> = emoji_items.iter().map(|i| i.asset_id.clone()).collect();
        self.state.asset_analytics.sync_active_assets(
            &guild_id_str,
            crate::asset_analytics::AssetKind::Emoji,
            &emoji_ids,
        );
        let _ = self
            .state
            .storage
            .reconcile_guild_inventory(
                &guild_id_str,
                crate::asset_analytics::AssetKind::Emoji,
                &emoji_items,
            )
            .await;
    }

    async fn guild_stickers_update(
        &self,
        _ctx: Context,
        guild_id: GuildId,
        current_state: std::collections::HashMap<serenity::all::StickerId, serenity::all::Sticker>,
    ) {
        let guild_id_str = guild_id.to_string();
        let now = Timestamp::now();
        let sticker_items: Vec<crate::asset_analytics::AssetInventoryItem> = current_state
            .values()
            .map(|s| crate::asset_analytics::AssetInventoryItem {
                guild_id: guild_id_str.clone(),
                asset_kind: "sticker".to_string(),
                asset_id: s.id.to_string(),
                name: Some(s.name.clone()),
                animated: s.format_type != serenity::all::StickerFormatType::Png,
                is_guild_owned: Some(true),
                is_active: true,
                first_seen_at: now,
                last_seen_at: now,
            })
            .collect();
        let sticker_ids: Vec<String> = sticker_items.iter().map(|i| i.asset_id.clone()).collect();
        self.state.asset_analytics.sync_active_assets(
            &guild_id_str,
            crate::asset_analytics::AssetKind::Sticker,
            &sticker_ids,
        );
        let _ = self
            .state
            .storage
            .reconcile_guild_inventory(
                &guild_id_str,
                crate::asset_analytics::AssetKind::Sticker,
                &sticker_items,
            )
            .await;
    }

    async fn interaction_create(&self, ctx: Context, interaction: Interaction) {
        self.state
            .metrics
            .discord_events_total
            .fetch_add(1, Ordering::Relaxed);

        if let Interaction::Component(component) = &interaction
            && tempvoice::handles_component(component)
            && let Some(guild) = component.guild_id
            && let Some(pool) = self.noctis_pool(guild)
        {
            noctis_community::warn_if_failed(
                tempvoice::component(&ctx, pool, component),
                "tempvoice_component",
            )
            .await;
            return;
        }

        let Interaction::Command(command) = interaction else {
            return;
        };
        if let Some(dev_guild) = self.state.config.discord_dev_guild_id
            && command.guild_id.map(GuildId::get) != Some(dev_guild)
        {
            return;
        }

        if let Err(error) = handle_command(&ctx, &self.state, &command).await {
            self.state
                .metrics
                .lua_command_errors_total
                .fetch_add(1, Ordering::Relaxed);

            tracing::error!(

                command = %command.data.name,

                user_id = %command.user.id,

                ?error,

                "failed to handle application command"

            );

            let _ = respond_ephemeral(
                &ctx,
                &command,
                &crate::translations::t(&command.locale, "system.internal_error"),
            )
            .await;
        }
    }

    async fn message(&self, ctx: Context, message: Message) {
        self.state
            .metrics
            .discord_events_total
            .fetch_add(1, Ordering::Relaxed);

        if message.author.bot || message.webhook_id.is_some() {
            return;
        }

        if let Some(runtime) = &self.noctis
            && message.guild_id.is_none()
        {
            match super::noctis_modmail::handle_dm(&ctx, &self.state, &runtime.pool, &message).await
            {
                Ok(true) => return,
                Ok(false) => {}
                Err(_) => {
                    tracing::warn!("Imported Modmail could not relay DM");
                    return;
                }
            }
        }

        if let Some(guild_id) = message.guild_id
            && let Some(pool) = self.noctis_pool(guild_id)
        {
            match super::noctis_modmail::handle_staff(&ctx, &self.state, pool, guild_id, &message)
                .await
            {
                Ok(true) => return,
                Ok(false) => {}
                Err(_) => {
                    tracing::warn!("Imported Modmail staff operation failed");
                    return;
                }
            }
        }

        let Some(guild_id) = message.guild_id else {
            if super::modmail::handle_dm(&ctx, &self.state, &message)
                .await
                .is_err()
            {
                tracing::warn!("Modmail DM could not be relayed");
            }
            return;
        };

        if message.content.starts_with('!')
            && let Err(error) = prefix::handle(
                &ctx,
                &self.state,
                &message,
                guild_id,
                self.noctis_pool(guild_id),
            )
            .await
        {
            tracing::warn!(?error, "Prefix command could not be handled");
        }

        self.state.sticky_coordinator.enqueue_refresh(
            ctx.http.clone(),
            guild_id,
            message.channel_id,
            message.id,
        );

        if let Some(pool) = self.noctis_pool(guild_id) {
            noctis_community::warn_if_failed(
                probot_log::archive_message(pool, guild_id, &message),
                "probot_archive_message",
            )
            .await;
        }

        let stickers: Vec<crate::asset_analytics::ParsedSticker> = message
            .sticker_items
            .iter()
            .map(|item| crate::asset_analytics::ParsedSticker {
                id: item.id.to_string(),
                name: item.name.clone(),
                animated: item.format_type != serenity::all::StickerFormatType::Png,
            })
            .collect();

        let (guild_emojis, guild_stickers) = match ctx.cache.guild(guild_id) {
            Some(g) => {
                let emojis: Vec<String> = g.emojis.keys().map(|id| id.to_string()).collect();
                let stickers: Vec<String> = g.stickers.keys().map(|id| id.to_string()).collect();
                (Some(emojis), Some(stickers))
            }
            None => (None, None),
        };

        self.state.asset_analytics.record_message(
            &guild_id.to_string(),
            &message.id.to_string(),
            &message.content,
            &stickers,
            guild_emojis.as_deref(),
            guild_stickers.as_deref(),
        );

        let event = LuaEventContext {
            name: "message_create".to_owned(),

            guild_id: Some(guild_id.get().to_string()),

            channel_id: Some(message.channel_id.get().to_string()),

            actor_id: Some(message.author.id.get().to_string()),

            data: json!({

                "message_id": message.id,

                "content": message.content,

                "author": {

                    "id": message.author.id,

                    "name": message.author.name,

                    "global_name": message.author.global_name,

                },

                "mentions": message.mentions.iter().map(|user| user.id).collect::<Vec<_>>(),

                "mention_roles": message.mention_roles.iter().map(|role| role.get().to_string()).collect::<Vec<_>>(),

                "mention_everyone": message.mention_everyone,

                "attachments": message.attachments.iter().map(|attachment| {

                    json!({

                        "id": attachment.id,

                        "filename": attachment.filename,

                        "size": attachment.size,

                        "content_type": attachment.content_type,

                        "url": attachment.url,

                    })

                }).collect::<Vec<_>>(),

            }),

            config: Value::Null,
        };

        run_event(
            &ctx,
            &self.state,
            "message_create",
            event,
            Some(guild_id),
            Some(message.channel_id),
            Some(message.author.id),
        )
        .await;

        if let Some(pool) = self.noctis_pool(guild_id) {
            noctis_community::warn_if_failed(
                super::custom_commands::respond_to_text(&ctx, pool, guild_id, &message),
                "custom_command",
            )
            .await;
        }

        let is_definitely_non_thread = ctx
            .cache
            .guild(guild_id)
            .and_then(|guild| {
                guild
                    .channels
                    .get(&message.channel_id)
                    .map(|channel| !is_thread_channel_type(channel.kind))
            })
            .unwrap_or(false);

        if !is_definitely_non_thread {
            let guild_id_str = guild_id.get().to_string();
            let channel_id_str = message.channel_id.get().to_string();
            let author_id_str = message.author.id.get().to_string();
            let member_roles: Vec<String> = message
                .member
                .as_ref()
                .map(|m| m.roles.iter().map(|r| r.to_string()).collect())
                .unwrap_or_default();

            let storage = self.state.storage.clone();
            tokio::spawn(async move {
                if let Ok(Some(session)) = storage
                    .get_help_forum_session(&guild_id_str, &channel_id_str)
                    .await
                    && session.status == "open"
                {
                    let is_helper = if let Ok(Some(cfg)) = storage
                        .get_help_forum_config(&guild_id_str, &session.forum_channel_id)
                        .await
                    {
                        cfg.helper_role_ids
                            .0
                            .iter()
                            .any(|r| member_roles.iter().any(|mr| mr == r))
                    } else {
                        false
                    };
                    let _ = storage
                        .record_help_forum_activity(
                            &guild_id_str,
                            &channel_id_str,
                            &author_id_str,
                            is_helper,
                        )
                        .await;
                }
            });
        }
    }

    async fn message_update(
        &self,

        ctx: Context,

        _old_if_available: Option<Message>,

        new: Option<Message>,

        event: MessageUpdateEvent,
    ) {
        self.state
            .metrics
            .discord_events_total
            .fetch_add(1, Ordering::Relaxed);

        let author = event
            .author
            .as_ref()
            .or_else(|| new.as_ref().map(|m| &m.author));

        let Some(author) = author else {
            self.state
                .metrics
                .message_updates_unknown_author_total
                .fetch_add(1, Ordering::Relaxed);
            tracing::debug!(
                message_id = %event.id,
                "skipping message_update with unknown author to prevent unverified moderation actions"
            );
            return;
        };

        if author.bot {
            return;
        }

        let guild_id = event
            .guild_id
            .or_else(|| new.as_ref().and_then(|m| m.guild_id));

        let Some(guild_id) = guild_id else {
            return;
        };

        let content = event
            .content
            .as_ref()
            .or_else(|| new.as_ref().map(|m| &m.content));

        let Some(content) = content else {
            return;
        };

        let content_changed = match &event.content {
            Some(new_content) => {
                if let Some(ref old_msg) = _old_if_available {
                    old_msg.content != *new_content
                } else {
                    true
                }
            }
            None => false,
        };

        let attachments_changed = match &event.attachments {
            Some(new_atts) => {
                if let Some(ref old_msg) = _old_if_available {
                    old_msg.attachments.len() != new_atts.len()
                        || old_msg
                            .attachments
                            .iter()
                            .zip(new_atts.iter())
                            .any(|(a, b)| a.id != b.id)
                } else {
                    true
                }
            }
            None => false,
        };

        if (content_changed || attachments_changed)
            && let Some(pool) = self.noctis_pool(guild_id)
        {
            noctis_community::warn_if_failed(
                probot_log::archive_edit(pool, guild_id, &event),
                "probot_archive_edit",
            )
            .await;
            noctis_community::warn_if_failed(
                probot_log::emit(
                    &ctx,
                    pool,
                    guild_id,
                    probot_log::Lane::Message,
                    "Message edited",
                    format!("Message `{}` in channel `{}`.", event.id, event.channel_id),
                ),
                "probot_message",
            )
            .await;
        }
        let author_id = author.id;
        let author_name = author.name.clone();
        let author_global_name = author.global_name.clone();

        let mentions: Vec<_> = event
            .mentions
            .as_ref()
            .map(|m| m.iter().map(|u| u.id).collect())
            .or_else(|| {
                new.as_ref()
                    .map(|m| m.mentions.iter().map(|u| u.id).collect())
            })
            .unwrap_or_default();

        let mention_roles: Vec<_> = event
            .mention_roles
            .as_ref()
            .map(|r| r.iter().map(|role| role.get().to_string()).collect())
            .or_else(|| {
                new.as_ref().map(|m| {
                    m.mention_roles
                        .iter()
                        .map(|role| role.get().to_string())
                        .collect()
                })
            })
            .unwrap_or_default();

        let mention_everyone = event
            .mention_everyone
            .or_else(|| new.as_ref().map(|m| m.mention_everyone))
            .unwrap_or(false);

        let attachments = event
            .attachments
            .as_ref()
            .or_else(|| new.as_ref().map(|m| &m.attachments));

        let attachments_json: Vec<_> = attachments
            .map(|list| {
                list.iter()
                    .map(|attachment| {
                        json!({

                            "id": attachment.id,

                            "filename": attachment.filename,

                            "size": attachment.size,

                            "content_type": attachment.content_type,

                            "url": attachment.url,

                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let event_context = LuaEventContext {
            name: "message_update".to_owned(),

            guild_id: Some(guild_id.get().to_string()),

            channel_id: Some(event.channel_id.get().to_string()),

            actor_id: Some(author_id.get().to_string()),

            data: json!({

                "message_id": event.id,

                "content": content,

                "content_changed": content_changed,

                "attachments_changed": attachments_changed,

                "author": {

                    "id": author_id,

                    "name": author_name,

                    "global_name": author_global_name,

                },

                "mentions": mentions,

                "mention_roles": mention_roles,

                "mention_everyone": mention_everyone,

                "attachments": attachments_json,

                "is_edit": true,

            }),

            config: Value::Null,
        };

        run_event(
            &ctx,
            &self.state,
            "message_update",
            event_context,
            Some(guild_id),
            Some(event.channel_id),
            Some(author_id),
        )
        .await;
    }

    async fn guild_member_addition(&self, ctx: Context, new_member: Member) {
        self.state
            .metrics
            .discord_events_total
            .fetch_add(1, Ordering::Relaxed);

        let guild_id = new_member.guild_id;
        if let Some(pool) = self.noctis_pool(guild_id) {
            noctis_community::warn_if_failed(
                probot_log::emit(
                    &ctx,
                    pool,
                    guild_id,
                    probot_log::Lane::Member,
                    "Member joined",
                    format!("Member `{}` joined.", new_member.user.id),
                ),
                "probot_member",
            )
            .await;
        }

        let now = Instant::now();

        let window = Duration::from_secs(60);

        let mut entry = self.recent_joins.entry(guild_id).or_default();

        entry.retain(|&ts| now.saturating_duration_since(ts) < window);

        entry.push(now);

        let recent_joins_count = entry.len();

        drop(entry);

        let guild_name = ctx.cache.guild(guild_id).map(|g| g.name.clone());

        let member_count = ctx.cache.guild(guild_id).map(|g| g.member_count);

        let event = LuaEventContext {
            name: "guild_member_add".to_owned(),

            guild_id: Some(guild_id.get().to_string()),

            channel_id: None,

            actor_id: Some(new_member.user.id.get().to_string()),

            data: json!({

                "user": {

                    "id": new_member.user.id,

                    "name": new_member.user.name,

                    "global_name": new_member.user.global_name,

                    "bot": new_member.user.bot,

                    "avatar": new_member.user.avatar.map(|hash| hash.to_string()),

                    "has_avatar": new_member.user.avatar.is_some(),

                },

                "roles": new_member.roles,

                "joined_at": new_member.joined_at,

                "recent_joins_count": recent_joins_count,

                "recent_joins_window_seconds": 60,

                "guild_name": guild_name,

                "member_count": member_count,

            }),

            config: Value::Null,
        };

        let roles: Vec<String> = new_member
            .roles
            .iter()
            .map(|r| r.get().to_string())
            .collect();
        let joined_at = new_member
            .joined_at
            .and_then(|ts| Timestamp::from_second(ts.unix_timestamp()).ok());
        let g_id_str = guild_id.get().to_string();
        let u_id_str = new_member.user.id.get().to_string();

        let _ = self
            .state
            .storage
            .upsert_member_snapshot(crate::storage::UpsertMemberSnapshotParams {
                guild_id: &g_id_str,
                user_id: &u_id_str,
                username: &new_member.user.name,
                global_name: new_member.user.global_name.as_deref(),
                nickname: new_member.nick.as_deref(),
                role_ids: &roles,
                joined_at,
            })
            .await;

        let _ = self
            .state
            .storage
            .record_member_identity_change(
                &g_id_str,
                &u_id_str,
                "username",
                None,
                Some(&new_member.user.name),
                90,
            )
            .await;

        if let Some(ref nick) = new_member.nick {
            let _ = self
                .state
                .storage
                .record_member_identity_change(
                    &g_id_str,
                    &u_id_str,
                    "nickname",
                    None,
                    Some(nick),
                    90,
                )
                .await;
        }

        run_event(
            &ctx,
            &self.state,
            "guild_member_add",
            event,
            Some(guild_id),
            None,
            Some(new_member.user.id),
        )
        .await;
    }

    async fn guild_member_update(
        &self,
        ctx: Context,
        old_if_available: Option<Member>,
        _new: Option<Member>,
        event: serenity::all::GuildMemberUpdateEvent,
    ) {
        self.state
            .metrics
            .discord_events_total
            .fetch_add(1, Ordering::Relaxed);

        let g_id_str = event.guild_id.get().to_string();
        let u_id_str = event.user.id.get().to_string();
        let roles: Vec<String> = event.roles.iter().map(|r| r.get().to_string()).collect();
        let joined_at = Timestamp::from_second(event.joined_at.unix_timestamp()).ok();

        if let Some(pool) = self.noctis_pool(event.guild_id) {
            let mut role_ids = roles.clone();
            role_ids.sort_unstable();
            noctis_community::warn_if_failed(
                probot_log::record_change(
                    &ctx,
                    pool,
                    event.guild_id,
                    probot_log::Snapshot::Member,
                    u_id_str.clone(),
                    json!({"nick": event.nick, "roles": role_ids}),
                ),
                "probot_member_snapshot",
            )
            .await;
        }
        let old_nick = old_if_available.as_ref().and_then(|m| m.nick.as_deref());
        let new_nick = event.nick.as_deref();
        if old_nick != new_nick {
            let _ = self
                .state
                .storage
                .record_member_identity_change(
                    &g_id_str, &u_id_str, "nickname", old_nick, new_nick, 90,
                )
                .await;
        }

        let old_user = old_if_available.as_ref().map(|m| &m.user);
        let old_name = old_user.map(|u| u.name.as_str());
        let new_name = event.user.name.as_str();
        if old_name.is_some_and(|old| old != new_name) {
            let _ = self
                .state
                .storage
                .record_member_identity_change(
                    &g_id_str,
                    &u_id_str,
                    "username",
                    old_name,
                    Some(new_name),
                    90,
                )
                .await;
        }

        let old_global = old_user.and_then(|u| u.global_name.as_deref());
        let new_global = event.user.global_name.as_deref();
        if old_global != new_global {
            let _ = self
                .state
                .storage
                .record_member_identity_change(
                    &g_id_str,
                    &u_id_str,
                    "global_name",
                    old_global,
                    new_global,
                    90,
                )
                .await;
        }

        let _ = self
            .state
            .storage
            .upsert_member_snapshot(crate::storage::UpsertMemberSnapshotParams {
                guild_id: &g_id_str,
                user_id: &u_id_str,
                username: &event.user.name,
                global_name: event.user.global_name.as_deref(),
                nickname: event.nick.as_deref(),
                role_ids: &roles,
                joined_at,
            })
            .await;
    }

    async fn guild_member_removal(
        &self,

        ctx: Context,

        guild_id: GuildId,

        user: User,

        member_data_if_available: Option<Member>,
    ) {
        self.state
            .metrics
            .discord_events_total
            .fetch_add(1, Ordering::Relaxed);

        let guild_name = ctx.cache.guild(guild_id).map(|g| g.name.clone());

        let member_count = ctx.cache.guild(guild_id).map(|g| g.member_count);

        let guild_str = guild_id.get().to_string();
        let user_str = user.id.get().to_string();
        if let Some(pool) = self.noctis_pool(guild_id) {
            noctis_community::warn_if_failed(
                probot_log::emit(
                    &ctx,
                    pool,
                    guild_id,
                    probot_log::Lane::Member,
                    "Member left",
                    format!("Member `{}` left.", user.id),
                ),
                "probot_member",
            )
            .await;
        }

        if let Err(error) = self
            .state
            .storage
            .remove_member_snapshot(&guild_str, &user_str)
            .await
        {
            tracing::error!(
                ?error,
                %guild_id,
                user_id = %user.id,
                "failed to clear member snapshot after departure"
            );
        }

        let _ = self
            .state
            .storage
            .mark_help_forum_owner_left(&guild_str, &user_str)
            .await;

        let event = LuaEventContext {
            name: "guild_member_remove".to_owned(),

            guild_id: Some(guild_id.get().to_string()),

            channel_id: None,

            actor_id: Some(user.id.get().to_string()),

            data: json!({

                "user": {

                    "id": user.id,

                    "name": user.name,

                    "global_name": user.global_name,

                    "bot": user.bot,

                },

                "roles": member_data_if_available.as_ref().map(|m| &m.roles),

                "joined_at": member_data_if_available.as_ref().and_then(|m| m.joined_at),

                "guild_name": guild_name,

                "member_count": member_count,

            }),

            config: Value::Null,
        };

        run_event(
            &ctx,
            &self.state,
            "guild_member_remove",
            event,
            Some(guild_id),
            None,
            Some(user.id),
        )
        .await;
    }

    async fn message_delete(
        &self,

        ctx: Context,

        channel_id: ChannelId,

        deleted_message_id: MessageId,

        guild_id: Option<GuildId>,
    ) {
        self.state
            .metrics
            .discord_events_total
            .fetch_add(1, Ordering::Relaxed);

        let Some(guild_id) = guild_id else {
            return;
        };

        if let Some(pool) = self.noctis_pool(guild_id) {
            noctis_community::warn_if_failed(
                probot_log::mark_deleted(pool, guild_id, channel_id, deleted_message_id),
                "probot_archive_delete",
            )
            .await;
            noctis_community::warn_if_failed(
                probot_log::emit(
                    &ctx,
                    pool,
                    guild_id,
                    probot_log::Lane::Message,
                    "Message deleted",
                    format!("Message `{deleted_message_id}` in channel `{channel_id}`."),
                ),
                "probot_message",
            )
            .await;
        }

        let event = LuaEventContext {
            name: "message_delete".to_owned(),

            guild_id: Some(guild_id.get().to_string()),

            channel_id: Some(channel_id.get().to_string()),

            actor_id: None,

            data: json!({

                "message_id": deleted_message_id.get().to_string(),

                "channel_id": channel_id.get().to_string(),

            }),

            config: Value::Null,
        };

        run_event(
            &ctx,
            &self.state,
            "message_delete",
            event,
            Some(guild_id),
            Some(channel_id),
            None,
        )
        .await;
    }

    async fn reaction_add(&self, ctx: Context, add_reaction: Reaction) {
        self.state
            .metrics
            .discord_events_total
            .fetch_add(1, Ordering::Relaxed);

        if let Err(err) = super::reaction_roles::handle_reaction_role_event(
            &ctx,
            &self.state,
            &add_reaction,
            true,
        )
        .await
        {
            tracing::warn!(?err, "failed to handle reaction_add for reaction roles");
        }
    }

    async fn reaction_remove(&self, ctx: Context, removed_reaction: Reaction) {
        self.state
            .metrics
            .discord_events_total
            .fetch_add(1, Ordering::Relaxed);

        if let Err(err) = super::reaction_roles::handle_reaction_role_event(
            &ctx,
            &self.state,
            &removed_reaction,
            false,
        )
        .await
        {
            tracing::warn!(?err, "failed to handle reaction_remove for reaction roles");
        }
    }

    async fn voice_state_update(&self, ctx: Context, old: Option<VoiceState>, new: VoiceState) {
        if let Some(guild_id) = new
            .guild_id
            .or_else(|| old.as_ref().and_then(|o| o.guild_id))
        {
            let bot_id = ctx.cache.current_user().id;

            if new.user_id == bot_id
                && new.channel_id.is_none()
                && let Some(manager) = songbird::get(&ctx).await
            {
                let _ = manager.remove(guild_id).await;
            }

            if new.user_id != bot_id {
                let old_voice = old.and_then(|o| o.channel_id);
                let new_voice = new.channel_id;
                if old_voice != new_voice
                    && let Some(pool) = self.noctis_pool(guild_id)
                {
                    let display = |channel: Option<ChannelId>| {
                        channel.map_or_else(|| "disconnected".to_owned(), |id| format!("`{id}`"))
                    };
                    noctis_community::warn_if_failed(
                        probot_log::emit(
                            &ctx,
                            pool,
                            guild_id,
                            probot_log::Lane::Voice,
                            "Voice channel changed",
                            format!(
                                "Member `{}` moved from {} to {}.",
                                new.user_id,
                                display(old_voice),
                                display(new_voice)
                            ),
                        ),
                        "probot_voice_change",
                    )
                    .await;
                    noctis_community::warn_if_failed(
                        tempvoice::voice_changed(&ctx, pool, guild_id, &new),
                        "tempvoice_join",
                    )
                    .await;
                }
                if let Err(err) = crate::discord::companion::reconcile_companion_channel_access(
                    &ctx,
                    &self.state,
                    guild_id,
                    new.user_id,
                    old_voice,
                    new_voice,
                )
                .await
                {
                    tracing::warn!(
                        guild_id = %guild_id,
                        user_id = %new.user_id,
                        ?err,
                        "Failed to reconcile companion channel access on voice state update"
                    );
                }
            }
        }
    }

    async fn guild_role_update(
        &self,
        ctx: Context,
        _old: Option<serenity::all::Role>,
        new: serenity::all::Role,
    ) {
        if let Some(pool) = self.noctis_pool(new.guild_id) {
            noctis_community::warn_if_failed(probot_log::record_change(&ctx, pool, new.guild_id, probot_log::Snapshot::Role, new.id.to_string(), json!({"name": new.name, "position": new.position, "permissions": new.permissions.bits().to_string(), "mentionable": new.mentionable})), "probot_role_snapshot").await;
        }
    }

    async fn guild_role_create(&self, ctx: Context, role: serenity::all::Role) {
        if let Some(pool) = self.noctis_pool(role.guild_id) {
            noctis_community::warn_if_failed(
                probot_log::emit(
                    &ctx,
                    pool,
                    role.guild_id,
                    probot_log::Lane::Role,
                    "Role created",
                    format!("Role `{}` was created.", role.id),
                ),
                "probot_role",
            )
            .await;
        }
    }

    async fn guild_role_delete(
        &self,
        ctx: Context,
        guild: GuildId,
        id: serenity::all::RoleId,
        _role: Option<serenity::all::Role>,
    ) {
        if let Some(pool) = self.noctis_pool(guild) {
            noctis_community::warn_if_failed(
                probot_log::emit(
                    &ctx,
                    pool,
                    guild,
                    probot_log::Lane::Role,
                    "Role deleted",
                    format!("Role `{id}` was deleted."),
                ),
                "probot_role",
            )
            .await;
        }
    }

    async fn guild_update(
        &self,
        ctx: Context,
        _old: Option<serenity::all::Guild>,
        new: serenity::all::PartialGuild,
    ) {
        if let Some(pool) = self.noctis_pool(new.id) {
            noctis_community::warn_if_failed(probot_log::record_change(&ctx, pool, new.id, probot_log::Snapshot::Guild, new.id.to_string(), json!({"name": new.name, "owner_id": new.owner_id.to_string(), "verification_level": new.verification_level})), "probot_guild_snapshot").await;
        }
    }

    async fn channel_update(&self, ctx: Context, _old: Option<GuildChannel>, new: GuildChannel) {
        if let Some(pool) = self.noctis_pool(new.guild_id) {
            noctis_community::warn_if_failed(probot_log::record_change(&ctx, pool, new.guild_id, probot_log::Snapshot::Channel, new.id.to_string(), json!({"name": new.name, "parent_id": new.parent_id, "nsfw": new.nsfw, "position": new.position})), "probot_channel_snapshot").await;
        }
    }

    async fn thread_create(&self, ctx: Context, thread: GuildChannel) {
        let Some(parent_id) = thread.parent_id else {
            return;
        };

        // Defense-in-depth: Ensure the parent channel is a Discord Forum channel (Issue #195)
        if let Some(guild) = ctx.cache.guild(thread.guild_id)
            && let Some(parent) = guild.channels.get(&parent_id)
            && parent.kind != serenity::all::ChannelType::Forum
        {
            return;
        }

        let guild_id_str = thread.guild_id.get().to_string();
        let forum_id_str = parent_id.get().to_string();

        let storage = self.state.storage.clone();
        let http = ctx.http.clone();
        tokio::spawn(async move {
            if let Ok(Some(cfg)) = storage
                .get_help_forum_config(&guild_id_str, &forum_id_str)
                .await
                && cfg.enabled
            {
                let owner_id_str = thread
                    .owner_id
                    .map(|o| o.get().to_string())
                    .unwrap_or_default();
                let thread_id_str = thread.id.get().to_string();

                let is_missing_required_tag =
                    cfg.require_question_tag && thread.applied_tags.is_empty();
                let initial_status = if is_missing_required_tag {
                    "needs_tag"
                } else {
                    "open"
                };

                let session = crate::help_forum::HelpForumSession {
                    guild_id: guild_id_str,
                    forum_channel_id: forum_id_str,
                    thread_id: thread_id_str,
                    owner_user_id: owner_id_str,
                    status: initial_status.to_string(),
                    opened_at: Timestamp::now(),
                    last_activity_at: Timestamp::now(),
                    first_helper_response_at: None,
                    closed_at: None,
                    closing_reason: None,
                    generation: 1,
                };
                let _ = storage.create_help_forum_session(session).await;

                if is_missing_required_tag {
                    // Send tag requirement notice with empty allowed mentions (Issue #193, #194)
                    let notice = serenity::builder::CreateMessage::new()
                        .content("⚠️ **Question tag required**: This help forum requires a question tag. Please apply a tag to your post to activate it.")
                        .allowed_mentions(serenity::builder::CreateAllowedMentions::new());
                    if let Err(err) = thread.id.send_message(&http, notice).await {
                        tracing::warn!(thread_id = %thread.id, ?err, "Failed to send help forum tag requirement notice");
                    }
                } else if let Some(welcome) = &cfg.welcome_message {
                    // Send welcome message with empty allowed mentions (Issue #194)
                    let msg = serenity::builder::CreateMessage::new()
                        .content(welcome)
                        .allowed_mentions(serenity::builder::CreateAllowedMentions::new());
                    if let Err(err) = thread.id.send_message(&http, msg).await {
                        tracing::warn!(thread_id = %thread.id, ?err, "Failed to send help forum welcome message");
                    }
                }
            }
        });
    }

    async fn thread_update(&self, ctx: Context, _old: Option<GuildChannel>, new: GuildChannel) {
        let Some(parent_id) = new.parent_id else {
            return;
        };

        let guild_id_str = new.guild_id.get().to_string();
        let forum_id_str = parent_id.get().to_string();
        let thread_id_str = new.id.get().to_string();

        let storage = self.state.storage.clone();
        let http = ctx.http.clone();
        tokio::spawn(async move {
            let session = match storage
                .get_help_forum_session(&guild_id_str, &thread_id_str)
                .await
            {
                Ok(Some(s)) => s,
                _ => return,
            };

            // If session was waiting for a tag, and tag was now added: promote to 'open' (Issue #193)
            if session.status == "needs_tag"
                && !new.applied_tags.is_empty()
                && let Ok(Some(cfg)) = storage
                    .get_help_forum_config(&guild_id_str, &forum_id_str)
                    .await
            {
                let mut updated = session;
                updated.status = "open".to_string();
                updated.last_activity_at = Timestamp::now();
                updated.generation += 1;
                let _ = storage.create_help_forum_session(updated).await;

                if let Some(welcome) = &cfg.welcome_message {
                    let msg = serenity::builder::CreateMessage::new()
                        .content(welcome)
                        .allowed_mentions(serenity::builder::CreateAllowedMentions::new());
                    let _ = new.id.send_message(&http, msg).await;
                }
            }
        });
    }

    async fn thread_delete(
        &self,
        _ctx: Context,
        thread: PartialGuildChannel,
        _full: Option<GuildChannel>,
    ) {
        let guild_id_str = thread.guild_id.get().to_string();
        let thread_id_str = thread.id.get().to_string();
        let storage = self.state.storage.clone();
        tokio::spawn(async move {
            let _ = storage
                .close_help_forum_session(
                    &guild_id_str,
                    &thread_id_str,
                    "deleted",
                    Some("thread_deleted_by_discord"),
                    None,
                )
                .await;
        });
    }
}

async fn handle_command(
    ctx: &Context,

    state: &AppState,

    command: &CommandInteraction,
) -> anyhow::Result<()> {
    let deferred = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));

    let responded = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));

    let defer_http = ctx.http.clone();

    let defer_command = command.clone();

    let defer_flag = deferred.clone();

    let responded_flag = responded.clone();

    // Issue #111: Default defer visibility to ephemeral to guarantee private/confidential responses

    let is_ephemeral_by_default = true;

    // Issue #121: Set defer_flag ONLY after ACK HTTP response successfully completes to prevent races

    let defer_handle = tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;

        if !responded_flag.load(Ordering::SeqCst) {
            let res = defer_command
                .create_response(
                    &defer_http,
                    serenity::builder::CreateInteractionResponse::Defer(
                        serenity::builder::CreateInteractionResponseMessage::new()
                            .ephemeral(is_ephemeral_by_default),
                    ),
                )
                .await;

            if res.is_ok() {
                defer_flag.store(true, Ordering::SeqCst);
            }
        }
    });

    let result = execute_command_inner(ctx, state, command, &deferred, &responded).await;

    defer_handle.abort();

    if let Err(err) = result {
        tracing::error!(command = %command.data.name, error = %err, "Error executing command");

        let err_text = crate::translations::t_args(
            &command.locale,
            "system.command_error",
            &[("error", &err.to_string())],
        );

        if deferred.load(Ordering::SeqCst) {
            let _ = command
                .edit_response(
                    &ctx.http,
                    serenity::builder::EditInteractionResponse::new().content(&err_text),
                )
                .await;
        } else if !responded.swap(true, Ordering::SeqCst) {
            let _ = respond_ephemeral(ctx, command, &err_text).await;
        }
    }

    Ok(())
}

async fn respond_or_edit(
    ctx: &Context,

    command: &CommandInteraction,

    deferred: &std::sync::Arc<std::sync::atomic::AtomicBool>,

    responded: &std::sync::Arc<std::sync::atomic::AtomicBool>,

    content: &str,
) -> anyhow::Result<()> {
    if deferred.load(Ordering::SeqCst) {
        let _ = command
            .edit_response(
                &ctx.http,
                serenity::builder::EditInteractionResponse::new()
                    .content(content)
                    .allowed_mentions(serenity::builder::CreateAllowedMentions::new()),
            )
            .await;
    } else if !responded.swap(true, Ordering::SeqCst) {
        respond_ephemeral(ctx, command, content).await?;
    }

    Ok(())
}

const fn is_thread_channel_type(kind: serenity::all::ChannelType) -> bool {
    matches!(
        kind,
        serenity::all::ChannelType::NewsThread
            | serenity::all::ChannelType::PublicThread
            | serenity::all::ChannelType::PrivateThread
    )
}

async fn resolve_thread_parent_id(
    ctx: &Context,
    guild_id: GuildId,
    channel_id: ChannelId,
) -> anyhow::Result<Option<String>> {
    let cached = ctx.cache.guild(guild_id).and_then(|guild| {
        guild
            .channels
            .get(&channel_id)
            .or_else(|| guild.threads.iter().find(|thread| thread.id == channel_id))
            .map(|channel| (channel.kind, channel.parent_id))
    });
    let (kind, parent_id) = match cached {
        Some(channel) => channel,
        None => {
            let channel = prefix::guild_channel(&ctx.http, guild_id, channel_id).await?;
            (channel.kind, channel.parent_id)
        }
    };
    if is_thread_channel_type(kind) {
        let parent = parent_id.ok_or_else(|| anyhow::anyhow!("thread parent is unavailable"))?;
        return Ok(Some(parent.to_string()));
    }
    Ok(None)
}

pub(super) async fn actor_policy_context(
    ctx: &Context,
    origin: &ActionOrigin,
    guild_id: GuildId,
) -> anyhow::Result<crate::policy::PolicyContext> {
    use anyhow::Context as _;
    let user = origin.actor_id.context("missing actor for access policy")?;
    let channel = origin
        .channel_id
        .context("missing channel for access policy")?;

    let (owner, roles, voice) = {
        let guild = ctx.cache.guild(guild_id).context("server is unavailable")?;
        let roles = origin
            .actor_roles
            .iter()
            .map(|id| {
                let role = guild.roles.get(id).context("server role is unavailable")?;
                Ok((id.to_string(), i64::from(role.position)))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        let voice = guild
            .voice_states
            .get(&user)
            .and_then(|state| state.channel_id)
            .map(|channel| channel.to_string());
        (guild.owner_id == user, roles, voice)
    };
    // Modmail intake supplies a verified DM channel paired with a separate guild membership.
    let thread_parent_id = if origin.enforce_actor_permissions {
        resolve_thread_parent_id(ctx, guild_id, channel).await?
    } else {
        None
    };
    Ok(crate::policy::PolicyContext {
        guild_id: guild_id.to_string(),
        user_id: user.to_string(),
        roles,
        channel_id: channel.to_string(),
        thread_parent_id,
        voice_channel_id: voice,
        is_guild_owner: owner,
        is_administrator: origin
            .actor_permissions
            .contains(Permissions::ADMINISTRATOR),
    })
}

pub(super) async fn command_denial(
    ctx: &Context,
    state: &AppState,
    origin: &ActionOrigin,
    module_id: &str,
    command_name: &str,
    locale: &str,
) -> Option<String> {
    let (Some(user), Some(_)) = (origin.actor_id, origin.channel_id) else {
        return Some("Command actor or channel is unavailable.".to_owned());
    };
    let user_id = user.to_string();
    let guild_id_str = origin.guild_id.map(|id| id.to_string());

    let rate_decision =
        state
            .rate_limiter
            .check_command(command_name, &user_id, guild_id_str.as_deref());

    if !rate_decision.allowed {
        state
            .metrics
            .rate_limit_throttled_total
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);

        let retry_secs = rate_decision.reset_after.as_secs().max(1);

        let msg = crate::translations::t_args(
            locale,
            "system.rate_limited",
            &[
                ("command", command_name),
                ("seconds", &retry_secs.to_string()),
            ],
        );

        return Some(msg);
    }

    if let Some(guild_id) = origin.guild_id {
        let guild_id_str = guild_id.get().to_string();

        let Ok(policy_ctx) = actor_policy_context(ctx, origin, guild_id).await else {
            return Some("Server context for access policy is temporarily unavailable.".to_owned());
        };

        let db_revision = match state.storage.get_policy_revision(&guild_id_str).await {
            Ok(rev) => rev,
            Err(e) => {
                tracing::error!(
                    error = %e,
                    guild_id = %guild_id_str,
                    "Failed to fetch policy revision from storage; policy fail-closed"
                );
                return Some(
                    "Access policy service is temporarily unavailable. Please try again later."
                        .to_owned(),
                );
            }
        };

        let rules = match state.policy_engine.get_cached_rules(&guild_id_str) {
            Some((rev, cached)) if rev >= db_revision => cached,
            _ => {
                let fetched = match state.storage.list_policy_rules(&guild_id_str).await {
                    Ok(rules) => rules,
                    Err(e) => {
                        tracing::error!(
                            error = %e,
                            guild_id = %guild_id_str,
                            "Failed to list policy rules from storage; policy fail-closed"
                        );
                        return Some("Access policy service is temporarily unavailable. Please try again later.".to_owned());
                    }
                };
                state
                    .policy_engine
                    .set_cached_rules(&guild_id_str, db_revision, fetched.clone());
                fetched
            }
        };

        let resource = crate::policy::PolicyResource::Command {
            module_id: module_id.to_string(),
            command_name: command_name.to_string(),
        };

        let outcome = state
            .policy_engine
            .evaluate(&policy_ctx, &resource, &rules, true);

        if !outcome.allowed {
            return Some(outcome.reason);
        }
    }

    None
}

async fn execute_command_inner(
    ctx: &Context,
    state: &AppState,
    command: &CommandInteraction,
    deferred: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    responded: &std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> anyhow::Result<()> {
    if command.data.name == "policy" {
        return handle_policy_builtin_command(ctx, state, command, deferred, responded).await;
    }

    let origin = ActionOrigin::for_slash(command);
    let name = command.data.name.as_str();
    if commands::HOST_COMMAND_NAMES.contains(&name) {
        if let Some(reason) = command_denial(ctx, state, &origin, name, name, &command.locale).await
        {
            return respond_or_edit(ctx, command, deferred, responded, &reason).await;
        }
        return match name {
            "duty" => handle_duty_builtin_command(ctx, state, command, deferred, responded).await,
            "help" => handle_help_builtin_command(ctx, state, command, deferred, responded).await,
            "emoji" => handle_emoji_builtin_command(ctx, state, command, deferred, responded).await,
            "sticker" => {
                handle_sticker_builtin_command(ctx, state, command, deferred, responded).await
            }
            _ => unreachable!("policy is handled above"),
        };
    }

    let branch = only_slash_branch(&command.data.options);
    let Some(route) = state
        .scripts
        .command_route(name, branch.map(|option| option.name.as_str()), false)
        .await
    else {
        return respond_or_edit(
            ctx,
            command,
            deferred,
            responded,
            &crate::translations::t(&command.locale, "system.command_unavailable"),
        )
        .await;
    };
    let options = if route.definition().slash_group.is_some() {
        if command.guild_id.is_none() || command.member.is_none() {
            return respond_or_edit(
                ctx,
                command,
                deferred,
                responded,
                &crate::translations::t(&command.locale, "system.command_unavailable"),
            )
            .await;
        }
        let Some(CommandDataOptionValue::SubCommand(options)) = branch.map(|branch| &branch.value)
        else {
            anyhow::bail!("invalid grouped slash command payload");
        };
        options_to_json(options)
    } else {
        options_to_json(&command.data.options)
    };

    let invocation = LuaInvocation {
        origin: &origin,
        user: &command.user,
        locale: &command.locale,
        options,
        route: &route,
    };
    match invoke_lua_command(ctx, state, invocation).await? {
        LuaCommandResult::Denied(reason) => {
            respond_or_edit(ctx, command, deferred, responded, &reason).await
        }
        LuaCommandResult::Actions(actions) => {
            let is_deferred = deferred.load(Ordering::SeqCst);
            responded.store(true, Ordering::SeqCst);
            executor::execute_command_actions(
                ctx,
                state,
                command,
                route.module_id(),
                &actions,
                is_deferred,
            )
            .await
        }
    }
}

fn only_slash_branch(options: &[CommandDataOption]) -> Option<&CommandDataOption> {
    match options {
        [option]
            if matches!(
                option.value,
                CommandDataOptionValue::SubCommand(_) | CommandDataOptionValue::SubCommandGroup(_)
            ) =>
        {
            Some(option)
        }
        _ => None,
    }
}

pub(super) struct LuaInvocation<'a> {
    pub origin: &'a ActionOrigin,
    pub user: &'a User,
    pub locale: &'a str,
    pub options: Value,
    pub route: &'a LuaCommandRoute,
}

pub(super) enum LuaCommandResult {
    Denied(String),
    Actions(Vec<LuaAction>),
}

pub(super) fn allows_command_permissions(
    definition: &LuaCommandDefinition,
    actual: Permissions,
) -> bool {
    definition
        .default_member_permissions
        .as_ref()
        .is_none_or(|value| {
            let Some(required) = value.parse::<u64>().ok().and_then(Permissions::from_bits) else {
                return false;
            };
            actual.contains(Permissions::ADMINISTRATOR)
                || (!required.is_empty() && actual.contains(required))
        })
}

pub(super) async fn invoke_lua_command(
    ctx: &Context,
    state: &AppState,
    input: LuaInvocation<'_>,
) -> anyhow::Result<LuaCommandResult> {
    let LuaInvocation {
        origin,
        user,
        locale,
        options,
        route,
    } = input;
    let module_id = route.module_id();
    let definition = route.definition();
    let deny = |key| LuaCommandResult::Denied(crate::translations::t(locale, key));
    let guild_id = origin.guild_id.map(|id| id.to_string());
    let settings = match guild_id.as_deref() {
        Some(id) => state.storage.get_module_settings(id, module_id).await?,
        None => None,
    };

    let config = match settings {
        Some(settings) if settings.enabled => settings.config,
        None if route.default_enabled() => route.default_config(),
        _ => return Ok(deny("system.module_disabled")),
    };

    if let Some(reason) =
        command_denial(ctx, state, origin, module_id, &definition.name, locale).await
    {
        return Ok(LuaCommandResult::Denied(reason));
    }
    if guild_id.is_some() && !allows_command_permissions(definition, origin.actor_permissions) {
        return Ok(LuaCommandResult::Denied(
            "You do not have permission to use this command.".to_owned(),
        ));
    }

    let execution_context = LuaExecutionContext {
        guild_id,
        channel_id: origin
            .channel_id
            .ok_or_else(|| anyhow::anyhow!("missing command channel"))?
            .to_string(),
        user_id: user.id.to_string(),
        user_name: user
            .global_name
            .clone()
            .unwrap_or_else(|| user.name.clone()),
        member_roles: origin.actor_roles.iter().map(|id| id.to_string()).collect(),
        member_permissions: origin.actor_permissions.bits().to_string(),
        locale: locale.to_owned(),
        options,
        config,
    };

    state
        .metrics
        .lua_commands_total
        .fetch_add(1, Ordering::Relaxed);
    match state
        .scripts
        .execute_routed_command(route, execution_context)
        .await
    {
        Ok(actions) => Ok(LuaCommandResult::Actions(actions)),
        Err(LuaEngineError::CommandChanged) => Ok(deny("system.command_unavailable")),
        Err(err) if err.is_busy() => {
            state
                .metrics
                .lua_commands_overloaded_total
                .fetch_add(1, Ordering::Relaxed);
            Ok(deny("system.bot_busy"))
        }
        Err(err) => Err(err.into()),
    }
}

async fn handle_policy_builtin_command(
    ctx: &Context,
    state: &AppState,
    command: &CommandInteraction,
    deferred: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    responded: &std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> anyhow::Result<()> {
    let Some(guild_id) = command.guild_id else {
        respond_or_edit(
            ctx,
            command,
            deferred,
            responded,
            "Policy commands can only be used in a server.",
        )
        .await?;
        return Ok(());
    };

    let guild_id_str = guild_id.get().to_string();
    let is_owner = ctx
        .cache
        .guild(guild_id)
        .map(|g| g.owner_id == command.user.id)
        .unwrap_or(false);

    let is_admin = command
        .member
        .as_ref()
        .and_then(|m| m.permissions)
        .map(|p| p.contains(serenity::all::Permissions::ADMINISTRATOR))
        .unwrap_or(false);

    if !is_owner && !is_admin {
        respond_or_edit(
            ctx,
            command,
            deferred,
            responded,
            "🔒 Only server administrators and the server owner can use policy diagnostic/recovery tools.",
        )
        .await?;
        return Ok(());
    }

    let options = options_to_json(&command.data.options);
    if let Some(enabled) = options
        .get("prefix")
        .and_then(|options| options.get("enabled"))
        .and_then(Value::as_bool)
    {
        prefix::set_enabled(
            &state.storage,
            &guild_id_str,
            &command.user.id.to_string(),
            enabled,
        )
        .await?;
        let text = if enabled {
            "The ! command bridge is enabled for this server."
        } else {
            "The ! command bridge is disabled for this server."
        };
        return respond_or_edit(ctx, command, deferred, responded, text).await;
    }
    if let Some(reset_opts) = options.get("reset") {
        let confirmed = reset_opts
            .get("confirm")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !confirmed {
            respond_or_edit(
                ctx,
                command,
                deferred,
                responded,
                "⚠️ Resetting all command policies will remove custom rules. Pass `confirm: true` to confirm.",
            )
            .await?;
            return Ok(());
        }

        let count = state
            .storage
            .reset_policy_rules(&guild_id_str, Some(&command.user.id.to_string()))
            .await?;
        state.policy_engine.invalidate(&guild_id_str);
        let msg = format!("✅ Command policies reset to default ({count} custom rules removed).");
        respond_or_edit(ctx, command, deferred, responded, &msg).await?;
        return Ok(());
    }

    let explain_opts = options.get("explain").or_else(|| options.get("canrun"));
    if let Some(opts) = explain_opts {
        let target_command = opts.get("command").and_then(|v| v.as_str()).unwrap_or("");

        if target_command.is_empty() {
            respond_or_edit(
                ctx,
                command,
                deferred,
                responded,
                "Please specify the command name to inspect.",
            )
            .await?;
            return Ok(());
        }

        let is_reload = operator::RELOAD_NAMES.contains(&target_command);
        let target_command = if is_reload {
            operator::RELOAD_COMMAND
        } else {
            target_command
        };
        let module_id = if is_reload {
            prefix::SETTINGS_ID.to_owned()
        } else if let Some(module) = state.scripts.module_for_command(target_command).await {
            module
        } else if commands::HOST_COMMAND_NAMES.contains(&target_command) {
            target_command.to_owned()
        } else {
            "unknown".to_owned()
        };

        let target_user_id = opts
            .get("user")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| command.user.id.get().to_string());

        let mut roles_with_pos = Vec::new();
        if let (Some(guild), Some(member)) = (ctx.cache.guild(guild_id), command.member.as_ref()) {
            for role_id in &member.roles {
                let pos = guild
                    .roles
                    .get(role_id)
                    .map(|r| r.position as i64)
                    .unwrap_or(0);
                roles_with_pos.push((role_id.get().to_string(), pos));
            }
        }

        let thread_parent_id =
            match resolve_thread_parent_id(ctx, guild_id, command.channel_id).await {
                Ok(parent) => parent,
                Err(_) => {
                    return respond_or_edit(
                        ctx,
                        command,
                        deferred,
                        responded,
                        "Server context for access policy is temporarily unavailable.",
                    )
                    .await;
                }
            };

        let policy_ctx = crate::policy::PolicyContext {
            guild_id: guild_id_str.clone(),
            user_id: target_user_id,
            roles: roles_with_pos,
            channel_id: command.channel_id.get().to_string(),
            thread_parent_id,
            voice_channel_id: None,
            is_guild_owner: is_owner,
            is_administrator: is_admin,
        };

        let rules = match state.storage.list_policy_rules(&guild_id_str).await {
            Ok(rules) => rules,
            Err(e) => {
                let msg = format!("⚠️ Failed to fetch policy rules: {e}");
                respond_or_edit(ctx, command, deferred, responded, &msg).await?;
                return Ok(());
            }
        };
        let resource = crate::policy::PolicyResource::Command {
            module_id,
            command_name: target_command.to_string(),
        };

        let outcome = state
            .policy_engine
            .evaluate(&policy_ctx, &resource, &rules, true);
        let mut text = format!(
            "📋 **Policy Evaluation for `/{}`**:\nResult: **{}**\nReason: {}\n\n**Trace:**\n",
            target_command,
            if outcome.allowed { "ALLOWED" } else { "DENIED" },
            outcome.reason
        );
        for step in outcome.trace {
            text.push_str(&format!("- [{}] {}\n", step.step, step.description));
        }

        respond_or_edit(ctx, command, deferred, responded, &text).await?;
        return Ok(());
    }

    respond_or_edit(
        ctx,
        command,
        deferred,
        responded,
        "Usage: `/policy explain command:<name>` or `/policy reset confirm:true`",
    )
    .await?;
    Ok(())
}

async fn handle_duty_builtin_command(
    ctx: &Context,
    state: &AppState,
    command: &CommandInteraction,
    deferred: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    responded: &std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> anyhow::Result<()> {
    let Some(guild_id) = command.guild_id else {
        respond_or_edit(
            ctx,
            command,
            deferred,
            responded,
            "Duty commands can only be used in a server.",
        )
        .await?;
        return Ok(());
    };

    let guild_id_str = guild_id.get().to_string();
    let user_id_str = command.user.id.get().to_string();

    let settings = state
        .storage
        .get_duty_settings(&guild_id_str)
        .await?
        .unwrap_or_else(|| crate::duty::ModeratorDutySettings::unconfigured(guild_id_str.clone()));

    let member_roles: Vec<String> = command
        .member
        .as_ref()
        .map(|m| m.roles.iter().map(|r| r.get().to_string()).collect())
        .unwrap_or_default();

    let is_staff = settings.staff_role_id.as_deref().is_none_or(|role| {
        let role = role.trim_start_matches('0');
        role == guild_id_str || member_roles.iter().any(|member_role| member_role == role)
    });
    if !is_staff {
        respond_or_edit(
            ctx,
            command,
            deferred,
            responded,
            "🔒 Only staff members with the designated staff role can manage duty availability.",
        )
        .await?;
        return Ok(());
    }

    let mut profile = state
        .storage
        .get_duty_profile(&guild_id_str, &user_id_str)
        .await?
        .unwrap_or_else(|| {
            crate::duty::ModeratorDutyProfile::new(
                guild_id_str.clone(),
                user_id_str.clone(),
                "UTC".to_string(),
                crate::duty::RecurringSchedule::default(),
            )
            .unwrap()
        });

    let discord = if state.config.is_offline_mode() {
        crate::duty::DutyDiscord::Offline(&member_roles)
    } else {
        crate::duty::DutyDiscord::Live(&ctx.http)
    };

    let options = options_to_json(&command.data.options);

    if options.get("on").is_some() {
        profile.manual_override = None;
        profile.override_expires_at = None;
        let saved = state.storage.upsert_duty_profile(profile).await?;

        let outcome = crate::duty::reconcile_member_duty_state(crate::duty::ReconcileDutyParams {
            storage: &state.storage,
            settings: &settings,
            profile: &saved,
            discord,
            dry_run: false,
        })
        .await?;

        let status_msg = if let Some(error) = outcome.error {
            format!("Manual override cleared. On-call role sync failed. {error}")
        } else if outcome.expected_on_call {
            "🟢 You are now **ON DUTY** (manual override cleared). On-call role is active."
                .to_owned()
        } else {
            "⚪ Manual override cleared. You are currently outside your scheduled duty hours."
                .to_owned()
        };
        respond_or_edit(ctx, command, deferred, responded, &status_msg).await?;
        return Ok(());
    }

    if let Some(off_opts) = options.get("off") {
        let duration_str = off_opts
            .get("duration")
            .and_then(|v| v.as_str())
            .unwrap_or("2h");

        let duration_mins = parse_simple_duration_minutes(duration_str)
            .min(settings.max_override_duration_mins as u64)
            .max(1);

        let delta = (duration_mins as i64)
            .checked_mul(60)
            .map(SignedDuration::from_secs)
            .unwrap_or_else(|| SignedDuration::from_mins(120));
        let expires_at = Timestamp::now()
            .checked_add(delta)
            .unwrap_or_else(|_| Timestamp::now());
        profile.manual_override = Some("force_off".to_string());
        profile.override_expires_at = Some(expires_at);
        let saved = state.storage.upsert_duty_profile(profile).await?;

        let outcome = crate::duty::reconcile_member_duty_state(crate::duty::ReconcileDutyParams {
            storage: &state.storage,
            settings: &settings,
            profile: &saved,
            discord,
            dry_run: false,
        })
        .await?;

        let mut msg = format!(
            "🔴 Off-duty override saved for {duration_mins} minutes (until <t:{}:t>).",
            expires_at.as_second()
        );
        if let Some(error) = outcome.error {
            msg.push_str(&format!(" On-call role sync failed. {error}"));
        }

        respond_or_edit(ctx, command, deferred, responded, &msg).await?;
        return Ok(());
    }

    if options.get("status").is_some() {
        let is_on_call = crate::duty::compute_is_on_call(&profile, Timestamp::now(), is_staff);

        let override_info = match (&profile.manual_override, profile.override_expires_at) {
            (Some(o), Some(exp)) => format!("{o} (until <t:{}:R>)", exp.as_second()),
            (Some(o), None) => o.clone(),
            _ => "None (following schedule)".to_string(),
        };

        let msg = format!(
            "👮 **Moderator Duty Status for <@{user_id_str}>**:\n\
             - **On-Call Status**: {}\n\
             - **Active Override**: {}\n\
             - **Timezone**: `{}`\n\
             - **Staff Role**: {}\n\
             - **On-Call Role**: {}",
            if is_on_call {
                "🟢 ACTIVE (Pingable)"
            } else {
                "⚪ INACTIVE"
            },
            override_info,
            profile.timezone,
            settings
                .staff_role_id
                .as_deref()
                .unwrap_or("Not configured"),
            settings
                .on_call_role_id
                .as_deref()
                .unwrap_or("Not configured")
        );
        respond_or_edit(ctx, command, deferred, responded, &msg).await?;
        return Ok(());
    }

    if let Some(sched_opts) = options.get("schedule")
        && sched_opts.get("clear").is_some()
    {
        profile.recurring_schedule = sqlx::types::Json(crate::duty::RecurringSchedule::default());
        let saved = state.storage.upsert_duty_profile(profile).await?;
        let outcome = crate::duty::reconcile_member_duty_state(crate::duty::ReconcileDutyParams {
            storage: &state.storage,
            settings: &settings,
            profile: &saved,
            discord,
            dry_run: false,
        })
        .await?;
        let mut message = "🗑️ Your recurring duty schedule has been cleared.".to_owned();
        if let Some(error) = outcome.error {
            message.push_str(&format!(" On-call role sync failed. {error}"));
        }
        respond_or_edit(ctx, command, deferred, responded, &message).await?;
        return Ok(());
    }

    respond_or_edit(
        ctx,
        command,
        deferred,
        responded,
        "Usage: `/duty on`, `/duty off duration:2h`, `/duty status`, or `/duty schedule clear`",
    )
    .await?;
    Ok(())
}

fn parse_simple_duration_minutes(val: &str) -> u64 {
    let val = val.trim().to_lowercase();
    if let Some(h) = val.strip_suffix('h') {
        h.parse::<u64>().map(|v| v * 60).unwrap_or(120)
    } else if let Some(m) = val.strip_suffix('m') {
        m.parse::<u64>().unwrap_or(60)
    } else if let Some(d) = val.strip_suffix('d') {
        d.parse::<u64>().map(|v| v * 1440).unwrap_or(1440)
    } else {
        val.parse::<u64>().unwrap_or(120)
    }
}

async fn handle_help_builtin_command(
    ctx: &Context,
    state: &AppState,
    command: &CommandInteraction,
    deferred: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    responded: &std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> anyhow::Result<()> {
    let Some(guild_id) = command.guild_id else {
        respond_or_edit(
            ctx,
            command,
            deferred,
            responded,
            "⚠️ The `/help` command can only be used within a server.",
        )
        .await?;
        return Ok(());
    };

    let guild_id_str = guild_id.to_string();
    let thread_id_str = command.channel_id.to_string();

    let session = state
        .storage
        .get_help_forum_session(&guild_id_str, &thread_id_str)
        .await?;

    let Some(session) = session else {
        respond_or_edit(
            ctx,
            command,
            deferred,
            responded,
            "⚠️ This command can only be used inside an active Help Forum post.",
        )
        .await?;
        return Ok(());
    };

    if session.status != "open" {
        respond_or_edit(
            ctx,
            command,
            deferred,
            responded,
            &format!("ℹ️ This help post is already closed ({})", session.status),
        )
        .await?;
        return Ok(());
    }

    let config = state
        .storage
        .get_help_forum_config(&guild_id_str, &session.forum_channel_id)
        .await?
        .unwrap_or_default();

    let user_id_str = command.user.id.to_string();
    let member_roles: Vec<String> = command
        .member
        .as_ref()
        .map(|m| m.roles.iter().map(|r| r.to_string()).collect())
        .unwrap_or_default();

    let is_admin = command
        .member
        .as_ref()
        .and_then(|m| m.permissions)
        .map(|p| p.contains(Permissions::ADMINISTRATOR))
        .unwrap_or(false);

    if !crate::help_forum::can_close_session(
        &session,
        &config,
        &user_id_str,
        &member_roles,
        is_admin,
    ) {
        respond_or_edit(
            ctx,
            command,
            deferred,
            responded,
            "⛔ You do not have permission to close this help forum post. Only the post author or helpers may mark it solved.",
        )
        .await?;
        return Ok(());
    }

    let token = &state.config.discord_token;
    let has_real_token =
        !token.is_empty() && !token.starts_with("dummy") && token != "mock" && token != "offline";
    let http = if has_real_token {
        Some(ctx.http.as_ref())
    } else {
        None
    };

    let closed = crate::help_forum::close_help_forum_session_with_discord(
        &state.storage,
        http,
        &guild_id_str,
        &thread_id_str,
        "solved",
        Some("marked_solved_by_user"),
        Some(session.generation),
    )
    .await?;

    if closed {
        respond_or_edit(
            ctx,
            command,
            deferred,
            responded,
            "✅ This help forum post has been marked as solved! Thank you.",
        )
        .await?;
    } else {
        respond_or_edit(
            ctx,
            command,
            deferred,
            responded,
            "⚠️ Unable to close the help post; it may have already been closed or activity arrived.",
        )
        .await?;
    }

    Ok(())
}

async fn handle_emoji_builtin_command(
    ctx: &Context,
    state: &AppState,
    command: &CommandInteraction,
    deferred: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    responded: &std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> anyhow::Result<()> {
    let Some(guild_id) = command.guild_id else {
        respond_or_edit(
            ctx,
            command,
            deferred,
            responded,
            "⚠️ The `/emoji` command can only be used within a server.",
        )
        .await?;
        return Ok(());
    };

    let _ = state.asset_analytics.flush().await;
    let guild_id_str = guild_id.to_string();

    let option = command.data.options.first();
    let subcommand = option.map(|o| o.name.as_str()).unwrap_or("stats");

    match subcommand {
        "stats" => {
            let period = option
                .and_then(|o| match &o.value {
                    serenity::all::CommandDataOptionValue::SubCommand(sub_opts) => sub_opts
                        .iter()
                        .find(|so| so.name == "period")
                        .and_then(|so| match &so.value {
                            serenity::all::CommandDataOptionValue::String(val) => {
                                Some(val.as_str())
                            }
                            _ => None,
                        }),
                    _ => None,
                })
                .unwrap_or("30d");

            let summary = state
                .storage
                .get_asset_usage_summary(
                    &guild_id_str,
                    Some(crate::asset_analytics::AssetKind::Emoji),
                    period,
                )
                .await?;

            let mut lines = vec![format!(
                "📊 **Emoji Analytics (Period: {})**\n• Total usages: **{}**\n• Unique emojis used: **{}**",
                summary.period, summary.total_usages, summary.unique_assets_used
            )];

            if !summary.top.is_empty() {
                lines.push("\n**Top Used Emojis:**".to_string());
                for (idx, item) in summary.top.iter().take(5).enumerate() {
                    let name = item.name.as_deref().unwrap_or("unknown");
                    let tag = if item.animated {
                        format!("<a:{}:{}>", name, item.asset_id)
                    } else {
                        format!("<:{}:{}>", name, item.asset_id)
                    };
                    lines.push(format!(
                        "{}. {} `{}` — **{}** usages",
                        idx + 1,
                        tag,
                        name,
                        item.period_usage
                    ));
                }
            } else {
                lines.push("\n*No emoji usages recorded in this period.*".to_string());
            }

            respond_or_edit(ctx, command, deferred, responded, &lines.join("\n")).await?;
        }
        "unused" => {
            let days: i64 = option
                .and_then(|o| match &o.value {
                    serenity::all::CommandDataOptionValue::SubCommand(sub_opts) => sub_opts
                        .iter()
                        .find(|so| so.name == "days")
                        .and_then(|so| match &so.value {
                            serenity::all::CommandDataOptionValue::Integer(val) => Some(*val),
                            _ => None,
                        }),
                    _ => None,
                })
                .unwrap_or(30);

            // Issue #198: Snapshot currently registered guild emojis from cache into inventory
            if let Some(guild) = ctx.cache.guild(guild_id) {
                let emojis: Vec<_> = guild
                    .emojis
                    .values()
                    .map(|e| crate::asset_analytics::ParsedCustomEmoji {
                        name: e.name.clone(),
                        id: e.id.to_string(),
                        animated: e.animated,
                    })
                    .collect();
                state
                    .asset_analytics
                    .record_inventory_snapshot(&guild_id_str, &emojis, &[]);
            }

            let _ = state.asset_analytics.flush().await;

            let summary = state
                .storage
                .get_asset_usage_summary(
                    &guild_id_str,
                    Some(crate::asset_analytics::AssetKind::Emoji),
                    "all",
                )
                .await?;

            // Issue #198: filter summary.items (not summary.unused which only had period_usage == 0)
            let mut unused_filtered: Vec<_> = summary
                .items
                .into_iter()
                .filter(|item| {
                    item.is_guild_owned.unwrap_or(false)
                        && item.is_active
                        && item.unused_days.map(|d| d >= days).unwrap_or(true)
                })
                .collect();

            // Sort inactive: never used first, then highest unused days
            unused_filtered.sort_by(|a, b| match (a.unused_days, b.unused_days) {
                (None, None) => a.asset_id.cmp(&b.asset_id),
                (None, Some(_)) => std::cmp::Ordering::Less,
                (Some(_), None) => std::cmp::Ordering::Greater,
                (Some(da), Some(db)) => db.cmp(&da),
            });

            let display_items: Vec<_> = unused_filtered.into_iter().take(10).collect();

            if display_items.is_empty() {
                respond_or_edit(
                    ctx,
                    command,
                    deferred,
                    responded,
                    &format!(
                        "✨ All registered emojis have been used within the last {days} days!"
                    ),
                )
                .await?;
            } else {
                let mut lines = vec![format!("💤 **Unused Emojis (Inactive for {days}+ days):**")];
                for (idx, item) in display_items.iter().enumerate() {
                    let name = item.name.as_deref().unwrap_or("unknown");
                    let days_str = item
                        .unused_days
                        .map(|d| format!("{d} days"))
                        .unwrap_or_else(|| "never used".to_string());
                    lines.push(format!(
                        "{}. `{}` (ID: {}) — *{}*",
                        idx + 1,
                        name,
                        item.asset_id,
                        days_str
                    ));
                }
                respond_or_edit(ctx, command, deferred, responded, &lines.join("\n")).await?;
            }
        }
        _ => {
            respond_or_edit(ctx, command, deferred, responded, "Unknown subcommand").await?;
        }
    }

    Ok(())
}

async fn handle_sticker_builtin_command(
    ctx: &Context,
    state: &AppState,
    command: &CommandInteraction,
    deferred: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    responded: &std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> anyhow::Result<()> {
    let Some(guild_id) = command.guild_id else {
        respond_or_edit(
            ctx,
            command,
            deferred,
            responded,
            "⚠️ The `/sticker` command can only be used within a server.",
        )
        .await?;
        return Ok(());
    };

    let _ = state.asset_analytics.flush().await;
    let guild_id_str = guild_id.to_string();

    let option = command.data.options.first();
    let period = option
        .and_then(|o| match &o.value {
            serenity::all::CommandDataOptionValue::SubCommand(sub_opts) => sub_opts
                .iter()
                .find(|so| so.name == "period")
                .and_then(|so| match &so.value {
                    serenity::all::CommandDataOptionValue::String(val) => Some(val.as_str()),
                    _ => None,
                }),
            _ => None,
        })
        .unwrap_or("30d");

    let summary = state
        .storage
        .get_asset_usage_summary(
            &guild_id_str,
            Some(crate::asset_analytics::AssetKind::Sticker),
            period,
        )
        .await?;

    let mut lines = vec![format!(
        "🏷️ **Sticker Analytics (Period: {})**\n• Total usages: **{}**\n• Unique stickers used: **{}**",
        summary.period, summary.total_usages, summary.unique_assets_used
    )];

    if !summary.top.is_empty() {
        lines.push("\n**Top Used Stickers:**".to_string());
        for (idx, item) in summary.top.iter().take(5).enumerate() {
            let name = item.name.as_deref().unwrap_or("unknown");
            lines.push(format!(
                "{}. `{}` (ID: {}) — **{}** usages",
                idx + 1,
                name,
                item.asset_id,
                item.period_usage
            ));
        }
    } else {
        lines.push("\n*No sticker usages recorded in this period.*".to_string());
    }

    respond_or_edit(ctx, command, deferred, responded, &lines.join("\n")).await?;
    Ok(())
}

async fn run_event(
    ctx: &Context,

    state: &AppState,

    event_name: &str,

    event: LuaEventContext,

    guild_id: Option<serenity::all::GuildId>,

    channel_id: Option<serenity::all::ChannelId>,

    actor_id: Option<serenity::all::UserId>,
) {
    let guild_id_str = guild_id.map(|g| g.get().to_string());
    let planned_modules = crate::lua::routing::plan_event_routing(
        &state.scripts,
        &state.storage,
        guild_id_str.as_deref(),
        event_name,
    )
    .await;

    for planned in planned_modules {
        if !planned.decision.configured_enabled {
            continue;
        }

        let mut module_event = event.clone();
        if let Some(config) = planned.config {
            module_event.config = config;
        }

        match state
            .scripts
            .execute_event(&planned.module_id, event_name, module_event)
            .await
        {
            Ok(actions) => {
                if let Err(error) = executor::execute_event_actions(
                    ctx,
                    state,
                    &planned.module_id,
                    guild_id,
                    channel_id,
                    actor_id,
                    &actions,
                )
                .await
                {
                    tracing::warn!(module_id = %planned.module_id, event_name, ?error, "event action failed");
                }
            }

            Err(error) if error.is_busy() => {
                state
                    .metrics
                    .lua_events_overloaded_total
                    .fetch_add(1, Ordering::Relaxed);
                tracing::warn!(
                    module_id = %planned.module_id,
                    event_name,
                    guild_id = ?guild_id.map(|g| g.get()),
                    "Lua event shed due to concurrency/capacity saturation"
                );
            }

            Err(error) => {
                tracing::warn!(module_id = %planned.module_id, event_name, ?error, "Lua event failed");
            }
        }
    }
}

fn options_to_json(options: &[CommandDataOption]) -> Value {
    let mut object = Map::new();

    for option in options {
        object.insert(option.name.clone(), option_value_to_json(&option.value));
    }

    Value::Object(object)
}

fn option_value_to_json(value: &CommandDataOptionValue) -> Value {
    match value {
        CommandDataOptionValue::Autocomplete { value, .. }
        | CommandDataOptionValue::String(value) => Value::String(value.clone()),

        CommandDataOptionValue::Boolean(value) => Value::Bool(*value),

        CommandDataOptionValue::Integer(value) => json!(value),

        CommandDataOptionValue::Number(value) => json!(value),

        CommandDataOptionValue::SubCommand(options)
        | CommandDataOptionValue::SubCommandGroup(options) => options_to_json(options),

        CommandDataOptionValue::Attachment(value) => Value::String(value.get().to_string()),

        CommandDataOptionValue::Channel(value) => Value::String(value.get().to_string()),

        CommandDataOptionValue::Mentionable(value) => Value::String(value.get().to_string()),

        CommandDataOptionValue::Role(value) => Value::String(value.get().to_string()),

        CommandDataOptionValue::User(value) => Value::String(value.get().to_string()),

        CommandDataOptionValue::Unknown(value) => json!(value),

        _ => Value::Null,
    }
}

async fn respond_ephemeral(
    ctx: &Context,

    command: &CommandInteraction,

    content: &str,
) -> anyhow::Result<()> {
    command
        .create_response(
            &ctx.http,
            CreateInteractionResponse::Message(
                CreateInteractionResponseMessage::new()
                    .content(content)
                    .ephemeral(true)
                    .allowed_mentions(CreateAllowedMentions::new()),
            ),
        )
        .await?;

    Ok(())
}
