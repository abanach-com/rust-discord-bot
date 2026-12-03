use anyhow::{Context as _, Result};
use serenity::all::{GuildId, UserId};

use crate::{
    AppState,
    integrations::providers::gaming_hub::{
        CatalogStatus, CurrencyQuote, EconomyCategory, PoeGame, global_poe_economy,
        pob::{GuildMember, PostgresPlanner},
    },
    lua::{PoeOperation, host_actions::escape_mentions},
    storage::Storage,
};

pub(super) async fn execute(
    state: &AppState,
    guild: GuildId,
    actor: UserId,
    game: PoeGame,
    operation: &PoeOperation,
) -> Result<Option<String>> {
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
            format!(
                "{} trend for {}{}\n{}",
                game_name,
                display_text(&data.value.league),
                freshness(data.status),
                trend(quote)
            )
        }
    };
    Ok(Some(result))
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
