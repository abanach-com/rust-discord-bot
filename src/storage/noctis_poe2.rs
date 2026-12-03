use anyhow::Result;
use serde::Serialize;

use super::Storage;

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct NoctisPoe2Tier {
    pub affix_group: String,
    pub affix_side: String,
    pub tier_index: i32,
    pub required_ilvl: i32,
    pub weight: i32,
    pub value_min: i32,
    pub value_max: i32,
    pub tags: String,
    pub description: String,
    pub source: String,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct NoctisPoe2Quote {
    pub currency_id: String,
    pub name: String,
    pub divine: f64,
    pub volume: i64,
    pub change7d: Option<f64>,
}

impl Storage {
    /// Public crafting reference used by category browsing and the weighted roll pool.
    pub async fn list_noctis_poe2_tiers(&self, category: &str) -> Result<Vec<NoctisPoe2Tier>> {
        let Self::Postgres(store) = self else {
            return Ok(Vec::new());
        };
        Ok(sqlx::query_as(
            "SELECT affix_group, affix_side, tier_index, required_ilvl, weight, value_min, value_max,
                    tags, description, source
               FROM public.noctis_poe2_affix_tiers
              WHERE game = 'poe2' AND enabled AND category = $1
              ORDER BY affix_side, affix_group, tier_index, legacy_id",
        )
        .bind(category)
        .fetch_all(store.pool())
        .await?)
    }

    /// Public last-known exchange snapshot for the selected league.
    pub async fn list_noctis_poe2_quotes(&self, league: &str) -> Result<Vec<NoctisPoe2Quote>> {
        let Self::Postgres(store) = self else {
            return Ok(Vec::new());
        };
        Ok(sqlx::query_as(
            "SELECT currency_id, name, divine, volume, change7d
               FROM public.noctis_poe2_economy_quotes
              WHERE league_name = $1
              ORDER BY volume DESC, name, currency_id",
        )
        .bind(league)
        .fetch_all(store.pool())
        .await?)
    }
}
