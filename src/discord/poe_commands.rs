use std::fmt::Write as _;

use anyhow::{Context as _, Result};
use serenity::all::{GuildId, UserId};

use crate::{
    AppState,
    integrations::providers::gaming_hub::{
        CatalogStatus, CurrencyQuote, EconomyCategory, PoeGame, global_poe_economy, market,
        member_profiles,
        pob::{GuildMember, PostgresPlanner},
    },
    lua::{MemberLinksOperation, PoeOperation, host_actions::escape_mentions},
    storage::{LinkedAccountConflict, Storage},
};

pub(super) async fn execute(
    state: &AppState,
    guild: GuildId,
    actor: UserId,
    game: PoeGame,
    operation: &PoeOperation,
) -> Result<Option<String>> {
    if operation.policy_key() == "poe_watch" {
        return execute_watch(state, guild, actor, game, operation)
            .await
            .map(Some);
    }
    let game_name = game.namespace();
    let result = match operation {
        PoeOperation::PlannerList => {
            let Storage::Postgres(store) = &state.storage else {
                return Ok(Some("The PoB planner requires PostgreSQL.".to_owned()));
            };
            let guild = guild.to_string();
            let actor = actor.to_string();
            let member = GuildMember::new(&guild, &actor)?;
            let builds = PostgresPlanner::new(store.pool())
                .list(member, game, 12)
                .await?;
            let mut rows = vec![format!("PoB builds for {game_name}")];
            for build in builds {
                rows.push(format!(
                    "#{} {} ({})",
                    build.id,
                    display_text(&build.title),
                    build.visibility
                ));
            }
            if rows.len() == 1 {
                rows.push("No builds are visible.".to_owned());
            }
            rows.join("\n")
        }
        PoeOperation::League { league } => {
            let data = global_poe_economy()?.leagues(game).await?;
            let selected = match league.as_deref() {
                Some(name) => data.value.iter().find(|entry| {
                    entry.name.eq_ignore_ascii_case(name) || entry.id.eq_ignore_ascii_case(name)
                }),
                None => data.value.first(),
            };
            let selected = selected.context("No matching league for this game")?;
            format!(
                "{} economy league: {}{}",
                game_name,
                display_text(&selected.name),
                freshness(data.status)
            )
        }
        PoeOperation::Price { item, league } => {
            let data = global_poe_economy()?
                .prices(game, league.as_deref(), EconomyCategory::Currency)
                .await?;
            let mut rows = vec![format!(
                "{} market for {}{}",
                game_name,
                display_text(&data.value.league),
                freshness(data.status)
            )];
            if let Some(item) = item {
                rows.push(price(
                    data.value.lookup(item).context("Currency not found")?,
                ));
            } else {
                rows.extend(data.value.quotes().take(10).map(price));
            }
            rows.join("\n")
        }
        PoeOperation::Trend { item, league } => {
            let data = global_poe_economy()?
                .prices(game, league.as_deref(), EconomyCategory::Currency)
                .await?;
            let quote = data.value.lookup(item).context("Currency not found")?;
            let mut reply = format!(
                "{} trend for {}{}\n{}",
                game_name,
                display_text(&data.value.league),
                freshness(data.status),
                trend(quote)
            );
            if let Storage::Postgres(store) = &state.storage {
                match market::recent_trend_prices(
                    store.pool(),
                    game,
                    &data.value.league,
                    &quote.name,
                )
                .await
                {
                    Ok(points) => {
                        for point in points {
                            write!(
                                reply,
                                "\nRecorded <t:{}:f> · {:.2} Chaos Orbs",
                                point.captured_at.as_second(),
                                point.price
                            )?;
                        }
                    }
                    Err(_) => reply.push_str("\nRecorded prices are temporarily unavailable."),
                }
            }
            reply
        }
        PoeOperation::WatchList
        | PoeOperation::WatchSet { .. }
        | PoeOperation::WatchRemove { .. } => {
            unreachable!("watch operations are handled before market reads")
        }
    };
    Ok(Some(result))
}

async fn execute_watch(
    state: &AppState,
    guild: GuildId,
    actor: UserId,
    game: PoeGame,
    operation: &PoeOperation,
) -> Result<String> {
    let Storage::Postgres(store) = &state.storage else {
        return Ok("Price watches require PostgreSQL.".to_owned());
    };
    let guild = guild.to_string();
    let user = actor.to_string();
    let member = GuildMember::new(&guild, &user)?;
    let pool = store.pool();
    let game_label = game.namespace();
    let text = match operation {
        PoeOperation::WatchList => {
            let watches = market::watches(pool, member, game)
                .await
                .map_err(watch_storage_error)?;
            if watches.is_empty() {
                return Ok(format!(
                    "You have no {game_label} price watches in this server."
                ));
            }
            let mut rows = vec![format!("Your {game_label} price watches")];
            for watch in watches {
                let status = match (watch.enabled, watch.direction.as_deref(), watch.threshold) {
                    (true, Some(direction), Some(threshold)) => {
                        let mut text = format!("{direction} {threshold} Chaos Orbs");
                        if watch.matched {
                            text.push_str(" · matched");
                            if let Some(status) = watch.notification_status.as_deref() {
                                text.push_str(match status {
                                    "pending" => " · DM pending",
                                    "sent" => " · DM sent",
                                    "unavailable" | "rejected" => " · DM unavailable",
                                    "expired" => " · DM expired",
                                    _ => " · DM delivery unconfirmed",
                                });
                            }
                        }
                        text
                    }
                    _ => "disabled".to_owned(),
                };
                rows.push(format!(
                    "{} / {} · {status}",
                    display_text(&watch.league),
                    display_text(&watch.item_key)
                ));
            }
            rows.join("\n")
        }
        PoeOperation::WatchSet {
            league,
            item,
            direction,
            threshold,
        } => {
            let league = market::league_key(game, league)?;
            let item = market::item_key(item)?;
            if market::save_watch(
                pool,
                member,
                game,
                market::WatchInput {
                    league: &league,
                    item: &item,
                    direction: *direction,
                    threshold: *threshold,
                },
            )
            .await
            .map_err(watch_storage_error)?
            .is_none()
            {
                return Ok("Price watch limit reached.".to_owned());
            }
            let settings = state
                .storage
                .get_module_settings(&guild, "poe_economy")
                .await
                .map_err(watch_storage_error)?;
            let delivery =
                if settings.is_some_and(|settings| settings.config["watch_dms_enabled"] == true) {
                    "Matching alerts are sent by DM."
                } else {
                    "DM alerts are disabled in this server."
                };
            format!(
                "Saved {game_label} price watch for {} / {}. {delivery}",
                display_text(&league),
                display_text(&item)
            )
        }
        PoeOperation::WatchRemove { league, item } => {
            let league = market::league_key(game, league)?;
            let item = market::item_key(item)?;
            if market::remove_watch(pool, member, game, &league, &item)
                .await
                .map_err(watch_storage_error)?
            {
                format!(
                    "Removed {game_label} price watch for {} / {}.",
                    display_text(&league),
                    display_text(&item)
                )
            } else {
                format!("You have no matching {game_label} price watch in this server.")
            }
        }
        _ => unreachable!("only watch operations have the watch policy key"),
    };
    Ok(text)
}

fn watch_storage_error(_: anyhow::Error) -> anyhow::Error {
    anyhow::anyhow!("Path of Exile watch storage operation failed")
}

pub(super) async fn member_links(
    state: &AppState,
    guild: GuildId,
    actor: UserId,
    operation: &MemberLinksOperation,
) -> Result<Option<String>> {
    let guild = guild.to_string();
    let user = actor.to_string();
    let owner = GuildMember::new(&guild, &user)?;
    let storage = &state.storage;
    let text = match operation {
        MemberLinksOperation::List => {
            let profiles = member_profiles(storage, owner)
                .await
                .map_err(profile_storage_error)?;
            if profiles.is_empty() {
                return Ok(Some("You have no PoE profiles in this server.".to_owned()));
            }
            let mut lines = vec!["Your PoE profiles".to_owned()];
            for (profile, verified) in profiles {
                let status = if verified {
                    "verified"
                } else {
                    "self-reported"
                };
                lines.push(format!(
                    "{} · {status} · <{}>",
                    profile.provider.provider(),
                    profile.url
                ));
            }
            lines.join("\n")
        }
        MemberLinksOperation::Set { provider, value } => {
            provider
                .save(storage, owner, value)
                .await
                .map_err(profile_storage_error)?;
            format!("Saved your {} profile.", provider.provider())
        }
        MemberLinksOperation::Remove { provider } => {
            if provider
                .remove(storage, owner)
                .await
                .map_err(profile_storage_error)?
            {
                format!("Removed your {} profile.", provider.provider())
            } else {
                format!(
                    "You have no self-reported {} profile in this server.",
                    provider.provider()
                )
            }
        }
    };
    Ok(Some(text))
}

fn profile_storage_error(error: anyhow::Error) -> anyhow::Error {
    match error.downcast_ref::<LinkedAccountConflict>() {
        Some(conflict) => anyhow::anyhow!("{conflict}"),
        None => anyhow::anyhow!("Path of Exile profile storage operation failed"),
    }
}

fn freshness(status: CatalogStatus) -> &'static str {
    match status {
        CatalogStatus::Fresh => "",
        CatalogStatus::Stale => " (cached data)",
        CatalogStatus::Unavailable => " (unavailable)",
    }
}

fn display_text(value: &str) -> String {
    let sanitized = value
        .chars()
        .filter(|ch| !ch.is_control())
        .take(120)
        .collect::<String>();
    escape_mentions(&sanitized)
}

fn price(quote: &CurrencyQuote) -> String {
    format!(
        "{}: {:.2} Chaos Orbs",
        display_text(&quote.name),
        quote.chaos
    )
}

fn trend(quote: &CurrencyQuote) -> String {
    let change = quote.change.as_ref().map_or_else(
        || "No change series available".to_owned(),
        |change| {
            format!(
                "{:+.1}% in {}",
                change.percent,
                display_text(&change.counter_currency)
            )
        },
    );
    format!("{} · {change}", price(quote))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integrations::providers::gaming_hub::TrendChange;

    #[test]
    fn trend_labels_its_actual_counter_currency_and_escapes_mentions() {
        let quote = CurrencyQuote {
            name: "Synthetic Orb".to_owned(),
            chaos: 12.5,
            change: Some(TrendChange {
                percent: -9.0,
                counter_currency: "@everyone".to_owned(),
            }),
        };
        let result = trend(&quote);
        assert!(result.contains("12.50 Chaos Orbs"));
        assert!(result.contains("-9.0%"));
        assert!(!result.contains("@everyone"));
        assert_eq!(freshness(CatalogStatus::Stale), " (cached data)");
    }
}
