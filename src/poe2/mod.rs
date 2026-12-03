pub(super) mod routes;

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

const MAX_TIERS: usize = 10_000;
const MAX_ACTIONS: usize = 100;
const MAX_REFERENCES: i64 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Prefix,
    Suffix,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rarity {
    Normal,
    Magic,
    Rare,
}

impl Rarity {
    fn cap(self) -> usize {
        match self {
            Self::Normal => 0,
            Self::Magic => 1,
            Self::Rare => 3,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tier {
    pub id: String,
    pub group: String,
    pub side: Side,
    pub index: u16,
    pub level: u16,
    pub weight: u32,
    pub value_range: Option<(i32, i32)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modifier {
    pub tier_id: String,
    pub value: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub level: u16,
    pub rarity: Rarity,
    pub corrupted: bool,
    pub modifiers: Vec<Modifier>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Create,
    Transmute,
    Augment,
    Regal,
    Alchemy,
    Chaos,
    Exalt,
    Annul,
    Vaal,
    Scour,
    Divine,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct RollConstraint {
    pub side: Option<Side>,
    pub min_tier_index: Option<u16>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Step {
    pub action: Action,
    #[serde(default)]
    pub constraint: RollConstraint,
}

#[derive(Debug, Serialize)]
pub struct Simulation {
    pub result: Item,
    pub applied: Vec<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RollOdds {
    pub eligible_sides: usize,
    pub probability: f64,
    pub expected_cost: Option<f64>,
}

/// The caller selects the trusted tier pool for one item class before simulation.
pub struct CraftPool {
    tiers: BTreeMap<String, Tier>,
    exclusions: BTreeMap<String, BTreeSet<String>>,
}

impl CraftPool {
    /// Load a server-curated item-class pool. Affix tier stats carry the
    /// resolved group, side, weight and optional single-stat value range.
    pub(crate) async fn from_reference(pool: &PgPool, class: &str) -> Result<Option<Self>> {
        ensure!(valid_key(class), "invalid item class");
        let records: Vec<ReferenceTier> = sqlx::query_as(
            "SELECT a.affix_key, t.tier, t.minimum_item_level, t.stats
             FROM poe2_affix_tiers t JOIN poe2_affixes a ON a.legacy_id = t.affix_id
             WHERE jsonb_typeof(a.item_classes) = 'array' AND a.item_classes ? $1
             ORDER BY a.affix_key, t.tier LIMIT $2",
        )
        .bind(class)
        .bind(MAX_TIERS as i64 + 1)
        .fetch_all(pool)
        .await?;
        if records.is_empty() {
            return Ok(None);
        }
        let tiers = records
            .into_iter()
            .map(ReferenceTier::into_tier)
            .collect::<Result<Vec<_>>>()?;
        let exclusions = sqlx::query_as(
            "SELECT DISTINCT a.mod_group, b.mod_group
             FROM poe2_mod_exclusions e JOIN poe2_mods a ON a.legacy_id = e.first_mod_id
             JOIN poe2_mods b ON b.legacy_id = e.second_mod_id
             ORDER BY a.mod_group, b.mod_group LIMIT $1",
        )
        .bind(MAX_TIERS as i64 + 1)
        .fetch_all(pool)
        .await?;
        Self::new(tiers, &exclusions).map(Some)
    }

    pub fn new(tiers: Vec<Tier>, exclusions: &[(String, String)]) -> Result<Self> {
        ensure!(
            tiers.len() <= MAX_TIERS && exclusions.len() <= MAX_TIERS,
            "craft pool is too large"
        );
        let mut indexed = BTreeMap::new();
        for tier in tiers {
            ensure!(
                valid_key(&tier.id)
                    && valid_key(&tier.group)
                    && tier.level <= 100
                    && tier.value_range.is_none_or(|(min, max)| min <= max),
                "invalid craft tier"
            );
            ensure!(
                indexed.insert(tier.id.clone(), tier).is_none(),
                "duplicate tier id"
            );
        }
        let groups: BTreeSet<_> = indexed.values().map(|tier| tier.group.as_str()).collect();
        let mut conflicts = BTreeMap::<String, BTreeSet<String>>::new();
        for (left, right) in exclusions {
            if left != right && groups.contains(left.as_str()) && groups.contains(right.as_str()) {
                conflicts
                    .entry(left.clone())
                    .or_default()
                    .insert(right.clone());
                conflicts
                    .entry(right.clone())
                    .or_default()
                    .insert(left.clone());
            }
        }
        Ok(Self {
            tiers: indexed,
            exclusions: conflicts,
        })
    }

    fn excludes(&self, left: &str, right: &str) -> bool {
        left == right
            || self
                .exclusions
                .get(left)
                .is_some_and(|groups| groups.contains(right))
    }

    fn validate_item(&self, item: &Item) -> Result<()> {
        ensure!(
            (1..=100).contains(&item.level) && item.modifiers.len() <= 6,
            "invalid item"
        );
        let mut groups = Vec::new();
        let mut sides = BTreeMap::new();
        for modifier in &item.modifiers {
            let tier = self
                .tiers
                .get(&modifier.tier_id)
                .ok_or_else(|| anyhow::anyhow!("unknown item tier"))?;
            let value_valid = match (tier.value_range, modifier.value) {
                (Some((min, max)), Some(value)) => (min..=max).contains(&value),
                (None, None) => true,
                _ => false,
            };
            ensure!(
                value_valid && tier.level <= item.level,
                "invalid rolled modifier"
            );
            ensure!(
                !groups
                    .iter()
                    .any(|group: &&str| self.excludes(group, &tier.group)),
                "conflicting modifiers"
            );
            groups.push(tier.group.as_str());
            let side_count = sides.entry(tier.side).or_insert(0);
            *side_count += 1;
            ensure!(*side_count <= item.rarity.cap(), "affix slots exceeded");
        }
        Ok(())
    }

    fn side_candidates<'a>(
        &'a self,
        item: &Item,
        side: Side,
        constraint: RollConstraint,
    ) -> Vec<&'a Tier> {
        if constraint.side.is_some_and(|forced| forced != side) {
            return Vec::new();
        }
        let present: Vec<_> = item
            .modifiers
            .iter()
            .map(|modifier| &self.tiers[&modifier.tier_id])
            .collect();
        if present.iter().filter(|tier| tier.side == side).count() >= item.rarity.cap() {
            return Vec::new();
        }
        self.tiers
            .values()
            .filter(|tier| {
                tier.side == side
                    && tier.level <= item.level
                    && tier.weight > 0
                    && constraint
                        .min_tier_index
                        .is_none_or(|index| tier.index >= index)
                    && present
                        .iter()
                        .all(|other| !self.excludes(&tier.group, &other.group))
            })
            .collect()
    }

    fn roll(&self, item: &mut Item, constraint: RollConstraint, rng: &mut Rng) -> bool {
        let sides = [Side::Prefix, Side::Suffix];
        let first = rng.draw(2) as usize;
        for side in [sides[first], sides[1 - first]] {
            let candidates = self.side_candidates(item, side, constraint);
            let total: u64 = candidates.iter().map(|tier| u64::from(tier.weight)).sum();
            if total == 0 {
                continue;
            }
            let mut draw = rng.draw(total);
            for tier in candidates {
                let weight = u64::from(tier.weight);
                if draw < weight {
                    item.modifiers.push(Modifier {
                        tier_id: tier.id.clone(),
                        value: tier.value_range.map(|range| rng.value(range)),
                    });
                    return true;
                }
                draw -= weight;
            }
        }
        false
    }

    pub fn simulate(&self, item: Item, steps: &[Step], seed: u64) -> Result<Simulation> {
        self.validate_item(&item)?;
        ensure!(steps.len() <= MAX_ACTIONS, "too many craft steps");
        let mut result = item;
        let mut rng = Rng(seed);
        let mut applied = Vec::with_capacity(steps.len());
        for step in steps {
            // Commit a step only if it can apply. A failed roll never spends a currency.
            let mut next = result.clone();
            let changed = self.apply(&mut next, *step, &mut rng);
            if changed {
                result = next;
            }
            applied.push(changed);
        }
        Ok(Simulation { result, applied })
    }

    fn apply(&self, item: &mut Item, step: Step, rng: &mut Rng) -> bool {
        use Action::*;
        use Rarity::*;
        if item.corrupted && !matches!(step.action, Create | Divine) {
            return false;
        }
        match step.action {
            Create => {
                item.rarity = Normal;
                item.corrupted = false;
                item.modifiers.clear();
                true
            }
            Transmute if item.rarity == Normal => {
                item.rarity = Magic;
                self.roll(item, step.constraint, rng)
            }
            Augment if item.rarity == Magic => self.roll(item, step.constraint, rng),
            Regal if item.rarity == Magic => {
                item.rarity = Rare;
                self.roll(item, step.constraint, rng)
            }
            Alchemy if item.rarity == Normal => {
                item.rarity = Rare;
                (0..4).all(|_| self.roll(item, step.constraint, rng))
            }
            Chaos if item.rarity == Rare && !item.modifiers.is_empty() => {
                let removed = rng.draw(item.modifiers.len() as u64) as usize;
                item.modifiers.remove(removed);
                self.roll(item, step.constraint, rng)
            }
            Exalt if item.rarity == Rare => self.roll(item, step.constraint, rng),
            Annul if !item.modifiers.is_empty() => {
                let removed = rng.draw(item.modifiers.len() as u64) as usize;
                item.modifiers.remove(removed);
                true
            }
            Vaal => {
                item.corrupted = true;
                true
            }
            Scour if item.rarity != Normal => {
                item.rarity = Normal;
                item.modifiers.clear();
                true
            }
            Divine => {
                let mut rerolled = false;
                for modifier in &mut item.modifiers {
                    if let Some(range) = self.tiers[&modifier.tier_id].value_range {
                        modifier.value = Some(rng.value(range));
                        rerolled = true;
                    }
                }
                rerolled
            }
            _ => false,
        }
    }

    /// Estimate independent rolls from this exact starting state. This is not a multi-step search.
    pub fn roll_odds(
        &self,
        item: &Item,
        group: &str,
        minimum_index: u16,
        cost: f64,
        constraint: RollConstraint,
    ) -> Result<RollOdds> {
        self.validate_item(item)?;
        ensure!(
            valid_key(group) && cost.is_finite() && cost >= 0.0,
            "invalid target or cost"
        );
        if item.corrupted {
            return Ok(RollOdds {
                eligible_sides: 0,
                probability: 0.0,
                expected_cost: None,
            });
        }
        let mut eligible_sides = 0;
        let mut combined = 0.0;
        for side in [Side::Prefix, Side::Suffix] {
            let tiers = self.side_candidates(item, side, constraint);
            let total: u64 = tiers.iter().map(|tier| u64::from(tier.weight)).sum();
            if total > 0 {
                eligible_sides += 1;
                let target: u64 = tiers
                    .iter()
                    .filter(|tier| tier.group == group && tier.index >= minimum_index)
                    .map(|tier| u64::from(tier.weight))
                    .sum();
                combined += target as f64 / total as f64;
            }
        }
        let probability = combined / eligible_sides.max(1) as f64;
        let expected_cost = cost / probability;
        Ok(RollOdds {
            eligible_sides,
            probability,
            expected_cost: (probability > 0.0 && expected_cost.is_finite())
                .then_some(expected_cost),
        })
    }
}

#[derive(sqlx::FromRow)]
struct ReferenceTier {
    affix_key: String,
    tier: i32,
    minimum_item_level: i32,
    stats: sqlx::types::Json<ReferenceTierStats>,
}

#[derive(Deserialize)]
struct ReferenceTierStats {
    group: String,
    side: Side,
    weight: u32,
    value_range: Option<(i32, i32)>,
}

impl ReferenceTier {
    fn into_tier(self) -> Result<Tier> {
        Ok(Tier {
            id: format!("{}:{}", self.affix_key, self.tier),
            group: self.stats.group.clone(),
            side: self.stats.side,
            index: self.tier.try_into()?,
            level: self.minimum_item_level.try_into()?,
            weight: self.stats.weight,
            value_range: self.stats.value_range,
        })
    }
}

fn valid_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= 160 && !key.chars().any(char::is_control)
}

// SplitMix64 keeps simulations reproducible for a seed without an external RNG dependency.
struct Rng(u64);

impl Rng {
    fn draw(&mut self, bound: u64) -> u64 {
        let threshold = bound.wrapping_neg() % bound;
        loop {
            self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
            let mut value = self.0;
            value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
            let value = value ^ (value >> 31);
            if value >= threshold {
                return value % bound;
            }
        }
    }

    fn value(&mut self, (min, max): (i32, i32)) -> i32 {
        if min == max {
            return min;
        }
        let width = i64::from(max) - i64::from(min) + 1;
        (i64::from(min) + self.draw(width as u64) as i64) as i32
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reference {
    Mods,
    Affixes,
    Tiers,
    Exclusions,
    Omens,
    TradeStats,
    Recipes,
    Currencies,
    MetaLeagues,
    MetaBuilds,
    MetaHistory,
}

/// Read imported reference rows ordered by their stable source key.
/// Dashboard callers own query authorization and translate the internal M-03 row shape.
pub async fn reference_page(
    pool: &PgPool,
    reference: Reference,
    offset: i64,
    limit: i64,
) -> Result<Vec<serde_json::Value>> {
    ensure!(
        offset >= 0 && (1..=MAX_REFERENCES).contains(&limit),
        "invalid reference page"
    );

    let query = match reference {
        Reference::Mods => {
            "SELECT to_jsonb(row) FROM poe2_mods AS row ORDER BY legacy_id LIMIT $1 OFFSET $2"
        }
        Reference::Affixes => {
            "SELECT to_jsonb(row) FROM poe2_affixes AS row ORDER BY legacy_id LIMIT $1 OFFSET $2"
        }
        Reference::Tiers => {
            "SELECT to_jsonb(row) FROM poe2_affix_tiers AS row ORDER BY legacy_id LIMIT $1 OFFSET $2"
        }
        Reference::Exclusions => {
            "SELECT to_jsonb(row) FROM poe2_mod_exclusions AS row ORDER BY first_mod_id, second_mod_id LIMIT $1 OFFSET $2"
        }
        Reference::Omens => {
            "SELECT to_jsonb(row) FROM poe2_omens AS row ORDER BY legacy_id LIMIT $1 OFFSET $2"
        }
        Reference::TradeStats => {
            "SELECT to_jsonb(row) FROM poe2_trade_stats AS row ORDER BY legacy_id LIMIT $1 OFFSET $2"
        }
        Reference::Recipes => {
            "SELECT to_jsonb(row) FROM poe2_recipes AS row ORDER BY legacy_id LIMIT $1 OFFSET $2"
        }
        Reference::Currencies => {
            "SELECT to_jsonb(row) FROM poe2_currencies AS row ORDER BY legacy_id LIMIT $1 OFFSET $2"
        }
        Reference::MetaLeagues => {
            "SELECT to_jsonb(row) FROM poe2_meta_league AS row ORDER BY league LIMIT $1 OFFSET $2"
        }
        Reference::MetaBuilds => {
            "SELECT to_jsonb(row) FROM poe2_meta_build AS row ORDER BY legacy_id LIMIT $1 OFFSET $2"
        }
        Reference::MetaHistory => {
            "SELECT to_jsonb(row) FROM poe2_meta_history AS row ORDER BY build_id, sampled_at LIMIT $1 OFFSET $2"
        }
    };
    Ok(sqlx::query_scalar(query)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool() -> CraftPool {
        let tiers = [
            ("life-1", "life", Side::Prefix, 10, 10),
            ("life-2", "life", Side::Prefix, 40, 30),
            ("life-pct", "life-pct", Side::Suffix, 10, 100),
            ("res", "res", Side::Suffix, 10, 10),
        ]
        .into_iter()
        .map(|(id, group, side, level, weight)| Tier {
            id: id.into(),
            group: group.into(),
            side,
            index: level,
            level,
            weight,
            value_range: Some((20, 50)),
        })
        .collect();
        CraftPool::new(tiers, &[("life".into(), "life-pct".into())]).unwrap()
    }

    fn step(action: Action, side: Option<Side>) -> Step {
        Step {
            action,
            constraint: RollConstraint {
                side,
                min_tier_index: None,
            },
        }
    }

    #[test]
    fn ported_crafting_applies_level_group_side_and_corruption_rules() {
        let pool = pool();
        let base = Item {
            level: 20,
            rarity: Rarity::Normal,
            corrupted: false,
            modifiers: vec![],
        };
        let steps = [
            step(Action::Transmute, Some(Side::Prefix)),
            step(Action::Augment, Some(Side::Prefix)),
            step(Action::Augment, Some(Side::Suffix)),
            step(Action::Vaal, None),
            step(Action::Annul, None),
        ];
        let result = pool.simulate(base.clone(), &steps, 17).unwrap();
        assert_eq!(result.applied, [true, false, true, true, false]);
        assert_eq!(
            result
                .result
                .modifiers
                .iter()
                .map(|value| value.tier_id.as_str())
                .collect::<Vec<_>>(),
            ["life-1", "res"]
        );
        assert_eq!(
            result.result,
            pool.simulate(base, &steps, 17).unwrap().result
        );
    }

    #[test]
    fn failed_upgrade_keeps_state_and_odds_weight_by_side_then_tier() {
        let pool = pool();
        let mut item = Item {
            level: 80,
            rarity: Rarity::Rare,
            corrupted: false,
            modifiers: vec![],
        };
        let odds = pool
            .roll_odds(&item, "life", 40, 3.0, RollConstraint::default())
            .unwrap();
        assert_eq!(odds.eligible_sides, 2);
        assert_eq!(odds.probability, 0.375);
        assert_eq!(odds.expected_cost, Some(8.0));

        item.rarity = Rarity::Magic;
        item.modifiers.push(Modifier {
            tier_id: "life-1".into(),
            value: Some(20),
        });
        let result = pool
            .simulate(item.clone(), &[step(Action::Regal, Some(Side::Prefix))], 18)
            .unwrap();
        assert_eq!(result.result, item);
        assert_eq!(result.applied, [false]);
    }
}
