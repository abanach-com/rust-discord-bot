use anyhow::{Result, anyhow};
use serenity::{
    all::{ChannelId, GuildId, Permissions, RoleId, UserId},
    builder::{CreateAllowedMentions, CreateMessage},
    client::Context,
};

use crate::{
    AppState,
    lua::{ProgressionMetric as LuaProgressionMetric, ProgressionOperation},
    storage::{
        AdjustMemberProgressParams, CoinTransferOutcome, DailyClaimOutcome, ProgressMetric,
        ReputationGrantOutcome, Storage,
        noctis_economy::{self, BankMove, ReputationGive},
        total_xp_for_level,
    },
};

#[derive(Clone, Copy)]
pub struct ProgressionExecutionContext {
    guild_id: Option<GuildId>,
    channel_id: Option<ChannelId>,
    actor_id: Option<UserId>,
    actor_permissions: Permissions,
    command_context: bool,
}

impl ProgressionExecutionContext {
    pub const fn new(
        guild_id: Option<GuildId>,
        channel_id: Option<ChannelId>,
        actor_id: Option<UserId>,
        actor_permissions: Permissions,
        command_context: bool,
    ) -> Self {
        Self {
            guild_id,
            channel_id,
            actor_id,
            actor_permissions,
            command_context,
        }
    }
}

#[derive(Clone, Debug)]
pub struct GuildRoleHierarchySnapshot {
    pub roles: std::collections::HashMap<RoleId, serenity::all::Role>,
    pub bot_highest_rank: (u16, u64),
}

impl GuildRoleHierarchySnapshot {
    pub async fn fetch(ctx: &Context, state: &AppState, guild_id: GuildId) -> Result<Self> {
        if state.config.is_offline_mode()
            && let Some(guild) = ctx.cache.guild(guild_id)
        {
            let roles = guild.roles.clone();
            let bot_id = ctx.cache.current_user().id;
            let bot_rank = guild
                .members
                .get(&bot_id)
                .map(|m| crate::discord::executor::member_rank(m, &roles))
                .unwrap_or((0, guild_id.get()));
            return Ok(Self {
                roles,
                bot_highest_rank: bot_rank,
            });
        }

        let guild = guild_id.to_partial_guild(&ctx.http).await?;
        let bot_id = {
            let id = ctx.cache.current_user().id;
            if id.get() == 0 {
                ctx.http
                    .get_current_user()
                    .await
                    .map(|u| u.id)
                    .unwrap_or(id)
            } else {
                id
            }
        };
        let bot = guild_id.member(&ctx.http, bot_id).await?;
        let bot_rank = crate::discord::executor::member_rank(&bot, &guild.roles);

        Ok(Self {
            roles: guild.roles,
            bot_highest_rank: bot_rank,
        })
    }

    pub fn is_safe_role_reward(&self, role_id: RoleId) -> bool {
        let Some(role) = self.roles.get(&role_id) else {
            return false;
        };
        if role.managed {
            return false;
        }
        if crate::discord::reaction_roles::is_privileged_role_permissions(role.permissions) {
            return false;
        }
        if !crate::discord::executor::rank_is_higher(
            self.bot_highest_rank,
            crate::discord::executor::role_rank(role),
        ) {
            return false;
        }
        true
    }
}

pub async fn is_safe_automatic_role_reward(
    ctx: &Context,
    state: &AppState,
    guild_id: GuildId,
    role_id: RoleId,
) -> bool {
    match GuildRoleHierarchySnapshot::fetch(ctx, state, guild_id).await {
        Ok(snapshot) => snapshot.is_safe_role_reward(role_id),
        Err(err) => {
            tracing::warn!(
                guild_id = %guild_id,
                role_id = %role_id,
                error = %err,
                "Denied progression role reward: failed to fetch role hierarchy snapshot"
            );
            false
        }
    }
}

pub(super) fn is_operation_permitted(module_id: &str, operation: &ProgressionOperation) -> bool {
    let is_progression = module_id == "progression";
    let is_economy_allowed = module_id == "economy"
        && matches!(
            operation,
            ProgressionOperation::Balance { .. } | ProgressionOperation::Transfer { .. }
        );
    is_progression || is_economy_allowed
}

fn noctis_economy_pool<'a>(state: &'a AppState, guild: &str) -> Option<&'a sqlx::PgPool> {
    let Storage::Postgres(store) = &state.storage else {
        return None;
    };
    crate::storage::community_progression::enabled_for_guild(guild).then(|| store.pool())
}

pub async fn execute(
    ctx: &Context,
    state: &AppState,
    module_id: &str,
    execution: ProgressionExecutionContext,
    operation: &ProgressionOperation,
) -> Result<Option<String>> {
    let ProgressionExecutionContext {
        guild_id,
        channel_id,
        actor_id,
        actor_permissions,
        command_context,
    } = execution;
    if !is_operation_permitted(module_id, operation) {
        return Err(anyhow!(
            "progression operations are reserved for the trusted progression module"
        ));
    }
    if operation.requires_manage_guild()
        && (!command_context || !has_manage_guild(actor_permissions))
    {
        return Err(anyhow!(
            "progression adjustment requires a user command with Manage Server permission"
        ));
    }

    let guild_id = guild_id.ok_or_else(|| anyhow!("ta operacja wymaga serwera"))?;
    let actor_id = actor_id.ok_or_else(|| anyhow!("this operation requires a user"))?;
    let guild_key = guild_id.get().to_string();
    let actor_key = actor_id.get().to_string();

    match operation {
        ProgressionOperation::AwardMessageXp {
            amount,
            cooldown_seconds,
            announce_level_up,
            level_up_message,
            role_rewards,
        } => {
            let award = state
                .storage
                .award_message_xp(
                    &guild_key,
                    &actor_key,
                    i64::from(*amount),
                    *cooldown_seconds,
                )
                .await?;

            // If on cooldown (no XP awarded) and no level-up, avoid redundant SQL & Discord REST queries
            if award.awarded == 0 && !award.leveled_up() {
                return Ok(None);
            }

            let imported_tiers =
                if crate::storage::community_progression::enabled_for_guild(&guild_key)
                    && let crate::storage::Storage::Postgres(store) = &state.storage
                {
                    super::noctis_tiers::reconcile(ctx, store.pool(), guild_id, &[&actor_key])
                        .await?
                } else {
                    false
                };

            let mut candidate_rewards: Vec<(&crate::lua::LevelRoleReward, RoleId)> = Vec::new();
            for reward in role_rewards.iter().filter(|_| !imported_tiers) {
                if reward.level <= award.profile.level
                    && let Ok(role_id) = reward.role_id.parse::<u64>()
                {
                    candidate_rewards.push((reward, RoleId::new(role_id)));
                }
            }

            let mut granted_roles = Vec::new();
            if !candidate_rewards.is_empty() {
                let cached_member_roles = ctx
                    .cache
                    .guild(guild_id)
                    .and_then(|g| g.members.get(&actor_id).map(|m| m.roles.clone()));

                if let Some(ref roles) = cached_member_roles {
                    candidate_rewards
                        .retain(|(_reward, role_snowflake)| !roles.contains(role_snowflake));
                }

                if !candidate_rewards.is_empty() {
                    // Single O(1) query for all granted role rewards for this member
                    let already_granted_set = state
                        .storage
                        .get_granted_role_rewards(&guild_key, &actor_key)
                        .await?;

                    candidate_rewards
                        .retain(|(reward, _)| !already_granted_set.contains(&reward.role_id));

                    if !candidate_rewards.is_empty() {
                        // Single O(1) snapshot of guild roles and bot hierarchy
                        let snapshot = match GuildRoleHierarchySnapshot::fetch(ctx, state, guild_id)
                            .await
                        {
                            Ok(s) => Some(s),
                            Err(err) => {
                                tracing::warn!(
                                    guild_id = %guild_id,
                                    error = %err,
                                    "Failed to fetch role hierarchy snapshot for progression role rewards; failing closed"
                                );
                                None
                            }
                        };

                        if let Some(snapshot) = snapshot {
                            for (reward, role_snowflake) in candidate_rewards {
                                if !snapshot.is_safe_role_reward(role_snowflake) {
                                    tracing::warn!(
                                        guild_id = %guild_id,
                                        user_id = %actor_id,
                                        role_id = %reward.role_id,
                                        "Denied unsafe progression role reward"
                                    );
                                    continue;
                                }

                                if let Err(err) = ctx
                                    .http
                                    .add_member_role(
                                        guild_id,
                                        actor_id,
                                        role_snowflake,
                                        Some("Level reached in progression system"),
                                    )
                                    .await
                                {
                                    tracing::warn!(
                                        guild_id = %guild_id,
                                        user_id = %actor_id,
                                        role_id = %reward.role_id,
                                        error = %err,
                                        "Failed to assign level-up reward role"
                                    );
                                } else {
                                    granted_roles.push(reward.role_id.clone());
                                    let _ = state
                                        .storage
                                        .record_role_reward_granted(
                                            &guild_key,
                                            &actor_key,
                                            &reward.role_id,
                                            reward.level as i64,
                                        )
                                        .await;
                                    state
                                        .storage
                                        .record_audit(
                                            Some(&guild_key),
                                            Some(&actor_key),
                                            module_id,
                                            "level_role_reward_granted",
                                            serde_json::json!({
                                                "user_id": actor_key,
                                                "level": reward.level,
                                                "role_id": reward.role_id,
                                            }),
                                        )
                                        .await?;
                                }
                            }
                        }
                    }
                }
            }

            if award.leveled_up() {
                state
                    .storage
                    .record_audit(
                        Some(&guild_key),
                        Some(&actor_key),
                        module_id,
                        "member_level_up",
                        serde_json::json!({
                            "user_id": actor_key,
                            "previous_level": award.previous_level,
                            "level": award.profile.level,
                            "xp": award.profile.xp,
                        }),
                    )
                    .await?;

                if *announce_level_up && let Some(channel_id) = channel_id {
                    let template = level_up_message
                        .as_deref()
                        .unwrap_or("🎉 {user} has reached level **{level}**! Total XP: **{xp}**.");
                    let mut content = template
                        .replace("{user}", &format!("<@{}>", actor_id.get()))
                        .replace("{level}", &award.profile.level.to_string())
                        .replace("{xp}", &award.profile.xp.to_string());
                    if !granted_roles.is_empty() {
                        let roles_str = granted_roles
                            .iter()
                            .map(|r| format!("<@&{r}>"))
                            .collect::<Vec<_>>()
                            .join(" ");
                        content.push_str(&format!("\n🎖️ Nowe odblokowane role: {roles_str}"));
                    }
                    channel_id
                        .send_message(
                            &ctx.http,
                            CreateMessage::new()
                                .content(content)
                                .allowed_mentions(CreateAllowedMentions::new()),
                        )
                        .await?;
                }
            }

            Ok(None)
        }
        ProgressionOperation::Profile { user_id } => {
            let target = user_id.as_deref().unwrap_or(&actor_key);
            let profile = state
                .storage
                .get_member_progress(&guild_key, target)
                .await?;
            let uses_cubic = match noctis_economy_pool(state, &guild_key) {
                Some(pool) => {
                    crate::storage::community_progression::cubic_enabled(pool, &guild_key).await?
                }
                None => false,
            };
            let (level, threshold): (i32, fn(i32) -> i64) = if uses_cubic {
                (
                    crate::storage::community_progression::cubic_level(profile.xp),
                    crate::storage::community_progression::cubic_threshold,
                )
            } else {
                (profile.level, total_xp_for_level)
            };
            let level_floor = threshold(level);
            let next_level = threshold(level.saturating_add(1));
            let current_progress = profile.xp.saturating_sub(level_floor);
            let required_progress = next_level.saturating_sub(level_floor).max(1);
            let bar = render_progress_bar(current_progress, required_progress, 10);

            Ok(Some(format!(
                "👤 **Profile of <@{target}>**\nLevel: **{}** {bar}\nXP: **{}** / **{}** to next level (**{}** XP remaining)\nCoins: **{}**\nReputation: **{}**\nMessages: **{}**\nDaily streak: **{}**",
                level,
                current_progress,
                required_progress,
                required_progress.saturating_sub(current_progress),
                profile.coins,
                profile.reputation,
                profile.messages,
                profile.daily_streak,
            )))
        }
        ProgressionOperation::Balance { user_id } => {
            let target = user_id.as_deref().unwrap_or(&actor_key);
            if target == actor_key
                && crate::storage::community_progression::enabled_for_guild(&guild_key)
            {
                let (wallet, bank) = state.storage.wallet_and_bank(&guild_key, target).await?;
                return Ok(Some(format!("Wallet **{wallet}** coins, bank **{bank}**.")));
            }
            let profile = state
                .storage
                .get_member_progress(&guild_key, target)
                .await?;

            Ok(Some(format!(
                "🪙 **Saldo <@{target}>:** {} monet\nSeria daily: **{}**",
                profile.coins, profile.daily_streak,
            )))
        }
        ProgressionOperation::Leaderboard { metric, limit } => {
            let metric = storage_metric(*metric);
            let profiles = state
                .storage
                .progression_leaderboard(&guild_key, metric, *limit)
                .await?;

            if profiles.is_empty() {
                return Ok(Some("Ranking jest jeszcze pusty.".to_owned()));
            }

            let mut lines = Vec::with_capacity(profiles.len() + 1);
            lines.push(format!("🏆 **Leaderboard by {}**", metric.label()));
            for (index, profile) in profiles.iter().enumerate() {
                let position = match index {
                    0 => "🥇".to_owned(),
                    1 => "🥈".to_owned(),
                    2 => "🥉".to_owned(),
                    _ => format!("`{}.`", index + 1),
                };
                lines.push(format!(
                    "{position} <@{}> — **{}** {}",
                    profile.user_id,
                    metric.value(profile),
                    metric.label(),
                ));
            }
            Ok(Some(lines.join("\n")))
        }
        ProgressionOperation::Daily {
            base_reward,
            streak_bonus,
            max_streak_bonus,
        } => {
            let outcome = state
                .storage
                .claim_daily(
                    &guild_key,
                    &actor_key,
                    i64::from(*base_reward),
                    i64::from(*streak_bonus),
                    i32::from(*max_streak_bonus),
                )
                .await?;

            match outcome {
                DailyClaimOutcome::Claimed {
                    profile,
                    reward,
                    next_claim_at,
                } => {
                    state
                        .storage
                        .record_audit(
                            Some(&guild_key),
                            Some(&actor_key),
                            module_id,
                            "daily_claimed",
                            serde_json::json!({
                                "reward": reward,
                                "streak": profile.daily_streak,
                                "balance": profile.coins,
                            }),
                        )
                        .await?;
                    Ok(Some(format!(
                        "🎁 You claimed **{reward}** coins.\nBalance: **{}**\nStreak: **{} days**\nNext daily: <t:{}:R>",
                        profile.coins,
                        profile.daily_streak,
                        next_claim_at.as_second(),
                    )))
                }
                DailyClaimOutcome::Cooldown {
                    profile,
                    next_claim_at,
                } => Ok(Some(format!(
                    "Daily is not yet available. Next reward: <t:{}:R>.\nCurrent balance: **{}** coins.",
                    next_claim_at.as_second(),
                    profile.coins,
                ))),
            }
        }
        ProgressionOperation::Transfer { user_id, amount } => {
            let amount = i64::try_from(*amount).map_err(|_| anyhow!("amount is too large"))?;
            match state
                .storage
                .transfer_coins(&guild_key, &actor_key, user_id, amount)
                .await?
            {
                CoinTransferOutcome::Completed(transfer) => {
                    let _ = state.guild_events.send(crate::state::GuildRealtimeEvent {
                        guild_id: guild_key.clone(),
                        event_type: "audit_entry".to_string(),
                        payload: serde_json::json!({
                            "module_id": module_id,
                            "event": "coins_transferred",
                        }),
                    });
                    Ok(Some(format!(
                        "✅ Transferred **{}** coins to <@{}>. Your balance: **{}**.",
                        transfer.amount, user_id, transfer.sender.coins,
                    )))
                }
                CoinTransferOutcome::InsufficientFunds { balance } => Ok(Some(format!(
                    "Insufficient coins. Current balance: **{balance}**."
                ))),
                CoinTransferOutcome::SameAccount => {
                    Ok(Some("You cannot send coins to yourself.".to_owned()))
                }
            }
        }
        ProgressionOperation::BankMove { deposit, amount } => {
            anyhow::ensure!(command_context, "bank moves require an interactive command");
            if !crate::storage::community_progression::enabled_for_guild(&guild_key) {
                return Ok(Some(
                    "Bank storage is unavailable on this server.".to_owned(),
                ));
            }
            let amount = amount.map(i64::try_from).transpose()?;
            match state
                .storage
                .move_bank(&guild_key, &actor_key, *deposit, amount)
                .await?
            {
                BankMove::Applied {
                    amount,
                    wallet,
                    bank,
                } => Ok(Some(format!(
                    "Moved **{amount}** coins. Wallet **{wallet}**, bank **{bank}**."
                ))),
                BankMove::Insufficient { available } => Ok(Some(format!(
                    "Insufficient funds. Available **{available}**."
                ))),
            }
        }
        ProgressionOperation::ReputationHistory => {
            anyhow::ensure!(
                command_context,
                "reputation history requires an interactive command"
            );
            let Some(pool) = noctis_economy_pool(state, &guild_key) else {
                return Ok(Some(
                    "Reputation history is unavailable on this server.".to_owned(),
                ));
            };
            let rows = noctis_economy::reputation_history(pool, &guild_key, &actor_key).await?;
            if rows.is_empty() {
                return Ok(Some("You have no recorded reputation grants.".to_owned()));
            }
            let lines = rows
                .into_iter()
                .map(|row| {
                    let reason = row
                        .reason
                        .unwrap_or_default()
                        .chars()
                        .filter(|ch| {
                            !ch.is_control()
                                && !matches!(
                                    ch,
                                    '<' | '>' | '@' | '`' | '*' | '_' | '~' | '|' | '[' | ']'
                                )
                        })
                        .take(100)
                        .collect::<String>();
                    format!(
                        "<t:{}:d> · <@{}> · {reason}",
                        row.created_at.as_second(),
                        row.giver_user_id
                    )
                })
                .collect::<Vec<_>>();
            Ok(Some(lines.join("\n")))
        }
        ProgressionOperation::GiveReputation {
            user_id,
            reason,
            amount,
            cooldown_seconds,
        } => {
            anyhow::ensure!(
                command_context,
                "giving reputation requires an interactive command"
            );
            if let Some(pool) = noctis_economy_pool(state, &guild_key) {
                let target = UserId::new(super::noctis_community::snowflake(user_id)?);
                if target != actor_id && guild_id.member(&ctx.http, target).await?.user.bot {
                    return Ok(Some(
                        "You can give reputation to server members only.".to_owned(),
                    ));
                }
                return Ok(Some(
                    match noctis_economy::give_reputation(
                        pool,
                        &guild_key,
                        &actor_key,
                        user_id,
                        i64::from(*amount),
                        *cooldown_seconds,
                        reason.as_deref(),
                    )
                    .await?
                    {
                        ReputationGive::Granted(total) => format!(
                            "Added **{amount}** reputation to <@{user_id}>. Total **{total}**."
                        ),
                        ReputationGive::Cooldown(next) => format!(
                            "You can give reputation to this member again <t:{}:R>.",
                            next.as_second()
                        ),
                        ReputationGive::SameAccount => {
                            "You cannot give reputation to yourself.".to_owned()
                        }
                    },
                ));
            }
            match state
                .storage
                .give_reputation(
                    &guild_key,
                    &actor_key,
                    user_id,
                    i64::from(*amount),
                    *cooldown_seconds,
                )
                .await?
            {
                ReputationGrantOutcome::Granted {
                    profile,
                    amount,
                    next_available_at,
                } => {
                    state
                        .storage
                        .record_audit(
                            Some(&guild_key),
                            Some(&actor_key),
                            module_id,
                            "reputation_given",
                            serde_json::json!({
                                "target_user_id": user_id,
                                "amount": amount,
                                "target_reputation": profile.reputation,
                            }),
                        )
                        .await?;
                    Ok(Some(format!(
                        "💚 Added **{amount}** reputation to <@{user_id}>. Total reputation: **{}**.\nNext reputation grant: <t:{}:R>.",
                        profile.reputation,
                        next_available_at.as_second(),
                    )))
                }
                ReputationGrantOutcome::Cooldown { next_available_at } => Ok(Some(format!(
                    "You can give reputation again <t:{}:R>.",
                    next_available_at.as_second(),
                ))),
                ReputationGrantOutcome::SameAccount => {
                    Ok(Some("You cannot give reputation to yourself.".to_owned()))
                }
            }
        }
        ProgressionOperation::Adjust {
            user_id,
            xp_delta,
            coins_delta,
            reputation_delta,
            reason,
        } => {
            let profile = state
                .storage
                .adjust_member_progress_with_audit(AdjustMemberProgressParams {
                    guild_id: &guild_key,
                    user_id,
                    xp_delta: *xp_delta,
                    coins_delta: *coins_delta,
                    reputation_delta: *reputation_delta,
                    actor_id: Some(&actor_key),
                    reason: reason.as_deref(),
                })
                .await?;

            Ok(Some(format!(
                "✅ Zaktualizowano <@{user_id}>: poziom **{}**, XP **{}**, monety **{}**, reputacja **{}**.",
                profile.level, profile.xp, profile.coins, profile.reputation,
            )))
        }
    }
}

const fn storage_metric(metric: LuaProgressionMetric) -> ProgressMetric {
    match metric {
        LuaProgressionMetric::Xp => ProgressMetric::Xp,
        LuaProgressionMetric::Coins => ProgressMetric::Coins,
        LuaProgressionMetric::Reputation => ProgressMetric::Reputation,
        LuaProgressionMetric::Messages => ProgressMetric::Messages,
    }
}

fn has_manage_guild(permissions: Permissions) -> bool {
    permissions.contains(Permissions::ADMINISTRATOR)
        || permissions.contains(Permissions::MANAGE_GUILD)
}

#[must_use]
pub fn render_progress_bar(current: i64, required: i64, length: usize) -> String {
    let ratio = if required <= 0 {
        1.0
    } else {
        (current as f64 / required as f64).clamp(0.0, 1.0)
    };
    let filled = (ratio * length as f64).round() as usize;
    let empty = length.saturating_sub(filled);
    format!(
        "[{}{}] {:.1}%",
        "▰".repeat(filled),
        "▱".repeat(empty),
        ratio * 100.0
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_progress_bar_calculations() {
        assert_eq!(render_progress_bar(0, 100, 10), "[▱▱▱▱▱▱▱▱▱▱] 0.0%");
        assert_eq!(render_progress_bar(50, 100, 10), "[▰▰▰▰▰▱▱▱▱▱] 50.0%");
        assert_eq!(render_progress_bar(100, 100, 10), "[▰▰▰▰▰▰▰▰▰▰] 100.0%");
        assert_eq!(render_progress_bar(150, 100, 10), "[▰▰▰▰▰▰▰▰▰▰] 100.0%");
    }

    #[test]
    fn test_progression_operation_permissions() {
        let balance = ProgressionOperation::Balance { user_id: None };
        let transfer = ProgressionOperation::Transfer {
            user_id: "123".to_owned(),
            amount: 50,
        };
        let adjust = ProgressionOperation::Adjust {
            user_id: "123".to_owned(),
            xp_delta: 10,
            coins_delta: 0,
            reputation_delta: 0,
            reason: None,
        };
        let daily = ProgressionOperation::Daily {
            base_reward: 100,
            streak_bonus: 10,
            max_streak_bonus: 30,
        };

        // progression module has full access
        assert!(is_operation_permitted("progression", &balance));
        assert!(is_operation_permitted("progression", &transfer));
        assert!(is_operation_permitted("progression", &adjust));
        assert!(is_operation_permitted("progression", &daily));

        // economy module is only permitted Balance and Transfer
        assert!(is_operation_permitted("economy", &balance));
        assert!(is_operation_permitted("economy", &transfer));
        assert!(!is_operation_permitted("economy", &adjust));
        assert!(!is_operation_permitted("economy", &daily));

        // untrusted / other modules are denied
        assert!(!is_operation_permitted("achievements", &balance));
        assert!(!is_operation_permitted("achievements", &adjust));
        assert!(!is_operation_permitted("fun", &balance));
    }
}
