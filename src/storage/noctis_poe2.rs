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

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct NoctisMetaPoint {
    pub sampled_at: crate::datetime::Timestamp,
    pub total: i32,
    pub shares: Option<sqlx::types::Json<std::collections::BTreeMap<String, f64>>>,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct NoctisExclusionSet {
    pub group_id: String,
    pub patterns: Vec<String>,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct NoctisSystemRecipe {
    pub name: String,
    pub goal: String,
    pub recipe: serde_json::Value,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct NoctisReconstructedBuild {
    pub ascendancy_key: String,
    pub league: String,
    pub title: String,
    pub author: String,
    pub description: Option<String>,
    pub ascendancy: String,
    pub build_min: Option<String>,
    pub pob_export: Option<String>,
    pub quality: Option<serde_json::Value>,
    pub source_account: String,
    pub source_name: String,
    pub source_url: Option<String>,
    pub updated_at: crate::datetime::Timestamp,
}

impl Storage {
    /// Historical league-wide ascendancy percentages in timestamp order.
    pub async fn list_noctis_poe2_meta_history(
        &self,
        league: &str,
    ) -> Result<Vec<NoctisMetaPoint>> {
        let Self::Postgres(store) = self else {
            return Ok(Vec::new());
        };
        Ok(sqlx::query_as(
            "SELECT sampled_at, total, shares FROM public.noctis_poe2_meta_history
             WHERE league = $1 ORDER BY sampled_at",
        )
        .bind(league)
        .fetch_all(store.pool())
        .await?)
    }

    /// The caller resolves the complete pattern set against one crafting pool.
    pub async fn list_noctis_poe2_exclusions(&self) -> Result<Vec<NoctisExclusionSet>> {
        let Self::Postgres(store) = self else {
            return Ok(Vec::new());
        };
        Ok(sqlx::query_as(
            "SELECT group_id, patterns FROM public.noctis_poe2_exclusion_sets
             WHERE game = 'poe2' AND enabled ORDER BY group_id, legacy_id",
        )
        .fetch_all(store.pool())
        .await?)
    }

    pub async fn list_noctis_poe2_system_recipes(&self) -> Result<Vec<NoctisSystemRecipe>> {
        let Self::Postgres(store) = self else {
            return Ok(Vec::new());
        };
        Ok(sqlx::query_as(
            "SELECT name, goal, recipe FROM public.noctis_poe2_system_recipes
             WHERE game = 'poe2' AND owner = 'system' ORDER BY name, legacy_id",
        )
        .fetch_all(store.pool())
        .await?)
    }

    /// Return the original public source record. A chart or downloadable build
    /// should still validate the payload with the current game loader.
    pub async fn get_noctis_reconstructed_build(
        &self,
        ascendancy_key: &str,
    ) -> Result<Option<NoctisReconstructedBuild>> {
        let Self::Postgres(store) = self else {
            return Ok(None);
        };
        Ok(sqlx::query_as(
            "SELECT ascendancy_key, league, title, author, description, ascendancy, build_min,
                    pob_export, quality, source_account, source_name, source_url, updated_at
             FROM public.noctis_poe2_reconstructed_builds WHERE ascendancy_key = $1",
        )
        .bind(ascendancy_key)
        .fetch_optional(store.pool())
        .await?)
    }
}
