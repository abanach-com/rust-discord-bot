use std::collections::BTreeSet;

use anyhow::Result;
use serenity::all::{Context, GuildId, Permissions, RoleId, UserId};
use sqlx::PgPool;

use super::noctis_community::snowflake;
use super::progression::GuildRoleHierarchySnapshot;

#[derive(sqlx::FromRow)]
struct Tier {
    level: i32,
    role_id: String,
    remove_previous: bool,
}

fn desired(tiers: &[Tier], level: i32) -> (BTreeSet<&str>, BTreeSet<&str>) {
    let cutoff = tiers
        .iter()
        .filter(|tier| tier.remove_previous && tier.level <= level)
        .map(|tier| tier.level)
        .max()
        .unwrap_or(0);
    let add: BTreeSet<&str> = tiers
        .iter()
        .filter(|tier| (cutoff..=level).contains(&tier.level))
        .map(|tier| tier.role_id.as_str())
        .collect();
    let remove = tiers
        .iter()
        .filter(|tier| tier.level < cutoff && !add.contains(tier.role_id.as_str()))
        .map(|tier| tier.role_id.as_str())
        .collect();
    (add, remove)
}

fn changes(tiers: &[Tier], level: i32, held: &[RoleId]) -> Result<(Vec<RoleId>, Vec<RoleId>)> {
    let (add, remove) = desired(tiers, level);
    let parse = |ids: BTreeSet<&str>| {
        ids.into_iter()
            .map(|id| snowflake(id).map(RoleId::new))
            .collect::<Result<Vec<_>>>()
    };
    Ok((
        parse(add)?
            .into_iter()
            .filter(|role| !held.contains(role))
            .collect(),
        parse(remove)?
            .into_iter()
            .filter(|role| held.contains(role))
            .collect(),
    ))
}

pub(super) async fn reconcile(
    ctx: &Context,
    pool: &PgPool,
    guild_id: GuildId,
    users: &[&str],
) -> Result<bool> {
    let guild_key = guild_id.to_string();
    let tiers: Vec<Tier> = sqlx::query_as(
        "SELECT level, role_id, COALESCE(to_jsonb(r)->'remove_previous' = 'true'::JSONB, false) AS remove_previous
         FROM level_rewards r WHERE guild_id = $1 ORDER BY level LIMIT 100",
    )
    .bind(&guild_key)
    .fetch_all(pool)
    .await?;
    if tiers.is_empty() {
        return Ok(false);
    }

    let levels: Vec<(String, i32)> = sqlx::query_as(
        "SELECT user_id, level FROM member_xp_details WHERE guild_id = $1 AND user_id = ANY($2)",
    )
    .bind(&guild_key)
    .bind(users)
    .fetch_all(pool)
    .await?;
    let mut needs_reconcile = Vec::new();
    for (user, level) in levels {
        let user = UserId::new(snowflake(&user)?);
        if let Some(roles) = ctx.cache.guild(guild_id).and_then(|guild| {
            guild
                .members
                .get(&user)
                .map(|member| member.roles.clone())
                .or_else(|| {
                    guild
                        .voice_states
                        .get(&user)?
                        .member
                        .as_ref()
                        .map(|member| member.roles.clone())
                })
        }) {
            let (add, remove) = changes(&tiers, level, &roles)?;
            if add.is_empty() && remove.is_empty() {
                continue;
            }
        }
        needs_reconcile.push((user, level));
    }
    if needs_reconcile.is_empty() {
        return Ok(true);
    }
    let partial = guild_id.to_partial_guild(&ctx.http).await?;
    let bot_id = ctx.cache.current_user().id;
    let bot = guild_id.member(&ctx.http, bot_id).await?;
    let permissions = bot
        .roles
        .iter()
        .filter_map(|role| partial.roles.get(role))
        .fold(
            partial
                .roles
                .get(&RoleId::new(guild_id.get()))
                .map_or(Permissions::empty(), |r| r.permissions),
            |permissions, role| permissions | role.permissions,
        );
    if !permissions.intersects(Permissions::MANAGE_ROLES | Permissions::ADMINISTRATOR) {
        return Ok(true);
    }

    let snapshot = GuildRoleHierarchySnapshot {
        bot_highest_rank: super::executor::member_rank(&bot, &partial.roles),
        roles: partial.roles,
    };
    for (user, level) in needs_reconcile.into_iter().take(25) {
        let lock = super::companion::get_user_lock(&guild_key, &user.to_string());
        let _guard = lock.lock().await;
        // A more recent award may have changed the ladder between the initial
        // read and this lock. Read the current level and roles before acting.
        let current: Option<i32> = sqlx::query_scalar(
            "SELECT level FROM member_xp_details WHERE guild_id = $1 AND user_id = $2",
        )
        .bind(&guild_key)
        .bind(user.to_string())
        .fetch_optional(pool)
        .await?;
        let Some(level) = current.filter(|current| *current >= level) else {
            continue;
        };
        let member = match guild_id.member(&ctx.http, user).await {
            Ok(member) if !member.user.bot => member,
            _ => continue,
        };
        let (add, remove) = changes(&tiers, level, &member.roles)?;
        let mut safe_to_remove = true;
        for role in add {
            if !snapshot.is_safe_role_reward(role) {
                safe_to_remove = false;
                continue;
            }
            if let Err(error) = ctx
                .http
                .add_member_role(guild_id, user, role, Some("Noctis XP tier"))
                .await
            {
                tracing::warn!(%error, "XP tier role grant failed");
                safe_to_remove = false;
            }
        }
        if safe_to_remove {
            for role in remove
                .into_iter()
                .filter(|id| snapshot.is_safe_role_reward(*id))
            {
                if let Err(error) = ctx
                    .http
                    .remove_member_role(guild_id, user, role, Some("Noctis XP tier"))
                    .await
                {
                    tracing::warn!(%error, "XP tier role removal failed");
                }
            }
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highest_replace_tier_keeps_its_peers_and_later_additive_roles() {
        let tier = |level, role: &str, remove_previous| Tier {
            level,
            role_id: role.into(),
            remove_previous,
        };
        let tiers = [
            tier(1, "11", false),
            tier(2, "12", true),
            tier(2, "13", false),
            tier(3, "14", false),
        ];
        assert_eq!(
            desired(&tiers, 1),
            (BTreeSet::from(["11"]), BTreeSet::new())
        );
        assert_eq!(
            desired(&tiers, 3),
            (BTreeSet::from(["12", "13", "14"]), BTreeSet::from(["11"]))
        );
        assert_eq!(
            changes(
                &tiers,
                3,
                &[RoleId::new(11), RoleId::new(12), RoleId::new(99)]
            )
            .unwrap(),
            (
                vec![RoleId::new(13), RoleId::new(14)],
                vec![RoleId::new(11)]
            )
        );
    }
}
