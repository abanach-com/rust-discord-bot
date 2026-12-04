use crate::datetime::Timestamp;
use crate::integrations::{
    CapabilityStatus, IntegrationError, ProviderAdapter, ProviderCapability,
};
use jiff::SignedDuration;
use serde::{Deserialize, Serialize};
use std::sync::{OnceLock, RwLock};

use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{ACCEPT, ETAG, HeaderValue, IF_NONE_MATCH};
use serde::de::DeserializeOwned;
use tokio::sync::Mutex;
use url::Url;

#[path = "poe_market.rs"]
pub mod market;
#[path = "gaming_hub_routes.rs"]
pub mod member_routes;
#[path = "../../pob/mod.rs"]
pub mod pob;
#[path = "../../poe2/mod.rs"]
pub mod poe2;
#[path = "../../poe2/recurring.rs"]
pub mod poe2_recurring;

const NINJA_HOST: &str = "poe.ninja";
const USER_AGENT: &str = "rusty-discord-bot (+https://github.com/abanach-com/rust-discord-bot)";
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const MAX_LEAGUES: usize = 32;
const MAX_PRICES: usize = 1024;
const FAILURE_BACKOFF: Duration = Duration::from_secs(60);
const STALE_GRACE: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PoeGame {
    Poe1,
    Poe2,
}

impl PoeGame {
    pub fn parse(version: &str) -> Result<Self, &'static str> {
        match version.to_ascii_lowercase().as_str() {
            "poe1" | "1" => Ok(Self::Poe1),
            "poe2" | "2" => Ok(Self::Poe2),
            _ => Err("Version must be 'poe1' or 'poe2'"),
        }
    }

    pub const fn namespace(self) -> &'static str {
        match self {
            Self::Poe1 => "poe1",
            Self::Poe2 => "poe2",
        }
    }

    const fn ttl(self) -> Duration {
        match self {
            Self::Poe1 => Duration::from_secs(15 * 60),
            Self::Poe2 => Duration::from_secs(60 * 60),
        }
    }

    pub(crate) const fn database_id(self) -> i16 {
        match self {
            Self::Poe1 => 1,
            Self::Poe2 => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EconomyCategory {
    Currency,
    Fragments,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct EconomyLeague {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CurrencyQuote {
    pub name: String,
    pub chaos: f64,
    pub change: Option<TrendChange>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrendChange {
    pub percent: f64,
    pub counter_currency: String,
}

#[derive(Debug, Serialize)]
pub struct PriceSnapshot {
    pub game: PoeGame,
    pub league: String,
    pub category: EconomyCategory,
    prices: BTreeMap<String, CurrencyQuote>,
    #[serde(skip)]
    exchange: Option<ExchangeOverview>,
}

impl PriceSnapshot {
    pub fn quotes(&self) -> impl Iterator<Item = &CurrencyQuote> {
        self.prices.values()
    }

    pub fn lookup(&self, query: &str) -> Option<&CurrencyQuote> {
        let query = query.trim().to_ascii_lowercase();
        if query.is_empty() || query.len() > 120 {
            return None;
        }
        let alias = currency_alias(&query);
        self.prices
            .get(alias)
            .or_else(|| self.prices.get(&query))
            .or_else(|| {
                self.prices
                    .iter()
                    .filter(|(name, _)| name.contains(&query))
                    .min_by_key(|(name, _)| (name.len(), *name))
                    .map(|(_, quote)| quote)
            })
    }
}

fn currency_alias(query: &str) -> &str {
    match query {
        "divine" | "div" | "d" => "divine orb",
        "exalt" | "exalted" | "ex" | "e" => "exalted orb",
        "chaos" | "c" => "chaos orb",
        "mirror" | "mirrors" => "mirror of kalandra",
        "vaal" => "vaal orb",
        "annul" | "annulment" => "orb of annulment",
        "alch" | "alchemy" => "orb of alchemy",
        "alt" | "alteration" => "orb of alteration",
        "aug" => "orb of augmentation",
        "transmute" | "transmutation" => "orb of transmutation",
        "chrom" | "chromatic" => "chromatic orb",
        "fuse" | "fusing" => "orb of fusing",
        "jew" | "jeweller" | "jewellers" => "jeweller's orb",
        "regal" => "regal orb",
        "scour" | "scouring" => "orb of scouring",
        "blessed" => "blessed orb",
        "chance" => "orb of chance",
        "gcp" => "gemcutter's prism",
        "ancient" => "ancient orb",
        "eternal" => "eternal orb",
        "hinekora" => "hinekora's lock",
        _ => query,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatchDirection {
    Below,
    Above,
}

impl WatchDirection {
    pub fn matches(self, price: f64, threshold: f64) -> bool {
        if !price.is_finite() || price < 0.0 || !threshold.is_finite() || threshold <= 0.0 {
            return false;
        }
        match self {
            Self::Below => price <= threshold,
            Self::Above => price >= threshold,
        }
    }
}

#[derive(Debug)]
pub struct EconomyData<T> {
    pub value: Arc<T>,
    pub status: CatalogStatus,
    pub observed_at: Timestamp,
    confirmed_at: Timestamp,
}

struct CachedEconomy<T> {
    value: Arc<T>,
    observed_at: Timestamp,
    confirmed_at: Timestamp,
    validated_at: Instant,
    etag: Option<HeaderValue>,
}

struct EconomySlot<T> {
    cached: Option<CachedEconomy<T>>,
    retry_at: Option<Instant>,
    last_failure: Option<EconomyError>,
}

impl<T> Default for EconomySlot<T> {
    fn default() -> Self {
        Self {
            cached: None,
            retry_at: None,
            last_failure: None,
        }
    }
}

impl<T> CachedEconomy<T> {
    fn view(&self, status: CatalogStatus) -> EconomyData<T> {
        EconomyData {
            value: Arc::clone(&self.value),
            observed_at: self.observed_at,
            confirmed_at: self.confirmed_at,
            status,
        }
    }
}

#[derive(Debug, Clone, Copy, thiserror::Error)]
pub enum EconomyError {
    #[error("Unknown economy league for this game")]
    UnknownLeague,
    #[error("Economy provider is unavailable")]
    Unavailable,
    #[error("Economy provider asked us to wait")]
    RateLimited,
    #[error("Economy provider returned invalid data")]
    InvalidData,
}

struct FetchError {
    kind: EconomyError,
    backoff: Duration,
}

impl From<EconomyError> for FetchError {
    fn from(kind: EconomyError) -> Self {
        Self {
            kind,
            backoff: FAILURE_BACKOFF,
        }
    }
}

struct PublicNinjaDns;

impl Resolve for PublicNinjaDns {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            if name.as_str() != NINJA_HOST {
                return Err(std::io::Error::other("Economy host is not allowed").into());
            }
            let addresses: Vec<SocketAddr> = tokio::net::lookup_host((NINJA_HOST, 443))
                .await?
                .filter(|address| !crate::integrations::is_blocked_ip(address.ip()))
                .collect();
            if addresses.is_empty() {
                return Err(std::io::Error::other("Economy host has no public address").into());
            }
            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}

#[derive(Default)]
struct GameEconomy {
    leagues: EconomySlot<Vec<EconomyLeague>>,
    snapshots: HashMap<(String, EconomyCategory), EconomySlot<PriceSnapshot>>,
}

/// Shared Rust provider. Each game's catalog and overviews are refreshed independently.
pub struct PoeEconomy {
    client: reqwest::Client,
    poe1: Mutex<GameEconomy>,
    poe2: Mutex<GameEconomy>,
}

impl PoeEconomy {
    pub fn new() -> Result<Self, EconomyError> {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .https_only(true)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .dns_resolver(Arc::new(PublicNinjaDns))
            .connect_timeout(Duration::from_secs(4))
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|_| EconomyError::Unavailable)?;
        Ok(Self {
            client,
            poe1: Mutex::default(),
            poe2: Mutex::default(),
        })
    }

    fn state(&self, game: PoeGame) -> &Mutex<GameEconomy> {
        match game {
            PoeGame::Poe1 => &self.poe1,
            PoeGame::Poe2 => &self.poe2,
        }
    }

    pub async fn leagues(
        &self,
        game: PoeGame,
    ) -> Result<EconomyData<Vec<EconomyLeague>>, EconomyError> {
        let mut state = self.state(game).lock().await;
        self.refresh_leagues(game, &mut state).await
    }

    pub async fn prices(
        &self,
        game: PoeGame,
        league: Option<&str>,
        category: EconomyCategory,
    ) -> Result<EconomyData<PriceSnapshot>, EconomyError> {
        let mut state = self.state(game).lock().await;
        let catalog = self.refresh_leagues(game, &mut state).await?;
        let league = match league {
            None => catalog.value.first(),
            Some(input) => {
                let input = match (game, input.trim()) {
                    (PoeGame::Poe2, input) if input.eq_ignore_ascii_case("Standard 2") => {
                        "Standard"
                    }
                    (PoeGame::Poe2, input) if input.eq_ignore_ascii_case("Hardcore 2") => {
                        "Hardcore"
                    }
                    (_, input) => input,
                };
                catalog.value.iter().find(|league| {
                    league.id.eq_ignore_ascii_case(input) || league.name.eq_ignore_ascii_case(input)
                })
            }
        }
        .ok_or(EconomyError::UnknownLeague)?;
        let url = overview_url(game, &league.id, category);
        let slot = state
            .snapshots
            .entry((league.id.clone(), category))
            .or_default();
        refresh(&self.client, slot, url, game.ttl(), |bytes| {
            let (prices, exchange) = match game {
                PoeGame::Poe1 => (parse_poe1(bytes, category)?, None),
                PoeGame::Poe2 => {
                    let overview = decode(bytes)?;
                    let prices = parse_poe2(&overview)?;
                    (
                        prices,
                        (category == EconomyCategory::Currency).then_some(overview),
                    )
                }
            };
            Ok(PriceSnapshot {
                game,
                league: league.id.clone(),
                category,
                prices,
                exchange,
            })
        })
        .await
    }

    async fn refresh_leagues(
        &self,
        game: PoeGame,
        state: &mut GameEconomy,
    ) -> Result<EconomyData<Vec<EconomyLeague>>, EconomyError> {
        let leagues = refresh(
            &self.client,
            &mut state.leagues,
            ninja_url(game, "leagues"),
            Duration::from_secs(60 * 60),
            parse_leagues,
        )
        .await?;
        if leagues.status == CatalogStatus::Fresh {
            let ids: HashSet<_> = leagues
                .value
                .iter()
                .map(|league| league.id.as_str())
                .collect();
            state
                .snapshots
                .retain(|(league, _), _| ids.contains(league.as_str()));
        }
        Ok(leagues)
    }
}

pub fn global_poe_economy() -> Result<&'static PoeEconomy, EconomyError> {
    shared_poe_economy().map(Arc::as_ref)
}

pub(crate) fn shared_poe_economy() -> Result<&'static Arc<PoeEconomy>, EconomyError> {
    static INSTANCE: OnceLock<Result<Arc<PoeEconomy>, EconomyError>> = OnceLock::new();
    INSTANCE
        .get_or_init(|| PoeEconomy::new().map(Arc::new))
        .as_ref()
        .map_err(|e| *e)
}

fn ninja_url(game: PoeGame, endpoint: &str) -> Url {
    Url::parse(&format!(
        "https://{NINJA_HOST}/{}/api/economy/{endpoint}",
        game.namespace()
    ))
    .expect("static economy origin and endpoint")
}

fn overview_url(game: PoeGame, league_id: &str, category: EconomyCategory) -> Url {
    let endpoint = match game {
        PoeGame::Poe1 => "stash/current/currency/overview",
        PoeGame::Poe2 => "exchange/current/overview",
    };
    let category = match (game, category) {
        (_, EconomyCategory::Currency) => "Currency",
        (PoeGame::Poe1, EconomyCategory::Fragments) => "Fragment",
        (PoeGame::Poe2, EconomyCategory::Fragments) => "Fragments",
    };
    let mut url = ninja_url(game, endpoint);
    url.query_pairs_mut()
        .append_pair("league", league_id)
        .append_pair("type", category);
    url
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, EconomyError> {
    serde_json::from_slice(bytes).map_err(|_| EconomyError::InvalidData)
}

fn parse_leagues(bytes: &[u8]) -> Result<Vec<EconomyLeague>, EconomyError> {
    let leagues: Vec<EconomyLeague> = decode(bytes)?;
    let mut ids = HashSet::new();
    if leagues.is_empty()
        || leagues.len() > MAX_LEAGUES
        || leagues.iter().any(|league| {
            [&league.id, &league.name].iter().any(|field| {
                field.is_empty() || field.len() > 120 || field.chars().any(char::is_control)
            }) || !ids.insert(league.id.to_ascii_lowercase())
        })
    {
        return Err(EconomyError::InvalidData);
    }
    Ok(leagues)
}

async fn refresh<T>(
    client: &reqwest::Client,
    slot: &mut EconomySlot<T>,
    url: Url,
    ttl: Duration,
    parse: impl FnOnce(&[u8]) -> Result<T, EconomyError>,
) -> Result<EconomyData<T>, EconomyError> {
    if let Some(cached) = &slot.cached
        && cached.validated_at.elapsed() < ttl
    {
        return Ok(cached.view(CatalogStatus::Fresh));
    }
    if slot.retry_at.is_some_and(|time| Instant::now() < time) {
        return stale_or_error(
            slot,
            ttl,
            slot.last_failure.unwrap_or(EconomyError::Unavailable),
        );
    }

    let etag = slot.cached.as_ref().and_then(|cached| cached.etag.as_ref());
    let result = fetch(client, url, etag, parse).await;
    match result {
        Ok(Some((value, etag))) => {
            let confirmed_at = Timestamp::now();
            slot.cached = Some(CachedEconomy {
                value: Arc::new(value),
                observed_at: confirmed_at,
                confirmed_at,
                validated_at: Instant::now(),
                etag,
            });
        }
        Ok(None) => {
            let cached = slot.cached.as_mut().ok_or(EconomyError::InvalidData)?;
            cached.confirmed_at = Timestamp::now();
            cached.validated_at = Instant::now();
        }
        Err(error) => {
            slot.retry_at = Some(Instant::now() + error.backoff);
            slot.last_failure = Some(error.kind);
            return stale_or_error(slot, ttl, error.kind);
        }
    }
    slot.retry_at = None;
    slot.last_failure = None;
    Ok(slot
        .cached
        .as_ref()
        .expect("refresh populated cache")
        .view(CatalogStatus::Fresh))
}

fn stale_or_error<T>(
    slot: &EconomySlot<T>,
    ttl: Duration,
    error: EconomyError,
) -> Result<EconomyData<T>, EconomyError> {
    slot.cached
        .as_ref()
        .filter(|cached| cached.validated_at.elapsed() <= ttl + STALE_GRACE)
        .map(|cached| cached.view(CatalogStatus::Stale))
        .ok_or(error)
}

async fn fetch<T>(
    client: &reqwest::Client,
    url: Url,
    etag: Option<&HeaderValue>,
    parse: impl FnOnce(&[u8]) -> Result<T, EconomyError>,
) -> Result<Option<(T, Option<HeaderValue>)>, FetchError> {
    let mut request = client.get(url).header(ACCEPT, "application/json");
    if let Some(etag) = etag {
        request = request.header(IF_NONE_MATCH, etag);
    }
    let mut response = request
        .send()
        .await
        .map_err(|_| EconomyError::Unavailable)?;
    match response.status().as_u16() {
        200 => {}
        304 if etag.is_some() => return Ok(None),
        429 => {
            let seconds = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(60);
            return Err(FetchError {
                kind: EconomyError::RateLimited,
                backoff: Duration::from_secs(seconds.clamp(60, 24 * 60 * 60)),
            });
        }
        _ => return Err(EconomyError::Unavailable.into()),
    }
    if response
        .content_length()
        .is_some_and(|len| len > MAX_RESPONSE_BYTES as u64)
    {
        return Err(EconomyError::InvalidData.into());
    }
    let etag = response
        .headers()
        .get(ETAG)
        .filter(|tag| tag.len() <= 512)
        .cloned();
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| EconomyError::Unavailable)?
    {
        if chunk.len() > MAX_RESPONSE_BYTES - body.len() {
            return Err(EconomyError::InvalidData.into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Some((parse(&body)?, etag)))
}

#[derive(Debug, Deserialize)]
struct Change {
    #[serde(rename = "totalChange")]
    percent: f64,
    data: Vec<Option<f64>>,
}

impl Change {
    fn measured(&self, counter_currency: &str) -> Option<TrendChange> {
        if !self.percent.is_finite() || self.data.iter().flatten().take(2).count() < 2 {
            return None;
        }
        Some(TrendChange {
            percent: self.percent,
            counter_currency: counter_currency.to_owned(),
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StashCurrency {
    currency_type_name: String,
    chaos_equivalent: f64,
    receive_spark_line: Option<Change>,
}

#[derive(Deserialize)]
struct StashOverview {
    lines: Vec<serde_json::Value>,
}

fn parse_poe1(
    bytes: &[u8],
    category: EconomyCategory,
) -> Result<BTreeMap<String, CurrencyQuote>, EconomyError> {
    let response: StashOverview = decode(bytes)?;
    let mut quotes = collect_quotes(&response.lines, |line| {
        let line = StashCurrency::deserialize(line).ok()?;
        let change = line
            .receive_spark_line
            .and_then(|change| change.measured("chaos"));
        quote(line.currency_type_name, line.chaos_equivalent, change)
    })?;
    if category == EconomyCategory::Currency && !quotes.is_empty() {
        quotes.insert(
            "chaos orb".into(),
            quote("Chaos Orb".into(), 1.0, None).unwrap(),
        );
    }
    Ok(quotes)
}

#[derive(Debug, Deserialize)]
struct ExchangeCore {
    primary: String,
    secondary: Option<String>,
    rates: HashMap<String, f64>,
}

#[derive(Debug, Deserialize)]
struct ExchangeItem {
    id: String,
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExchangeLine {
    id: String,
    primary_value: f64,
    volume_primary_value: Option<f64>,
    max_volume_currency: Option<String>,
    sparkline: Option<Change>,
}

#[derive(Debug, Deserialize)]
struct ExchangeOverview {
    core: ExchangeCore,
    items: Vec<ExchangeItem>,
    lines: Vec<serde_json::Value>,
}

fn parse_poe2(
    response: &ExchangeOverview,
) -> Result<BTreeMap<String, CurrencyQuote>, EconomyError> {
    if response.items.len() > MAX_PRICES {
        return Err(EconomyError::InvalidData);
    }
    let items: HashMap<_, _> = response
        .items
        .iter()
        .map(|item| (item.id.as_str(), item.name.as_str()))
        .collect();
    if response.lines.is_empty() {
        return Ok(BTreeMap::new());
    }

    // One unit of core.primary buys this many Chaos Orbs. core.secondary can vary by league.
    let rate = if response.core.primary == "chaos" {
        1.0
    } else {
        *response
            .core
            .rates
            .get("chaos")
            .ok_or(EconomyError::InvalidData)?
    };
    if !rate.is_finite() || rate <= 0.0 {
        return Err(EconomyError::InvalidData);
    }
    collect_quotes(&response.lines, |line| {
        let line = ExchangeLine::deserialize(line).ok()?;
        let name = items.get(line.id.as_str())?;
        let change = line.sparkline.and_then(|change| {
            let counter = line.max_volume_currency.as_deref()?;
            if !valid_counter_currency(counter) {
                return None;
            }
            change.measured(counter)
        });
        let chaos = if line.id == "chaos" {
            1.0
        } else {
            line.primary_value * rate
        };
        quote((*name).to_owned(), chaos, change)
    })
}

fn valid_counter_currency(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 80
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn quote(name: String, chaos: f64, change: Option<TrendChange>) -> Option<CurrencyQuote> {
    if !chaos.is_finite()
        || chaos <= 0.0
        || name.trim().is_empty()
        || name.len() > 120
        || name.chars().any(char::is_control)
    {
        return None;
    }
    Some(CurrencyQuote {
        name,
        chaos,
        change,
    })
}

fn collect_quotes(
    lines: &[serde_json::Value],
    parse: impl Fn(&serde_json::Value) -> Option<CurrencyQuote>,
) -> Result<BTreeMap<String, CurrencyQuote>, EconomyError> {
    if lines.len() > MAX_PRICES {
        return Err(EconomyError::InvalidData);
    }
    let had_lines = !lines.is_empty();
    let mut quotes = BTreeMap::new();
    for quote in lines.iter().filter_map(parse) {
        quotes
            .entry(quote.name.to_ascii_lowercase())
            .or_insert(quote);
    }
    if had_lines && quotes.is_empty() {
        return Err(EconomyError::InvalidData);
    }
    Ok(quotes)
}

pub async fn live_league_catalog(version: &str) -> Result<LeagueCatalogResponse, &'static str> {
    league_catalog(version, global_poe_economy().ok()).await
}

pub(crate) async fn league_catalog(
    version: &str,
    economy: Option<&PoeEconomy>,
) -> Result<LeagueCatalogResponse, &'static str> {
    let game = PoeGame::parse(version)?;
    let legacy_catalog = global_poe_catalog();
    let mut result = legacy_catalog.get_leagues(game.namespace(), Timestamp::now())?;
    if let Some(economy) = economy
        && let Ok(data) = economy.leagues(game).await
    {
        result.leagues = data
            .value
            .iter()
            .map(|league| match (game, league.name.as_str()) {
                (PoeGame::Poe2, "Standard") => "Standard 2".to_owned(),
                (PoeGame::Poe2, "Hardcore") => "Hardcore 2".to_owned(),
                _ => league.name.clone(),
            })
            .collect();
        result.status = data.status;
        result.observed_at = Some(data.observed_at);
        result.source = Some(ninja_url(game, "leagues").into());
    }
    Ok(result)
}

#[derive(Deserialize)]
struct QuoteQuery {
    league: Option<String>,
    item: Option<String>,
    category: Option<EconomyCategory>,
}

#[derive(Serialize)]
struct QuoteResponse<'a> {
    game: PoeGame,
    league: &'a str,
    category: EconomyCategory,
    observed_at: Timestamp,
    status: CatalogStatus,
    quotes: Vec<&'a CurrencyQuote>,
}

/// Public economy reads share the same bounded provider used by the Discord adapter.
pub fn economy_routes<S: Clone + Send + Sync + 'static>() -> axum::Router<S> {
    economy_routes_with(shared_poe_economy().ok().cloned())
}

fn economy_routes_with<S: Clone + Send + Sync + 'static>(
    economy: Option<Arc<PoeEconomy>>,
) -> axum::Router<S> {
    axum::Router::new()
        .route(
            "/api/gaming-hub/prices/{version}",
            axum::routing::get(price_endpoint),
        )
        .layer(axum::Extension(economy))
}

async fn price_endpoint(
    axum::Extension(economy): axum::Extension<Option<Arc<PoeEconomy>>>,
    axum::extract::Path(version): axum::extract::Path<String>,
    axum::extract::Query(query): axum::extract::Query<QuoteQuery>,
) -> Result<axum::Json<serde_json::Value>, (axum::http::StatusCode, &'static str)> {
    use axum::http::StatusCode;
    let game = PoeGame::parse(&version).map_err(|error| (StatusCode::BAD_REQUEST, error))?;
    if query
        .item
        .as_ref()
        .is_some_and(|item| item.trim().is_empty() || item.len() > 120)
        || query
            .league
            .as_ref()
            .is_some_and(|league| league.trim().is_empty() || league.len() > 120)
    {
        return Err((StatusCode::BAD_REQUEST, "Invalid league or item"));
    }
    let economy = economy.ok_or((StatusCode::SERVICE_UNAVAILABLE, "Economy unavailable"))?;
    let data = economy
        .prices(
            game,
            query.league.as_deref(),
            query.category.unwrap_or(EconomyCategory::Currency),
        )
        .await
        .map_err(|error| match error {
            EconomyError::UnknownLeague => (
                StatusCode::NOT_FOUND,
                "Unknown economy league for this game",
            ),
            _ => (StatusCode::SERVICE_UNAVAILABLE, "Economy unavailable"),
        })?;
    let snapshot = &data.value;
    let quotes = if let Some(item) = query.item.as_deref() {
        vec![
            snapshot
                .lookup(item)
                .ok_or((StatusCode::NOT_FOUND, "Currency unavailable in this market"))?,
        ]
    } else {
        snapshot.quotes().collect()
    };
    let value = serde_json::to_value(QuoteResponse {
        game,
        league: &snapshot.league,
        category: snapshot.category,
        observed_at: data.observed_at,
        status: data.status,
        quotes,
    })
    .map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not encode economy response",
        )
    })?;
    Ok(axum::Json(value))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemberLinkProvider {
    PoeAccount,
    PoeNinja,
}

impl MemberLinkProvider {
    pub(crate) fn from_provider(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "poe_account" => Some(Self::PoeAccount),
            "poe_ninja" => Some(Self::PoeNinja),
            _ => None,
        }
    }

    pub fn provider(self) -> &'static str {
        match self {
            Self::PoeAccount => "poe_account",
            Self::PoeNinja => "poe_ninja",
        }
    }

    pub fn profile(self, input: &str) -> Result<MemberProfile, &'static str> {
        let input = input.trim();
        if input.is_empty() || input.chars().any(char::is_control) {
            return Err("Invalid profile value");
        }
        let (subject, url) = match self {
            Self::PoeAccount => {
                // Modern PoE account names carry a discriminator, which must be URL-escaped.
                if input.len() > 64
                    || input.contains(['/', '\\', '@', '?', '\u{0060}', '%'])
                    || matches!(input, "." | "..")
                {
                    return Err("Invalid Path of Exile account name");
                }
                let mut url = Url::parse("https://www.pathofexile.com/account/view-profile/")
                    .expect("static Path of Exile profile origin");
                url.path_segments_mut()
                    .expect("profile URL is a base URL")
                    .pop_if_empty()
                    .push(input);
                (input.to_owned(), url)
            }
            Self::PoeNinja => {
                if input.len() > 400 || input.chars().any(char::is_whitespace) {
                    return Err("Invalid poe.ninja profile URL");
                }
                let url = Url::parse(input).map_err(|_| "Invalid poe.ninja profile URL")?;
                if !matches!(url.host_str(), Some("poe.ninja"))
                    || url.scheme() != "https"
                    || !url.username().is_empty()
                    || url.password().is_some()
                    || url.port().is_some()
                    || url.query().is_some()
                    || url.fragment().is_some()
                    || !url.path().starts_with("/profile/")
                    || url.path().trim_end_matches('/') == "/profile"
                {
                    return Err("Use an HTTPS profile URL on poe.ninja");
                }
                (url.as_str().to_owned(), url)
            }
        };
        Ok(MemberProfile {
            provider: self,
            subject,
            url: url.into(),
        })
    }

    pub async fn save(
        self,
        storage: &crate::storage::Storage,
        actor: pob::GuildMember<'_>,
        value: &str,
    ) -> anyhow::Result<MemberProfile> {
        let profile = self.profile(value).map_err(anyhow::Error::msg)?;
        let (guild, user) = actor.ids();
        let saved = storage
            .save_self_reported_account(crate::storage::LinkedAccount {
                id: uuid::Uuid::new_v4(),
                guild_id: guild.to_owned(),
                discord_user_id: user.to_owned(),
                provider: self.provider().to_owned(),
                provider_subject: profile.subject.clone(),
                attributes: serde_json::json!({ "self_reported": true }),
                verified_at: Timestamp::now(),
                synced_role_id: None,
            })
            .await?;
        anyhow::ensure!(saved, crate::storage::LinkedAccountConflict::Protected);
        Ok(profile)
    }

    pub async fn remove(
        self,
        storage: &crate::storage::Storage,
        actor: pob::GuildMember<'_>,
    ) -> anyhow::Result<bool> {
        let (guild, user) = actor.ids();
        storage
            .remove_self_reported_account(guild, user, self.provider())
            .await
    }

    pub async fn show(
        self,
        storage: &crate::storage::Storage,
        actor: pob::GuildMember<'_>,
    ) -> anyhow::Result<Option<MemberProfile>> {
        let (guild, user) = actor.ids();
        storage
            .get_linked_account(guild, user, self.provider())
            .await?
            .filter(crate::storage::LinkedAccount::is_self_reported)
            .map(|link| {
                self.profile(&link.provider_subject)
                    .map_err(anyhow::Error::msg)
            })
            .transpose()
    }
}

pub(crate) async fn member_profiles(
    storage: &crate::storage::Storage,
    actor: pob::GuildMember<'_>,
) -> anyhow::Result<Vec<(MemberProfile, bool)>> {
    let (guild, user) = actor.ids();
    let mut profiles = Vec::new();
    for link in storage.list_linked_accounts(guild, user).await? {
        let Some(provider) = MemberLinkProvider::from_provider(&link.provider) else {
            continue;
        };
        if let Ok(profile) = provider.profile(&link.provider_subject) {
            profiles.push((profile, !link.is_self_reported()));
        }
    }
    profiles.sort_unstable_by_key(|(profile, _)| profile.provider.provider());
    Ok(profiles)
}

#[derive(Debug, Serialize)]
pub struct MemberProfile {
    pub provider: MemberLinkProvider,
    pub subject: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameServerStatusReport {
    pub game_id: String,
    pub region: String,
    pub server_name: String,
    pub status: String, // "online" | "offline" | "maintenance" | "unknown"
    pub player_count: i32,
    pub last_checked_at: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CatalogStatus {
    Fresh,
    Stale,
    Unavailable,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LeagueKind {
    Permanent,
    Challenge,
    Event,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PoeLeagueEntry {
    pub name: String,
    pub kind: LeagueKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LeagueCatalogResponse {
    pub game: String,
    pub leagues: Vec<String>,
    pub status: CatalogStatus,
    pub observed_at: Option<Timestamp>,
    pub source: Option<String>,
}

#[derive(Debug, Clone)]
struct CachedLeagues {
    leagues: Vec<String>,
    observed_at: Timestamp,
    source: String,
}

pub struct PoeLeagueCatalog {
    pub ttl: SignedDuration,
    pub stale_grace: SignedDuration,
    poe1_cache: RwLock<Option<CachedLeagues>>,
    poe2_cache: RwLock<Option<CachedLeagues>>,
}

impl PoeLeagueCatalog {
    pub fn new(ttl: SignedDuration, stale_grace: SignedDuration) -> Self {
        Self {
            ttl,
            stale_grace,
            poe1_cache: RwLock::new(None),
            poe2_cache: RwLock::new(None),
        }
    }

    pub fn get_leagues(
        &self,
        version: &str,
        now: Timestamp,
    ) -> Result<LeagueCatalogResponse, &'static str> {
        let (game_name, cache_lock, permanent) = match version.to_lowercase().as_str() {
            "poe1" => (
                "Path of Exile 1",
                &self.poe1_cache,
                vec!["Standard".to_string(), "Hardcore".to_string()],
            ),
            "poe2" => (
                "Path of Exile 2",
                &self.poe2_cache,
                vec!["Standard 2".to_string(), "Hardcore 2".to_string()],
            ),
            _ => return Err("Version must be 'poe1' or 'poe2'"),
        };

        let guard = cache_lock
            .read()
            .map_err(|_| "Failed to acquire league cache read lock")?;

        if let Some(cached) = guard.as_ref() {
            let age = now.duration_since(cached.observed_at);
            if age <= self.ttl {
                return Ok(LeagueCatalogResponse {
                    game: game_name.to_string(),
                    leagues: cached.leagues.clone(),
                    status: CatalogStatus::Fresh,
                    observed_at: Some(cached.observed_at),
                    source: Some(cached.source.clone()),
                });
            } else if age <= self.ttl + self.stale_grace {
                return Ok(LeagueCatalogResponse {
                    game: game_name.to_string(),
                    leagues: cached.leagues.clone(),
                    status: CatalogStatus::Stale,
                    observed_at: Some(cached.observed_at),
                    source: Some(cached.source.clone()),
                });
            }
        }

        // No cache or expired beyond stale grace -> Unavailable, fallback to permanent leagues only
        Ok(LeagueCatalogResponse {
            game: game_name.to_string(),
            leagues: permanent,
            status: CatalogStatus::Unavailable,
            observed_at: None,
            source: None,
        })
    }

    pub fn update_leagues(
        &self,
        version: &str,
        leagues: Vec<String>,
        source: &str,
        observed_at: Timestamp,
    ) -> Result<(), &'static str> {
        match version.to_lowercase().as_str() {
            "poe1" => {
                // PoE 1 must not contain PoE 2 leagues
                for league in &leagues {
                    if league.contains("Standard 2")
                        || league.contains("Hardcore 2")
                        || league.contains("Early Access League")
                    {
                        return Err("PoE 1 must not contain PoE 2 leagues");
                    }
                    // Issue #347: Settlers of Kalguur ended in 2026; cannot be recorded as fresh
                    if league.eq_ignore_ascii_case("Settlers of Kalguur")
                        || league.eq_ignore_ascii_case("HC Settlers of Kalguur")
                    {
                        return Err(
                            "Settlers of Kalguur is a historical league and cannot be recorded as active",
                        );
                    }
                }
                let mut guard = self
                    .poe1_cache
                    .write()
                    .map_err(|_| "Failed to acquire poe1 cache lock")?;
                *guard = Some(CachedLeagues {
                    leagues,
                    observed_at,
                    source: source.to_string(),
                });
                Ok(())
            }
            "poe2" => {
                // PoE 2 must not contain PoE 1 leagues
                for league in &leagues {
                    if (league == "Standard" || league == "Hardcore")
                        || league.contains("Settlers of Kalguur")
                    {
                        return Err("PoE 2 must not contain PoE 1 leagues");
                    }
                }
                let mut guard = self
                    .poe2_cache
                    .write()
                    .map_err(|_| "Failed to acquire poe2 cache lock")?;
                *guard = Some(CachedLeagues {
                    leagues,
                    observed_at,
                    source: source.to_string(),
                });
                Ok(())
            }
            _ => Err("Version must be 'poe1' or 'poe2'"),
        }
    }
}

pub fn global_poe_catalog() -> &'static PoeLeagueCatalog {
    static INSTANCE: OnceLock<PoeLeagueCatalog> = OnceLock::new();
    INSTANCE.get_or_init(|| {
        PoeLeagueCatalog::new(
            SignedDuration::from_hours(1),
            SignedDuration::from_hours(24),
        )
    })
}

#[derive(Debug, Clone)]
pub struct PoeUpstreamClient {
    pub allowed_hosts: Vec<String>,
}

impl Default for PoeUpstreamClient {
    fn default() -> Self {
        Self {
            allowed_hosts: vec![
                "api.pathofexile.com".to_string(),
                "127.0.0.1".to_string(),
                "localhost".to_string(),
            ],
        }
    }
}

impl PoeUpstreamClient {
    pub fn new(allowed_hosts: Vec<String>) -> Self {
        Self { allowed_hosts }
    }

    pub fn validate_url(&self, target_url: &str) -> Result<url::Url, IntegrationError> {
        let parsed = url::Url::parse(target_url)
            .map_err(|e| IntegrationError::SsrfBlocked(format!("Invalid URL: {e}")))?;

        match parsed.scheme() {
            "http" | "https" => {}
            other => {
                return Err(IntegrationError::SsrfBlocked(format!(
                    "Unsupported scheme '{other}'"
                )));
            }
        }

        let host = parsed
            .host_str()
            .ok_or_else(|| IntegrationError::SsrfBlocked("Missing host".to_string()))?;

        if !self
            .allowed_hosts
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(host))
        {
            return Err(IntegrationError::SsrfBlocked(format!(
                "Host '{host}' is not in allowlist"
            )));
        }

        Ok(parsed)
    }

    pub fn handle_mock_response(
        &self,
        status_code: u16,
        body: Option<&str>,
        auth_token_for_leak_check: Option<&str>,
    ) -> Result<Vec<String>, IntegrationError> {
        if status_code == 429 {
            return Err(IntegrationError::RateLimited(60));
        }
        if (500..=599).contains(&status_code) {
            return Err(IntegrationError::ProviderError(format!(
                "Upstream returned HTTP {status_code}"
            )));
        }
        if status_code != 200 {
            return Err(IntegrationError::ProviderError(format!(
                "Unexpected status {status_code}"
            )));
        }

        let raw_body = body.unwrap_or("[]");
        if auth_token_for_leak_check.is_some_and(|token| raw_body.contains(token)) {
            return Err(IntegrationError::AuthenticationFailed(
                "Token leak detected in upstream payload".to_string(),
            ));
        }

        let parsed: Vec<String> = serde_json::from_str(raw_body).map_err(|e| {
            IntegrationError::ProviderError(format!("Failed to parse leagues JSON: {e}"))
        })?;

        Ok(parsed)
    }
}

pub struct GamingHubAdapter;

impl ProviderAdapter for GamingHubAdapter {
    fn provider_name(&self) -> &'static str {
        "gaming_hub"
    }

    fn capabilities(&self) -> Vec<ProviderCapability> {
        vec![
            ProviderCapability {
                name: "poe_separation".to_string(),
                description: "Strict isolation of PoE 1 and PoE 2 namespaces & leagues".to_string(),
                status: CapabilityStatus::Supported,
                read_only: true,
                requires_write_scope: false,
            },
            ProviderCapability {
                name: "crossplay_lfg".to_string(),
                description: "Aggregated Looking For Group across Steam, MC, PoE".to_string(),
                status: CapabilityStatus::Supported,
                read_only: false,
                requires_write_scope: false,
            },
            ProviderCapability {
                name: "server_status".to_string(),
                description: "Official game server status monitor with unknown-state handling"
                    .to_string(),
                status: CapabilityStatus::Supported,
                read_only: true,
                requires_write_scope: false,
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) async fn seed_fixture_markets(economy: &PoeEconomy) {
        for (game, league, price, counter) in [
            (PoeGame::Poe1, "Fixture One", 100.0, "Chaos Orb"),
            (PoeGame::Poe2, "Fixture Two", 140.0, "Exalted Orb"),
        ] {
            let mut state = economy.state(game).lock().await;
            state.leagues.cached = Some(CachedEconomy {
                value: Arc::new(vec![EconomyLeague {
                    id: league.into(),
                    name: league.into(),
                }]),
                observed_at: Timestamp::now(),
                confirmed_at: Timestamp::now(),
                validated_at: Instant::now(),
                etag: None,
            });
            state
                .snapshots
                .entry((league.into(), EconomyCategory::Currency))
                .or_default()
                .cached = Some(CachedEconomy {
                value: Arc::new(PriceSnapshot {
                    game,
                    league: league.into(),
                    category: EconomyCategory::Currency,
                    exchange: None,
                    prices: BTreeMap::from([(
                        "divine orb".into(),
                        CurrencyQuote {
                            name: "Divine Orb".into(),
                            chaos: price,
                            change: Some(TrendChange {
                                percent: 5.0,
                                counter_currency: counter.into(),
                            }),
                        },
                    )]),
                }),
                observed_at: Timestamp::now(),
                confirmed_at: Timestamp::now(),
                validated_at: Instant::now(),
                etag: None,
            });
        }
    }

    #[tokio::test]
    async fn price_routes_use_separate_cached_markets_offline() {
        let economy = Arc::new(PoeEconomy::new().unwrap());
        seed_fixture_markets(&economy).await;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!(
            "http://{}/api/gaming-hub/prices",
            listener.local_addr().unwrap()
        );
        let server = tokio::spawn(async move {
            axum::serve(listener, economy_routes_with::<()>(Some(economy)))
                .await
                .unwrap();
        });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        for (game, price, counter) in [("poe1", 100.0, "Chaos Orb"), ("poe2", 140.0, "Exalted Orb")]
        {
            let body: serde_json::Value = client
                .get(format!("{base}/{game}?item=div"))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            assert_eq!(body["quotes"][0]["chaos"], price);
            assert_eq!(body["quotes"][0]["change"]["counter_currency"], counter);
        }
        let wrong = client
            .get(format!("{base}/poe1?league=Fixture%20Two"))
            .send()
            .await
            .unwrap();
        assert_eq!(wrong.status(), reqwest::StatusCode::NOT_FOUND);
        server.abort();
    }

    #[test]
    fn test_poe_catalog_initial_state_is_unavailable_and_no_settlers_of_kalguur() {
        let catalog = PoeLeagueCatalog::new(
            SignedDuration::from_hours(1),
            SignedDuration::from_hours(24),
        );
        let now = Timestamp::now();

        let poe1 = catalog.get_leagues("poe1", now).unwrap();
        assert_eq!(poe1.game, "Path of Exile 1");
        assert_eq!(poe1.status, CatalogStatus::Unavailable);
        assert_eq!(poe1.leagues, vec!["Standard", "Hardcore"]);
        assert!(
            !poe1.leagues.contains(&"Settlers of Kalguur".to_string()),
            "Historical Settlers of Kalguur must NOT be returned as active"
        );
        assert!(poe1.observed_at.is_none());
        assert!(poe1.source.is_none());

        let poe2 = catalog.get_leagues("poe2", now).unwrap();
        assert_eq!(poe2.game, "Path of Exile 2");
        assert_eq!(poe2.status, CatalogStatus::Unavailable);
        assert_eq!(poe2.leagues, vec!["Standard 2", "Hardcore 2"]);
        assert!(poe2.observed_at.is_none());
    }

    #[test]
    fn test_poe_catalog_fresh_stale_lifecycle_and_poe2_dated_leagues() {
        let catalog = PoeLeagueCatalog::new(
            SignedDuration::from_hours(1),
            SignedDuration::from_hours(24),
        );
        let t0 = Timestamp::now();

        // 1. PoE 2 receives dated leagues (e.g. Forbidden Rites, Runes of Aldur)
        catalog
            .update_leagues(
                "poe2",
                vec![
                    "Standard 2".to_string(),
                    "Hardcore 2".to_string(),
                    "Forbidden Rites".to_string(),
                    "Runes of Aldur".to_string(),
                ],
                "https://api.pathofexile.com/leagues",
                t0,
            )
            .unwrap();

        // Immediately after -> Fresh
        let res_fresh = catalog
            .get_leagues("poe2", t0 + SignedDuration::from_mins(10))
            .unwrap();
        assert_eq!(res_fresh.status, CatalogStatus::Fresh);
        assert_eq!(res_fresh.observed_at, Some(t0));
        assert!(res_fresh.leagues.contains(&"Forbidden Rites".to_string()));
        assert!(res_fresh.leagues.contains(&"Runes of Aldur".to_string()));

        // After TTL but before stale grace (e.g. +2 hours) -> Stale
        let res_stale = catalog
            .get_leagues("poe2", t0 + SignedDuration::from_hours(2))
            .unwrap();
        assert_eq!(res_stale.status, CatalogStatus::Stale);
        assert_eq!(res_stale.observed_at, Some(t0));

        // After stale grace (e.g. +26 hours) -> Unavailable with permanent fallback
        let res_unavail = catalog
            .get_leagues("poe2", t0 + SignedDuration::from_hours(26))
            .unwrap();
        assert_eq!(res_unavail.status, CatalogStatus::Unavailable);
        assert_eq!(res_unavail.leagues, vec!["Standard 2", "Hardcore 2"]);
    }

    #[test]
    fn test_poe1_rejects_settlers_and_cross_game_contamination() {
        let catalog = PoeLeagueCatalog::new(
            SignedDuration::from_hours(1),
            SignedDuration::from_hours(24),
        );
        let now = Timestamp::now();

        // Reject Settlers of Kalguur in PoE 1
        let err_settlers = catalog.update_leagues(
            "poe1",
            vec!["Standard".to_string(), "Settlers of Kalguur".to_string()],
            "test_source",
            now,
        );
        assert!(err_settlers.is_err());

        // Reject PoE 2 leagues in PoE 1
        let err_poe2_in_poe1 =
            catalog.update_leagues("poe1", vec!["Standard 2".to_string()], "test_source", now);
        assert!(err_poe2_in_poe1.is_err());

        // Reject PoE 1 leagues in PoE 2
        let err_poe1_in_poe2 =
            catalog.update_leagues("poe2", vec!["Standard".to_string()], "test_source", now);
        assert!(err_poe1_in_poe2.is_err());

        // Invalid version returns error
        assert!(catalog.get_leagues("poe3", now).is_err());
    }

    #[test]
    fn current_overviews_keep_market_paths_price_units_and_trend_pairs_separate() {
        let one = overview_url(
            PoeGame::Poe1,
            "League & Example",
            EconomyCategory::Fragments,
        );
        let two = overview_url(
            PoeGame::Poe2,
            "League & Example",
            EconomyCategory::Fragments,
        );
        assert!(one.path().starts_with("/poe1/"));
        assert!(two.path().starts_with("/poe2/"));
        assert_eq!(one.query_pairs().last().unwrap().1, "Fragment");
        assert_eq!(two.query_pairs().last().unwrap().1, "Fragments");
        assert_eq!(two.query_pairs().next().unwrap().1, "League & Example");

        let stash = br#"{"lines":[{"currencyTypeName":"Divine Orb","chaosEquivalent":173.0,
            "receiveSparkLine":{"totalChange":10.0,"data":[0.0, null, 10.0]}},{}]}"#;
        let exchange = br#"{"core":{"primary":"divine","rates":{"chaos":14.0,"exalted":300}},
            "items":[{"id":"divine","name":"Divine Orb"},{"id":"exalted","name":"Exalted Orb"}],
            "lines":[{"id":"divine","primaryValue":1.0,"maxVolumeCurrency":"exalted",
            "sparkline":{"totalChange":2.0,"data":[0.0,2.0]}}]}"#;
        let one = parse_poe1(stash, EconomyCategory::Currency).unwrap();
        let two = parse_poe2(&decode(exchange).unwrap()).unwrap();
        assert_eq!(one["divine orb"].chaos, 173.0);
        assert_eq!(
            one["divine orb"].change.as_ref().unwrap().counter_currency,
            "chaos"
        );
        assert_eq!(two["divine orb"].chaos, 14.0);
        assert_eq!(
            two["divine orb"].change.as_ref().unwrap().counter_currency,
            "exalted"
        );
        assert!(decode::<ExchangeOverview>(stash).is_err());
        assert!(parse_poe1(exchange, EconomyCategory::Currency).is_err());
        let snapshot = PriceSnapshot {
            game: PoeGame::Poe2,
            league: "Fixture league".into(),
            category: EconomyCategory::Currency,
            prices: two,
            exchange: None,
        };
        let quote = snapshot.lookup(" div ").unwrap();
        assert!(WatchDirection::Below.matches(quote.chaos, 14.0));
        assert!(WatchDirection::Above.matches(quote.chaos, 14.0));
        assert!(!WatchDirection::Below.matches(quote.chaos, f64::NAN));
    }

    #[tokio::test]
    async fn economy_cache_revalidates_uses_stale_data_and_skips_retry_during_backoff() {
        use axum::{
            Router, extract::State, http::HeaderMap, http::StatusCode, response::IntoResponse,
        };
        use std::sync::atomic::{AtomicUsize, Ordering};
        let count = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route(
                "/",
                axum::routing::get(
                    |State(count): State<Arc<AtomicUsize>>, headers: HeaderMap| async move {
                        match count.fetch_add(1, Ordering::SeqCst) {
                            0 => (
                                [(ETAG, HeaderValue::from_static("\"fixture\""))],
                                r#"[{"id":"Fixture","name":"Fixture"}]"#,
                            )
                                .into_response(),
                            1 if headers
                                .get(IF_NONE_MATCH)
                                .is_some_and(|tag| tag == "\"fixture\"") =>
                            {
                                StatusCode::NOT_MODIFIED.into_response()
                            }
                            _ => (StatusCode::TOO_MANY_REQUESTS, [("retry-after", "100")])
                                .into_response(),
                        }
                    },
                ),
            )
            .with_state(Arc::clone(&count));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let mut slot = EconomySlot::default();
        let first = refresh(
            &client,
            &mut slot,
            url.clone(),
            Duration::ZERO,
            parse_leagues,
        )
        .await
        .unwrap();
        let second = refresh(
            &client,
            &mut slot,
            url.clone(),
            Duration::ZERO,
            parse_leagues,
        )
        .await
        .unwrap();
        assert_eq!(first.observed_at, second.observed_at);
        assert!(second.confirmed_at >= first.confirmed_at);
        assert_eq!(second.status, CatalogStatus::Fresh);
        let third = refresh(
            &client,
            &mut slot,
            url.clone(),
            Duration::ZERO,
            parse_leagues,
        )
        .await
        .unwrap();
        let fourth = refresh(&client, &mut slot, url, Duration::ZERO, parse_leagues)
            .await
            .unwrap();
        assert_eq!(third.status, CatalogStatus::Stale);
        assert_eq!(fourth.value[0].id, "Fixture");
        assert_eq!(count.load(Ordering::SeqCst), 3);
        server.abort();
    }

    #[tokio::test]
    async fn member_profiles_validate_and_stay_scoped_to_the_authenticated_guild_user() {
        let storage = crate::storage::Storage::memory();
        let link = MemberLinkProvider::PoeAccount;
        let owner = pob::GuildMember::new("41", "71").unwrap();
        let other_user = pob::GuildMember::new("41", "72").unwrap();
        let other_guild = pob::GuildMember::new("42", "71").unwrap();
        let saved = link.save(&storage, owner, "Synthetic#1234").await.unwrap();
        assert!(saved.url.ends_with("/Synthetic%231234"));
        assert_eq!(
            link.show(&storage, owner).await.unwrap().unwrap().subject,
            "Synthetic#1234"
        );
        assert!(link.show(&storage, other_user).await.unwrap().is_none());
        assert!(link.show(&storage, other_guild).await.unwrap().is_none());
        link.save(&storage, owner, "Different#1234").await.unwrap();
        assert_eq!(
            link.show(&storage, owner).await.unwrap().unwrap().subject,
            "Different#1234"
        );
        assert!(link.show(&storage, other_user).await.unwrap().is_none());
        assert!(link.remove(&storage, owner).await.unwrap());
        assert!(link.show(&storage, owner).await.unwrap().is_none());
        let ninja = MemberLinkProvider::PoeNinja;
        assert!(
            ninja
                .profile("https://poe.ninja/profile/Synthetic-1234")
                .is_ok()
        );
        assert!(
            ninja
                .profile("https://poe.ninja.example/profile/Synthetic-1234")
                .is_err()
        );
        assert!(
            ninja
                .profile("https://example@poe.ninja/profile/Synthetic-1234")
                .is_err()
        );
        assert!(
            ninja
                .profile("https://poe.ninja/profile/Synthetic?data=sensitive")
                .is_err()
        );
    }

    #[tokio::test]
    async fn trade_commands_return_only_the_existing_rust_host_actions() {
        use crate::lua::{LuaAction, LuaEngine, LuaExecutionContext, LuaLimits};
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let module = dir.path().join("poe_economy");
        std::fs::create_dir(&module).unwrap();
        std::fs::write(
            module.join("module.lua"),
            include_str!("../../../scripts/poe_economy/module.lua"),
        )
        .unwrap();
        std::fs::write(
            module.join("config.json"),
            include_str!("../../../scripts/poe_economy/config.json"),
        )
        .unwrap();
        let lua = LuaEngine::load(
            dir.path(),
            LuaLimits {
                memory_bytes: 8 * 1024 * 1024,
                instruction_limit: 100_000,
                hook_granularity: 100,
            },
        )
        .unwrap();
        let mut ctx = LuaExecutionContext {
            guild_id: Some("41".into()),
            channel_id: "61".into(),
            user_id: "71".into(),
            user_name: "Synthetic".into(),
            member_roles: vec![],
            member_permissions: "0".into(),
            locale: "en-US".into(),
            options: json!({"game": "poe2", "item": "@everyone\nSynthetic", "price": "2 ex"}),
            config: json!({"trade_channel_id": "62"}),
        };
        let actions = lua
            .execute_command("poe_economy", "poe_wts", ctx.clone())
            .await
            .unwrap();
        let [
            LuaAction::SendMessage {
                channel_id: Some(channel),
                content,
            },
        ] = actions.as_slice()
        else {
            panic!("expected one authorized host action");
        };
        assert_eq!(channel, "62");
        assert!(content.ends_with("<@71>"));
        assert!(content.starts_with("**PoE 2 · WTS**"));
        assert!(content.contains("\\@everyone Synthetic"));

        ctx.options = json!({"game":"poe1","item":"Synthetic item","price":"3 chaos"});
        ctx.config = lua.default_config("poe_economy").await;
        let actions = lua
            .execute_command("poe_economy", "poe_wtb", ctx.clone())
            .await
            .unwrap();
        assert!(
            matches!(actions.as_slice(), [LuaAction::SendMessage { channel_id: None, content }] if content.contains("PoE 1 · WTB"))
        );

        ctx.guild_id = None;
        let actions = lua
            .execute_command("poe_economy", "poe_wtb", ctx)
            .await
            .unwrap();
        assert!(matches!(
            actions.as_slice(),
            [LuaAction::Reply {
                ephemeral: true,
                ..
            }]
        ));
    }

    #[tokio::test]
    #[ignore = "makes a small number of public economy reads to poe.ninja"]
    async fn live_economy_price_and_league_paths() {
        let app = economy_routes::<()>();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        for game in [PoeGame::Poe1, PoeGame::Poe2] {
            let version = game.namespace();
            let catalog = live_league_catalog(version).await.unwrap();
            assert_eq!(catalog.status, CatalogStatus::Fresh);
            assert!(!catalog.leagues.is_empty());
            let response = client
                .get(format!(
                    "{origin}/api/gaming-hub/prices/{version}?item=divine"
                ))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            let body: serde_json::Value = response.json().await.unwrap();
            assert_eq!(body["game"], version);
            assert_eq!(body["quotes"][0]["name"], "Divine Orb");
            assert!(body["quotes"][0]["chaos"].as_f64().unwrap() > 0.0);
        }
        server.abort();
    }

    #[test]
    fn test_upstream_client_ssrf_and_error_handling() {
        let client = PoeUpstreamClient::default();

        // Valid URLs
        assert!(
            client
                .validate_url("https://api.pathofexile.com/leagues")
                .is_ok()
        );
        assert!(client.validate_url("http://127.0.0.1:8080/mock").is_ok());

        // SSRF blocked
        assert!(
            client
                .validate_url("https://malicious.internal.corp/secret")
                .is_err()
        );
        assert!(client.validate_url("file:///etc/passwd").is_err());

        // Mock status 200
        let parsed = client
            .handle_mock_response(200, Some("[\"Standard\", \"Hardcore\"]"), None)
            .unwrap();
        assert_eq!(parsed, vec!["Standard", "Hardcore"]);

        // Mock 429
        assert!(matches!(
            client.handle_mock_response(429, None, None),
            Err(IntegrationError::RateLimited(_))
        ));

        // Mock 500
        assert!(matches!(
            client.handle_mock_response(500, None, None),
            Err(IntegrationError::ProviderError(_))
        ));

        // Token leak detection
        let leak_res = client.handle_mock_response(
            200,
            Some("[\"secret_token_12345\"]"),
            Some("secret_token_12345"),
        );
        assert!(matches!(
            leak_res,
            Err(IntegrationError::AuthenticationFailed(_))
        ));
    }
}
