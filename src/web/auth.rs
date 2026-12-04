use crate::datetime::Timestamp;
#[cfg(test)]
use crate::datetime::days;
use jiff::SignedDuration;
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};

use axum::{
    Json,
    extract::{Query, State},
    http::{
        HeaderMap, HeaderValue, StatusCode,
        header::{COOKIE, SET_COOKIE},
    },
    response::{IntoResponse, Redirect, Response},
};
use dashmap::DashMap;
use serde::Deserialize;
use serenity::all::Permissions;
use url::Url;
use uuid::Uuid;

use super::{WebState, routes::ApiError};

pub(crate) const SESSION_COOKIE: &str = "rusty_discord_bot_session";
const OAUTH_STATE_COOKIE: &str = "rusty_oauth_state";
const DISCORD_AUTHORIZE_URL: &str = "https://discord.com/oauth2/authorize";
const DISCORD_TOKEN_URL: &str = "https://discord.com/api/v10/oauth2/token";
const DISCORD_USER_URL: &str = "https://discord.com/api/v10/users/@me";
const DISCORD_GUILDS_URL: &str = "https://discord.com/api/v10/users/@me/guilds";
const ADMINISTRATOR: u64 = 1 << 3;
const MANAGE_GUILD: u64 = 1 << 5;
pub const MANAGE_ROLES: u64 = 1 << 28;

pub const MAX_PENDING_OAUTH_STATES: usize = 1_000;
pub const MAX_LOGIN_REQUESTS_PER_MINUTE_PER_IP: u32 = 10;
pub const MAX_GLOBAL_LOGIN_REQUESTS_PER_MINUTE: u32 = 60;
pub const GUILD_PERMISSIONS_CACHE_TTL_SECONDS: i64 = 60;

#[derive(Clone, Debug)]
pub struct CachedGuildPermission {
    pub can_manage: bool,
    pub checked_at: Timestamp,
}

#[derive(Debug)]
pub struct LoginRateLimiter {
    per_ip: DashMap<String, (Timestamp, u32)>,
    global: AtomicU32,
    global_window_start: AtomicI64,
    global_lock: std::sync::Mutex<()>,
}

impl Default for LoginRateLimiter {
    fn default() -> Self {
        Self {
            per_ip: DashMap::new(),
            global: AtomicU32::new(0),
            global_window_start: AtomicI64::new(Timestamp::now().as_second()),
            global_lock: std::sync::Mutex::new(()),
        }
    }
}

impl LoginRateLimiter {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn check_and_record(&self, ip: &str) -> Result<(), ApiError> {
        let now = Timestamp::now();
        let now_ts = now.as_second();

        // 1. Evaluate per-IP limit first without consuming global accepted-login slots
        {
            let mut entry = self.per_ip.entry(ip.to_owned()).or_insert_with(|| (now, 0));
            let (ip_window_start, count) = entry.value_mut();
            if now - *ip_window_start >= SignedDuration::from_secs(60) {
                *ip_window_start = now;
                *count = 1;
            } else {
                if *count >= MAX_LOGIN_REQUESTS_PER_MINUTE_PER_IP {
                    return Err(ApiError::too_many_requests(
                        "Too many login attempts from your IP address. Please wait a moment.",
                    ));
                }
                *count = count.saturating_add(1);
            }
        }

        // 2. Per-IP check passed: atomically reserve global budget
        let _guard = self.global_lock.lock().unwrap_or_else(|e| e.into_inner());
        let window_start = self.global_window_start.load(Ordering::SeqCst);
        if now_ts.saturating_sub(window_start) >= 60 {
            self.global_window_start.store(now_ts, Ordering::SeqCst);
            self.global.store(1, Ordering::SeqCst);
        } else {
            let current = self.global.load(Ordering::SeqCst);
            if current >= MAX_GLOBAL_LOGIN_REQUESTS_PER_MINUTE {
                // Roll back per-IP increment so failed global attempt does not consume user's slot
                if let Some(mut entry) = self.per_ip.get_mut(ip) {
                    let (_, count) = entry.value_mut();
                    *count = count.saturating_sub(1);
                }
                return Err(ApiError::too_many_requests(
                    "Too many login attempts on the server. Please try again shortly.",
                ));
            }
            self.global.store(current + 1, Ordering::SeqCst);
        }

        Ok(())
    }

    pub fn cleanup_old_windows(&self) {
        let cutoff = Timestamp::now() - SignedDuration::from_secs(120);
        self.per_ip.retain(|_, (timestamp, _)| *timestamp > cutoff);
    }
}

pub use crate::session::{DashboardGuild, DashboardUser, Session};

#[derive(Deserialize, Clone)]
pub struct OAuthCallback {
    pub state: String,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub error_description: Option<String>,
}

#[derive(Deserialize)]
struct OAuthToken {
    access_token: String,
}

pub async fn login(
    State(state): State<WebState>,
    axum::extract::ConnectInfo(peer_addr): axum::extract::ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let client_ip = resolve_client_ip(
        Some(peer_addr.ip()),
        &headers,
        &state.app.config.trusted_proxies,
    );
    state.login_rate_limiter.check_and_record(&client_ip)?;

    let pending = state
        .app
        .sessions
        .count_pending_oauth_states()
        .await
        .unwrap_or(0);
    if pending >= MAX_PENDING_OAUTH_STATES {
        cleanup_stale_records(&state).await;
        let pending_after = state
            .app
            .sessions
            .count_pending_oauth_states()
            .await
            .unwrap_or(0);
        if pending_after >= MAX_PENDING_OAUTH_STATES {
            return Err(ApiError::too_many_requests(
                "Pending login attempts limit reached. Please try again shortly.",
            ));
        }
    }

    let csrf_state = Uuid::new_v4().to_string();
    state
        .app
        .sessions
        .save_oauth_state(&csrf_state)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;

    let mut url =
        Url::parse(DISCORD_AUTHORIZE_URL).map_err(|error| ApiError::internal(error.to_string()))?;
    url.query_pairs_mut()
        .append_pair("client_id", &state.app.config.discord_client_id)
        .append_pair("redirect_uri", &state.app.config.discord_oauth_redirect_url)
        .append_pair("response_type", "code")
        .append_pair("scope", "identify guilds")
        .append_pair("state", &csrf_state);

    let mut response = Redirect::temporary(url.as_str()).into_response();
    response.headers_mut().insert(
        SET_COOKIE,
        HeaderValue::from_str(&oauth_state_cookie(
            &csrf_state,
            state.app.config.session_cookie_secure,
        ))
        .map_err(|e| ApiError::internal(e.to_string()))?,
    );
    Ok(response)
}

pub async fn callback(
    State(state): State<WebState>,
    headers: HeaderMap,
    Query(query): Query<OAuthCallback>,
) -> Result<Response, ApiError> {
    if cookie_value(&headers, OAUTH_STATE_COOKIE).as_deref() != Some(query.state.as_str()) {
        return Err(ApiError::bad_request(
            "OAuth login was not initiated in this browser.",
        ));
    }

    let valid_state = state
        .app
        .sessions
        .consume_oauth_state(&query.state)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if !valid_state {
        return Err(ApiError::bad_request(
            "Invalid OAuth2 login state or session expired.",
        ));
    }

    if let Some(ref err) = query.error {
        tracing::warn!(
            oauth_error = %err,
            error_description = ?query.error_description,
            "Discord OAuth authorization was denied or returned an error"
        );
        return Err(ApiError::bad_request(
            "Discord authorization was denied or requires new consent. Please log in again.",
        ));
    }

    let code = query
        .code
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| ApiError::bad_request("Missing Discord authorization code."))?;

    let token = state
        .app
        .http_client
        .post(DISCORD_TOKEN_URL)
        .basic_auth(
            &state.app.config.discord_client_id,
            Some(&state.app.config.discord_client_secret),
        )
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            (
                "redirect_uri",
                state.app.config.discord_oauth_redirect_url.as_str(),
            ),
        ])
        .send()
        .await
        .map_err(ApiError::upstream)?
        .error_for_status()
        .map_err(ApiError::upstream)?
        .json::<OAuthToken>()
        .await
        .map_err(ApiError::upstream)?;

    let user = state
        .app
        .http_client
        .get(DISCORD_USER_URL)
        .bearer_auth(&token.access_token)
        .send()
        .await
        .map_err(ApiError::upstream)?
        .error_for_status()
        .map_err(ApiError::upstream)?
        .json::<DashboardUser>()
        .await
        .map_err(ApiError::upstream)?;

    let guilds = state
        .app
        .http_client
        .get(DISCORD_GUILDS_URL)
        .bearer_auth(&token.access_token)
        .send()
        .await
        .map_err(ApiError::upstream)?
        .error_for_status()
        .map_err(ApiError::upstream)?
        .json::<Vec<DashboardGuild>>()
        .await
        .map_err(ApiError::upstream)?;

    let session_id = Uuid::new_v4().to_string();
    let csrf_token = Uuid::new_v4().to_string();
    let expires_at = Timestamp::now()
        .checked_add(SignedDuration::from_secs(
            state.app.config.session_ttl_seconds,
        ))
        .map_err(|_| ApiError::internal("dashboard session expiry is out of range"))?;

    state
        .app
        .sessions
        .save_session(
            &session_id,
            user,
            guilds,
            csrf_token,
            expires_at,
            None, // Discord access token is discarded after OAuth lookup
        )
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;

    let mut response = Redirect::to("/").into_response();
    response.headers_mut().append(
        SET_COOKIE,
        HeaderValue::from_str(&session_cookie(
            &session_id,
            state.app.config.session_ttl_seconds,
            state.app.config.session_cookie_secure,
        ))
        .map_err(|error| ApiError::internal(error.to_string()))?,
    );
    response.headers_mut().append(
        SET_COOKIE,
        HeaderValue::from_str(&expired_oauth_state_cookie(
            state.app.config.session_cookie_secure,
        ))
        .map_err(|error| ApiError::internal(error.to_string()))?,
    );
    Ok(response)
}

pub async fn current_session(
    State(state): State<WebState>,
    headers: HeaderMap,
) -> Result<Json<Session>, ApiError> {
    let (_, session) = authenticate(&state, &headers).await?;
    Ok(Json(session))
}

pub async fn logout(
    State(state): State<WebState>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let (session_id, session) = authenticate(&state, &headers).await?;
    verify_csrf(&headers, &session)?;
    state
        .app
        .sessions
        .delete_session(&session_id)
        .await
        .map_err(|error| {
            tracing::error!(?error, "dashboard session revocation failed");
            ApiError::internal("dashboard session revocation failed")
        })?;
    state
        .permissions_cache
        .retain(|(user_id, _), _| user_id != &session.user.id);

    let mut response = StatusCode::NO_CONTENT.into_response();
    response.headers_mut().insert(
        SET_COOKIE,
        HeaderValue::from_str(&expired_session_cookie(
            state.app.config.session_cookie_secure,
        ))
        .map_err(|error| ApiError::internal(error.to_string()))?,
    );
    Ok(response)
}

pub async fn authenticate(
    state: &WebState,
    headers: &HeaderMap,
) -> Result<(String, Session), ApiError> {
    let session_id = cookie_value(headers, SESSION_COOKIE)
        .ok_or_else(|| ApiError::unauthorized("Please log in via Discord."))?;
    let session = state
        .app
        .sessions
        .get_session(&session_id)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::unauthorized("Session expired. Please log in again."))?;

    Ok((session_id, session))
}

pub fn verify_csrf(headers: &HeaderMap, session: &Session) -> Result<(), ApiError> {
    let provided = headers
        .get("x-csrf-token")
        .and_then(|value| value.to_str().ok());
    if provided != Some(session.csrf_token.as_str()) {
        return Err(ApiError::forbidden("Invalid CSRF token."));
    }
    Ok(())
}

pub async fn ensure_guild_access(
    state: &WebState,
    session: &Session,
    guild_id: &str,
) -> Result<(), ApiError> {
    check_guild_access(state, session, guild_id, true).await
}

pub(super) async fn ensure_current_guild_access(
    state: &WebState,
    session: &Session,
    guild_id: &str,
) -> Result<(), ApiError> {
    check_guild_access(state, session, guild_id, false).await
}

async fn check_guild_access(
    state: &WebState,
    session: &Session,
    guild_id: &str,
    allow_cached: bool,
) -> Result<(), ApiError> {
    if !session.guilds.iter().any(|guild| guild.id == guild_id) {
        return Err(ApiError::forbidden(
            "You do not have permission to manage this server.",
        ));
    }

    let cache_key = (session.user.id.clone(), guild_id.to_owned());
    let now = Timestamp::now();

    if allow_cached
        && let Some(entry) = state.permissions_cache.get(&cache_key)
        && now - entry.checked_at < SignedDuration::from_secs(GUILD_PERMISSIONS_CACHE_TTL_SECONDS)
    {
        if entry.can_manage {
            return Ok(());
        } else {
            return Err(ApiError::forbidden(
                "Permissions to manage this server have been revoked.",
            ));
        }
    }

    let can_manage = revalidate_guild_permission(state, session, guild_id).await?;
    state.permissions_cache.insert(
        cache_key,
        CachedGuildPermission {
            can_manage,
            checked_at: now,
        },
    );

    if can_manage {
        Ok(())
    } else {
        Err(ApiError::forbidden(
            "Permissions to manage this server have been revoked.",
        ))
    }
}

pub async fn ensure_guild_member_access(
    state: &WebState,
    session: &Session,
    guild_id: &str,
) -> Result<(), ApiError> {
    // 1. Fast rejection if guild is not in session.guilds
    if !session.guilds.iter().any(|g| g.id == guild_id) {
        return Err(ApiError::forbidden("You are not a member of this server."));
    }

    // 2. If user is in session guilds and has manage rights (or manage rights already cached), they are definitely a member
    let cache_key = (session.user.id.clone(), guild_id.to_owned());
    let now = Timestamp::now();
    if let Some(entry) = state.permissions_cache.get(&cache_key)
        && now - entry.checked_at < SignedDuration::from_secs(GUILD_PERMISSIONS_CACHE_TTL_SECONDS)
        && entry.can_manage
    {
        return Ok(());
    }

    // 3. In mock or test mode, session.guilds presence is sufficient
    if state.app.config.is_offline_mode() {
        return Ok(());
    }

    if discord_guild_has_member(state, guild_id, &session.user.id).await? {
        Ok(())
    } else {
        Err(ApiError::forbidden("You are not a member of this server."))
    }
}

pub(super) async fn discord_guild_has_member(
    state: &WebState,
    guild_id: &str,
    user_id: &str,
) -> Result<bool, ApiError> {
    crate::storage::validate_snowflake("guild_id", guild_id)
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    crate::storage::validate_snowflake("user_id", user_id)
        .map_err(|e| ApiError::bad_request(e.to_string()))?;

    let base_url = &state.app.config.discord_api_base_url;
    let member_url = format!("{base_url}/guilds/{guild_id}/members/{user_id}");
    let response = state
        .app
        .http_client
        .get(&member_url)
        .header(
            reqwest::header::AUTHORIZATION,
            format!("Bot {}", state.app.config.discord_token),
        )
        .send()
        .await
        .map_err(|error| ApiError::upstream(error.without_url()))?;

    match response.status() {
        StatusCode::OK => Ok(true),
        StatusCode::NOT_FOUND | StatusCode::FORBIDDEN => Ok(false),
        status => {
            tracing::warn!(
                %status,
                guild_id,
                "Discord API returned error when checking guild membership; failing closed"
            );
            Err(ApiError::forbidden(
                "Guild membership could not be verified at this time.",
            ))
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct CachedChannelScope {
    pub guild_id: Option<String>,
    #[serde(rename = "type")]
    pub channel_type: u8,
    pub parent_id: Option<String>,
}

static CHANNEL_SCOPE_CACHE: std::sync::LazyLock<DashMap<String, (CachedChannelScope, Timestamp)>> =
    std::sync::LazyLock::new(DashMap::new);

async fn fetch_cached_channel_scope(
    state: &WebState,
    channel_id: &str,
) -> Result<CachedChannelScope, ApiError> {
    let base_url = &state.app.config.discord_api_base_url;
    let now = Timestamp::now();
    if let Some(entry) = CHANNEL_SCOPE_CACHE.get(channel_id)
        && now - entry.1 < SignedDuration::from_secs(15)
    {
        return Ok(entry.0.clone());
    }

    let chan_url = format!("{base_url}/channels/{channel_id}");
    let chan_resp = state
        .app
        .http_client
        .get(&chan_url)
        .header(
            reqwest::header::AUTHORIZATION,
            format!("Bot {}", state.app.config.discord_token),
        )
        .send()
        .await
        .map_err(ApiError::upstream)?;

    if chan_resp.status() == StatusCode::FORBIDDEN || chan_resp.status() == StatusCode::NOT_FOUND {
        return Err(ApiError::forbidden(
            "Brak dostępu do kanału: kanał nie istnieje lub bot nie ma do niego dostępu",
        ));
    }

    if !chan_resp.status().is_success() {
        return Err(ApiError::forbidden(
            "Nie udało się zweryfikować kanału w Discord API",
        ));
    }

    let scope = chan_resp
        .json::<CachedChannelScope>()
        .await
        .map_err(ApiError::upstream)?;

    CHANNEL_SCOPE_CACHE.insert(channel_id.to_string(), (scope.clone(), now));
    Ok(scope)
}

async fn check_member_channel_view_perms(
    state: &WebState,
    session: &Session,
    channel_id: &str,
    channel_scope: &CachedChannelScope,
) -> Result<(), ApiError> {
    let base_url = &state.app.config.discord_api_base_url;
    let perm_url = format!(
        "{base_url}/channels/{channel_id}/permissions/member/{}",
        session.user.id
    );
    let response = state
        .app
        .http_client
        .get(&perm_url)
        .header(
            reqwest::header::AUTHORIZATION,
            format!("Bot {}", state.app.config.discord_token),
        )
        .send()
        .await
        .map_err(ApiError::upstream)?;

    if response.status() == StatusCode::FORBIDDEN || response.status() == StatusCode::NOT_FOUND {
        return Err(ApiError::forbidden(
            "Brak dostępu do kanału: wymagane uprawnienie VIEW_CHANNEL",
        ));
    }

    if !response.status().is_success() {
        return Err(ApiError::forbidden(
            "Nie udało się zweryfikować uprawnień kanału w Discord API",
        ));
    }

    #[derive(Deserialize)]
    struct EffectiveChannelPermissions {
        permissions: String,
    }

    let body = response
        .json::<EffectiveChannelPermissions>()
        .await
        .map_err(ApiError::upstream)?;

    let bits = body
        .permissions
        .parse::<u64>()
        .map_err(|e| ApiError::internal(e.to_string()))?;

    let perms = Permissions::from_bits_truncate(bits);
    if !perms.contains(Permissions::VIEW_CHANNEL) && !perms.contains(Permissions::ADMINISTRATOR) {
        return Err(ApiError::forbidden("Kanał wymaga uprawnienia VIEW_CHANNEL"));
    }

    if channel_scope.channel_type == 12
        && !perms.contains(Permissions::ADMINISTRATOR)
        && !perms.contains(Permissions::MANAGE_THREADS)
    {
        let thread_member_url = format!(
            "{base_url}/channels/{channel_id}/thread-members/{}",
            session.user.id
        );
        let tm_resp = state
            .app
            .http_client
            .get(&thread_member_url)
            .header(
                reqwest::header::AUTHORIZATION,
                format!("Bot {}", state.app.config.discord_token),
            )
            .send()
            .await
            .map_err(ApiError::upstream)?;

        if tm_resp.status() == StatusCode::NOT_FOUND || tm_resp.status() == StatusCode::FORBIDDEN {
            return Err(ApiError::forbidden(
                "Brak dostępu do prywatnego wątku: wymagane członkostwo w wątku lub uprawnienie MANAGE_THREADS",
            ));
        }

        if !tm_resp.status().is_success() {
            return Err(ApiError::forbidden(
                "Nie udało się zweryfikować członkostwa w prywatnym wątku w Discord API",
            ));
        }
    }

    Ok(())
}

pub async fn ensure_channel_view_access(
    state: &WebState,
    session: &Session,
    guild_id: &str,
    channel_id: &str,
) -> Result<(), ApiError> {
    ensure_guild_member_access(state, session, guild_id).await?;

    if state.app.config.is_offline_mode() {
        return Ok(());
    }

    crate::storage::validate_snowflake("channel_id", channel_id)
        .map_err(|e| ApiError::bad_request(e.to_string()))?;

    let channel_scope = fetch_cached_channel_scope(state, channel_id).await?;

    if channel_scope.guild_id.as_deref() != Some(guild_id) {
        return Err(ApiError::forbidden("Kanał musi należeć do tej gildii"));
    }

    if channel_scope.channel_type == 2
        || channel_scope.channel_type == 4
        || channel_scope.channel_type == 13
    {
        return Err(ApiError::bad_request(
            "Kanał nie może być kategorią ani kanałem głosowym",
        ));
    }

    if !matches!(channel_scope.channel_type, 0 | 5 | 10 | 11 | 12) {
        return Err(ApiError::bad_request(
            "Kanał nie obsługuje wiadomości tekstowych",
        ));
    }

    check_member_channel_view_perms(state, session, channel_id, &channel_scope).await
}

/// Returns true if the channel type can act as a parent for threads mapped in GitHub DevOps integrations.
///
/// Supported parent channel types in Discord:
/// - `0`: `GuildText`
/// - `5`: `GuildAnnouncement`
/// - `15`: `GuildForum`
/// - `16`: `GuildMedia`
#[must_use]
pub const fn is_supported_thread_parent_type(channel_type: u8) -> bool {
    matches!(channel_type, 0 | 5 | 15 | 16)
}

pub async fn verify_thread_scope(
    state: &WebState,
    session: &Session,
    guild_id: &str,
    parent_channel_id: &str,
    thread_id: &str,
) -> Result<(), ApiError> {
    ensure_guild_member_access(state, session, guild_id).await?;

    if state.app.config.is_offline_mode() {
        return Ok(());
    }

    crate::storage::validate_snowflake("thread_channel_id", parent_channel_id)
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    crate::storage::validate_snowflake("discord_thread_id", thread_id)
        .map_err(|e| ApiError::bad_request(e.to_string()))?;

    let parent_scope = fetch_cached_channel_scope(state, parent_channel_id).await?;
    if parent_scope.guild_id.as_deref() != Some(guild_id) {
        return Err(ApiError::forbidden(
            "Kanał nadrzędny musi należeć do tej gildii",
        ));
    }

    // Parent can be GuildText (0), GuildAnnouncement (5), GuildForum (15), or GuildMedia (16)
    if !is_supported_thread_parent_type(parent_scope.channel_type) {
        return Err(ApiError::bad_request(
            "Kanał nadrzędny musi być kanałem tekstowym, ogłoszeniowym, forum lub media",
        ));
    }

    let thread_scope = fetch_cached_channel_scope(state, thread_id).await?;
    if thread_scope.guild_id.as_deref() != Some(guild_id) {
        return Err(ApiError::forbidden(
            "Wątek musi należeć do tej samej gildii",
        ));
    }

    // Thread must be AnnouncementThread (10), PublicThread (11), or PrivateThread (12)
    if !matches!(thread_scope.channel_type, 10..=12) {
        return Err(ApiError::bad_request(
            "Wskazany identyfikator nie jest wątkiem Discord",
        ));
    }

    if thread_scope.parent_id.as_deref() != Some(parent_channel_id) {
        return Err(ApiError::forbidden(
            "Wątek nie należy do wskazanego kanału nadrzędnego",
        ));
    }

    // User must have VIEW_CHANNEL in parent channel
    check_member_channel_view_perms(state, session, parent_channel_id, &parent_scope).await?;

    // User must also have access to the thread
    check_member_channel_view_perms(state, session, thread_id, &thread_scope).await?;

    Ok(())
}

pub async fn fetch_computed_member_permissions(
    state: &WebState,
    session: &Session,
    guild_id: &str,
) -> Result<Option<u64>, ApiError> {
    if let Some(ref access_token) = session.access_token {
        let response = state
            .app
            .http_client
            .get(DISCORD_GUILDS_URL)
            .bearer_auth(access_token)
            .send()
            .await
            .map_err(ApiError::upstream)?;

        if response.status() == StatusCode::UNAUTHORIZED {
            return Err(ApiError::unauthorized(
                "Discord authorization token expired or was revoked. Please log in again.",
            ));
        }

        let guilds = response
            .error_for_status()
            .map_err(ApiError::upstream)?
            .json::<Vec<DashboardGuild>>()
            .await
            .map_err(ApiError::upstream)?;

        if let Some(guild) = guilds.iter().find(|g| g.id == guild_id) {
            if guild.owner {
                return Ok(Some(ADMINISTRATOR));
            }
            if let Ok(bits) = guild.permissions.parse::<u64>() {
                return Ok(Some(bits));
            }
        }
        return Ok(None);
    }

    // Access token was discarded at rest for security; revalidate using Bot token via Discord API.
    // In Discord API v10, computed member permissions are retrieved via:
    // GET /guilds/{guild_id}/permissions/member/{user_id} -> { "permissions": "<bitfield>" }
    let base_url = &state.app.config.discord_api_base_url;
    let perms_url = format!(
        "{base_url}/guilds/{guild_id}/permissions/member/{}",
        session.user.id
    );
    let response = state
        .app
        .http_client
        .get(&perms_url)
        .header(
            reqwest::header::AUTHORIZATION,
            format!("Bot {}", state.app.config.discord_token),
        )
        .timeout(std::time::Duration::from_secs(5))
        .send()
        .await
        .map_err(ApiError::upstream)?;

    // If 404, fall back to GET /guilds/{guild_id}/members/{user_id} for mocks or environments
    // where permissions/member is unavailable
    let response = if response.status() == StatusCode::NOT_FOUND {
        let member_url = format!("{base_url}/guilds/{guild_id}/members/{}", session.user.id);
        state
            .app
            .http_client
            .get(&member_url)
            .header(
                reqwest::header::AUTHORIZATION,
                format!("Bot {}", state.app.config.discord_token),
            )
            .timeout(std::time::Duration::from_secs(5))
            .send()
            .await
            .map_err(ApiError::upstream)?
    } else {
        response
    };

    if response.status() == StatusCode::NOT_FOUND || response.status() == StatusCode::FORBIDDEN {
        return Ok(None);
    }

    if !response.status().is_success() {
        // FAIL-CLOSED: Discord API error (e.g. 5xx/429); do not fall back to stale session snapshot
        tracing::warn!(
            status = %response.status(),
            guild_id,
            user_id = %session.user.id,
            "Discord API returned non-success when fetching computed member permissions; failing closed"
        );
        return Ok(None);
    }

    let member_json: serde_json::Value = response.json().await.map_err(ApiError::upstream)?;
    if let Some(perms_str) = member_json.get("permissions").and_then(|p| p.as_str())
        && let Ok(perms) = perms_str.parse::<u64>()
    {
        return Ok(Some(perms));
    }

    // Live guild owner check fallback if the member payload does not carry computed permissions:
    // Query GET /guilds/{guild_id} to verify if the user is currently the guild owner.
    let guild_url = format!("{base_url}/guilds/{guild_id}");
    if let Ok(guild_resp) = state
        .app
        .http_client
        .get(&guild_url)
        .header(
            reqwest::header::AUTHORIZATION,
            format!("Bot {}", state.app.config.discord_token),
        )
        .timeout(std::time::Duration::from_secs(5))
        .send()
        .await
        && guild_resp.status().is_success()
        && let Ok(guild_json) = guild_resp.json::<serde_json::Value>().await
        && let Some(owner_id) = guild_json.get("owner_id").and_then(|v| v.as_str())
        && owner_id == session.user.id
    {
        return Ok(Some(ADMINISTRATOR));
    }

    // FAIL-CLOSED: A member response proves membership only. The snapshot's owner flag
    // can be stale after an ownership transfer; never elevate based on it.
    // If live computed permissions are unavailable, fail closed.
    tracing::warn!(
        guild_id,
        user_id = %session.user.id,
        "Discord API member response lacked computed permissions field; failing closed"
    );
    Ok(None)
}

pub async fn revalidate_guild_permission(
    state: &WebState,
    session: &Session,
    guild_id: &str,
) -> Result<bool, ApiError> {
    if state.app.config.is_offline_mode() {
        return Ok(session
            .guilds
            .iter()
            .any(|g| g.id == guild_id && can_manage(g)));
    }

    let perms = fetch_computed_member_permissions(state, session, guild_id).await?;
    Ok(perms.is_some_and(|p| (p & (ADMINISTRATOR | MANAGE_GUILD)) != 0))
}

pub async fn cleanup_stale_records(state: &WebState) -> (usize, usize, usize) {
    let states_removed = state
        .app
        .sessions
        .cleanup_expired_oauth_states()
        .await
        .unwrap_or(0);
    let sessions_removed = state
        .app
        .sessions
        .cleanup_expired_sessions()
        .await
        .unwrap_or(0);
    state.login_rate_limiter.cleanup_old_windows();

    let now = Timestamp::now();
    let before_perms = state.permissions_cache.len();
    let perms_cutoff = SignedDuration::from_secs(GUILD_PERMISSIONS_CACHE_TTL_SECONDS * 2);
    state
        .permissions_cache
        .retain(|_, entry| now - entry.checked_at <= perms_cutoff);
    let perms_removed = before_perms.saturating_sub(state.permissions_cache.len());

    let scope_cutoff = SignedDuration::from_secs(30);
    CHANNEL_SCOPE_CACHE.retain(|_, (_, checked_at)| now - *checked_at <= scope_cutoff);

    (
        states_removed as usize,
        sessions_removed as usize,
        perms_removed,
    )
}

#[cfg(test)]
pub fn cleanup_stale_data(
    oauth_states: &DashMap<String, Timestamp>,
    sessions: &DashMap<String, Session>,
    limiter: &LoginRateLimiter,
    permissions_cache: &DashMap<(String, String), CachedGuildPermission>,
) -> (usize, usize, usize) {
    let now = Timestamp::now();
    let max_state_age = SignedDuration::from_mins(10);

    let before_states = oauth_states.len();
    oauth_states.retain(|_, created_at| now - *created_at <= max_state_age);
    let states_removed = before_states.saturating_sub(oauth_states.len());

    let before_sessions = sessions.len();
    sessions.retain(|_, session| session.expires_at > now);
    let sessions_removed = before_sessions.saturating_sub(sessions.len());

    limiter.cleanup_old_windows();

    let before_perms = permissions_cache.len();
    let perms_cutoff = SignedDuration::from_secs(GUILD_PERMISSIONS_CACHE_TTL_SECONDS * 2);
    permissions_cache.retain(|_, entry| now - entry.checked_at <= perms_cutoff);
    let perms_removed = before_perms.saturating_sub(permissions_cache.len());

    (states_removed, sessions_removed, perms_removed)
}

pub fn resolve_client_ip(
    peer_ip: Option<std::net::IpAddr>,
    headers: &HeaderMap,
    trusted_proxies: &std::collections::HashSet<std::net::IpAddr>,
) -> String {
    let Some(peer) = peer_ip else {
        // Without peer socket information we cannot verify proxy trust.
        // Fail-safe to loopback default without trusting arbitrary headers.
        return "127.0.0.1".to_string();
    };

    if !trusted_proxies.contains(&peer) {
        // Direct untrusted peer: proxy headers are ignored
        return peer.to_string();
    }

    // Peer is a trusted proxy. Inspect X-Forwarded-For starting from the right (closest hop).
    if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
        let mut effective = peer;
        for raw in xff.split(',').rev().take(16) {
            if !trusted_proxies.contains(&effective) {
                break;
            }
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(hop) = trimmed.parse::<std::net::IpAddr>() else {
                // If the immediate hop added by the trusted proxy is unparseable,
                // do not trust the header and fallback to peer IP.
                return peer.to_string();
            };
            effective = hop;
        }

        if effective != peer {
            return effective.to_string();
        }
    }

    // Fallback to X-Real-IP if X-Forwarded-For was absent or only contained trusted proxies
    if let Some(real_ip) = headers
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<std::net::IpAddr>().ok())
    {
        return real_ip.to_string();
    }

    peer.to_string()
}

fn can_manage(guild: &DashboardGuild) -> bool {
    if guild.owner {
        return true;
    }
    guild
        .permissions
        .parse::<u64>()
        .is_ok_and(|bits| bits & (ADMINISTRATOR | MANAGE_GUILD) != 0)
}

#[must_use]
pub fn can_manage_roles(guild: &DashboardGuild) -> bool {
    if guild.owner {
        return true;
    }
    guild
        .permissions
        .parse::<u64>()
        .is_ok_and(|bits| bits & (ADMINISTRATOR | MANAGE_ROLES) != 0)
}

pub async fn ensure_manage_roles_access(
    state: &WebState,
    session: &Session,
    guild_id: &str,
) -> Result<(), ApiError> {
    ensure_guild_member_access(state, session, guild_id).await?;

    if state.app.config.is_offline_mode() {
        let session_has_role_mgmt = session
            .guilds
            .iter()
            .any(|g| g.id == guild_id && can_manage_roles(g));
        return if session_has_role_mgmt {
            Ok(())
        } else {
            Err(ApiError::forbidden(
                "Wymagane uprawnienie Zarządzanie rolami lub Administrator",
            ))
        };
    }

    let perms = fetch_computed_member_permissions(state, session, guild_id)
        .await?
        .ok_or_else(|| {
            ApiError::forbidden("Nie udało się zweryfikować uprawnień użytkownika w Discord API")
        })?;

    if perms & (ADMINISTRATOR | MANAGE_ROLES) == 0 {
        return Err(ApiError::forbidden(
            "Wymagane uprawnienie Zarządzanie rolami lub Administrator w Discord API",
        ));
    }

    Ok(())
}

pub(crate) fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .find_map(|(key, value)| (key == name).then(|| value.to_owned()))
}

fn session_cookie(session_id: &str, max_age: i64, secure: bool) -> String {
    format!(
        "{SESSION_COOKIE}={session_id}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{}",
        if secure { "; Secure" } else { "" }
    )
}

fn expired_session_cookie(secure: bool) -> String {
    format!(
        "{SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{}",
        if secure { "; Secure" } else { "" }
    )
}

fn oauth_state_cookie(state: &str, secure: bool) -> String {
    format!(
        "{OAUTH_STATE_COOKIE}={state}; Path=/auth/discord; HttpOnly; SameSite=Lax; Max-Age=600{}",
        if secure { "; Secure" } else { "" }
    )
}

fn expired_oauth_state_cookie(secure: bool) -> String {
    format!(
        "{OAUTH_STATE_COOKIE}=; Path=/auth/discord; HttpOnly; SameSite=Lax; Max-Age=0{}",
        if secure { "; Secure" } else { "" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn test_config() -> crate::config::Config {
        crate::config::Config {
            discord_token: "dummy-token".to_owned(),
            discord_application_id: 1,
            discord_client_id: "1".to_owned(),
            discord_client_secret: "secret".to_owned(),
            discord_oauth_redirect_url: "http://localhost/callback".to_owned(),
            discord_dev_guild_id: None,
            dashboard_bind: "127.0.0.1:8080".parse().unwrap(),
            dashboard_public_url: "http://localhost:8080".to_owned(),
            database_url: None,
            scripts_dir: std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scripts"),
            session_cookie_secure: false,
            session_ttl_seconds: 604800,
            lua_memory_limit_bytes: 4 * 1024 * 1024,
            lua_instruction_limit: 200_000,
            lua_hook_granularity: 100,
            lua_max_parallel: 32,
            lua_max_per_guild: 8,
            lua_command_timeout_ms: 3000,
            music_allowed_hosts: std::collections::HashSet::new(),
            trusted_proxies: ["127.0.0.1".parse().unwrap(), "::1".parse().unwrap()]
                .into_iter()
                .collect(),
            offline_mode: false,
            discord_api_base_url: "https://discord.com/api/v10".to_string(),
            transcript_encryption_key: None,
            transcript_active_key_id: "v1".to_string(),
            transcript_keyring: None,
            ticket_transcripts_disabled: false,
            integration_credential_key: None,
            integration_credential_active_key_id: "v1".to_string(),
            integration_credential_keyring: None,
            integration_credentials_disabled: false,
            metrics_token: None,
            metrics_allowed_ips: std::collections::HashSet::new(),
        }
    }

    #[test]
    fn test_login_rate_limiter_blocks_excessive_attempts() {
        let limiter = LoginRateLimiter::new();
        let ip = "192.168.1.100";
        for _ in 0..MAX_LOGIN_REQUESTS_PER_MINUTE_PER_IP {
            assert!(limiter.check_and_record(ip).is_ok());
        }
        let blocked = limiter.check_and_record(ip);
        assert!(blocked.is_err());
        assert_eq!(blocked.unwrap_err().status, StatusCode::TOO_MANY_REQUESTS);
    }

    #[test]
    fn test_cleanup_stale_records() {
        let sessions = DashMap::new();
        let oauth_states = DashMap::new();
        let limiter = LoginRateLimiter::new();

        oauth_states.insert("active_state".to_owned(), Timestamp::now());
        oauth_states.insert(
            "stale_state".to_owned(),
            Timestamp::now() - SignedDuration::from_mins(15),
        );

        let user = DashboardUser {
            id: "123".to_owned(),
            username: "tester".to_owned(),
            global_name: None,
            avatar: None,
        };

        sessions.insert(
            "active_session".to_owned(),
            Session {
                user: user.clone(),
                guilds: vec![],
                csrf_token: "csrf1".to_owned(),
                expires_at: Timestamp::now() + SignedDuration::from_hours(1),
                access_token: None,
            },
        );

        sessions.insert(
            "expired_session".to_owned(),
            Session {
                user,
                guilds: vec![],
                csrf_token: "csrf2".to_owned(),
                expires_at: Timestamp::now() - SignedDuration::from_mins(1),
                access_token: None,
            },
        );

        let perms_cache = DashMap::new();
        perms_cache.insert(
            ("123".to_owned(), "guild_stale".to_owned()),
            CachedGuildPermission {
                can_manage: true,
                checked_at: Timestamp::now() - SignedDuration::from_mins(10),
            },
        );

        let (st_cleaned, sess_cleaned, perms_cleaned) =
            cleanup_stale_data(&oauth_states, &sessions, &limiter, &perms_cache);
        assert_eq!(st_cleaned, 1);
        assert_eq!(sess_cleaned, 1);
        assert_eq!(perms_cleaned, 1);
        assert!(oauth_states.contains_key("active_state"));
        assert!(!oauth_states.contains_key("stale_state"));
        assert!(sessions.contains_key("active_session"));
        assert!(!sessions.contains_key("expired_session"));
        assert!(perms_cache.is_empty());
    }

    #[tokio::test]
    async fn test_ensure_guild_access_allows_and_revokes() {
        let app = crate::state::AppState::bootstrap(test_config())
            .await
            .expect("bootstrap");
        let permissions_cache = Arc::new(DashMap::new());
        let state = WebState::new(
            app,
            Arc::new(LoginRateLimiter::new()),
            permissions_cache.clone(),
        );

        let mut session = Session {
            user: DashboardUser {
                id: "user_42".to_owned(),
                username: "admin".to_owned(),
                global_name: None,
                avatar: None,
            },
            guilds: vec![DashboardGuild {
                id: "guild_1".to_owned(),
                name: "Server 1".to_owned(),
                icon: None,
                owner: false,
                permissions: "32".to_owned(), // MANAGE_GUILD
            }],
            csrf_token: "csrf_token".to_owned(),
            expires_at: Timestamp::now() + days(7),
            access_token: Some("mock_oauth_token".to_owned()),
        };

        // 1. Initial check: user has permission -> should succeed and populate cache
        let initial_check = ensure_guild_access(&state, &session, "guild_1").await;
        assert!(initial_check.is_ok());
        assert!(permissions_cache.contains_key(&("user_42".to_owned(), "guild_1".to_owned())));
        let cached = permissions_cache
            .get(&("user_42".to_owned(), "guild_1".to_owned()))
            .unwrap();
        assert!(cached.can_manage);
        drop(cached);

        // 2. Fast cache hit: still permitted
        let cache_hit = ensure_guild_access(&state, &session, "guild_1").await;
        assert!(cache_hit.is_ok());

        // 3. Admin revokes permission in Discord (simulated here by demoting user in guild permissions)
        session.guilds[0].permissions = "0".to_owned();

        // 4. While cache is fresh (< 60s), cache still allows
        let before_expiry = ensure_guild_access(&state, &session, "guild_1").await;
        assert!(before_expiry.is_ok());

        // 5. Expire cache entry (> 60s)
        permissions_cache.insert(
            ("user_42".to_owned(), "guild_1".to_owned()),
            CachedGuildPermission {
                can_manage: true,
                checked_at: Timestamp::now() - SignedDuration::from_secs(65),
            },
        );

        // 6. Next write/sensitive check revalidates and fails closed with 403 Forbidden!
        let after_expiry = ensure_guild_access(&state, &session, "guild_1").await;
        assert!(after_expiry.is_err());
        let err = after_expiry.unwrap_err();
        assert_eq!(err.status, StatusCode::FORBIDDEN);
        assert_eq!(
            err.message,
            "Permissions to manage this server have been revoked."
        );

        // 7. Verify cache now records can_manage = false
        let cached_revoked = permissions_cache
            .get(&("user_42".to_owned(), "guild_1".to_owned()))
            .unwrap();
        assert!(!cached_revoked.can_manage);
    }

    #[test]
    fn test_login_rate_limiter_cross_ip_isolation_and_atomic_budget() {
        let limiter = LoginRateLimiter::new();
        let ip_a = "198.51.100.1";
        let ip_b = "198.51.100.2";

        // Client A spams 60 requests
        for _ in 0..MAX_LOGIN_REQUESTS_PER_MINUTE_PER_IP {
            assert!(
                limiter.check_and_record(ip_a).is_ok(),
                "first 10 requests from client A must pass"
            );
        }

        // Next 50 requests from Client A are rejected by per-IP limit
        for _ in 0..50 {
            let blocked = limiter.check_and_record(ip_a);
            assert!(blocked.is_err(), "excess requests from A must be blocked");
            assert_eq!(blocked.unwrap_err().status, StatusCode::TOO_MANY_REQUESTS);
        }

        // Client B arrives with their first request:
        // Must SUCCEED because Client A's rejected attempts did not consume global budget!
        let client_b_attempt = limiter.check_and_record(ip_b);
        assert!(
            client_b_attempt.is_ok(),
            "independent client B must not be starved by client A's rejections"
        );
    }

    #[test]
    fn test_resolve_client_ip_direct_trusted_proxy_and_spoofed_header() {
        use std::collections::HashSet;
        use std::net::IpAddr;

        let trusted_proxies: HashSet<IpAddr> = [
            "127.0.0.1".parse().unwrap(),
            "10.0.0.1".parse().unwrap(),
            "::1".parse().unwrap(),
        ]
        .into_iter()
        .collect();

        // 1. Untrusted direct peer connecting directly with spoofed X-Forwarded-For
        let mut headers_spoofed = HeaderMap::new();
        headers_spoofed.insert("x-forwarded-for", "8.8.8.8".parse().unwrap());
        headers_spoofed.insert("x-real-ip", "8.8.8.8".parse().unwrap());

        let direct_peer: IpAddr = "198.51.100.50".parse().unwrap();
        let resolved = resolve_client_ip(Some(direct_peer), &headers_spoofed, &trusted_proxies);
        assert_eq!(
            resolved, "198.51.100.50",
            "untrusted peer socket address must be used, spoofed proxy headers ignored"
        );

        // 2. Direct connection without headers
        let headers_empty = HeaderMap::new();
        let direct_clean = resolve_client_ip(Some(direct_peer), &headers_empty, &trusted_proxies);
        assert_eq!(direct_clean, "198.51.100.50");

        // 3. Trusted reverse proxy forwarding real client IP
        let trusted_peer: IpAddr = "127.0.0.1".parse().unwrap();
        let mut headers_valid_proxy = HeaderMap::new();
        headers_valid_proxy.insert(
            "x-forwarded-for",
            "203.0.113.195, 10.0.0.1".parse().unwrap(),
        );

        let proxied = resolve_client_ip(Some(trusted_peer), &headers_valid_proxy, &trusted_proxies);
        assert_eq!(
            proxied, "203.0.113.195",
            "trusted proxy forwarded header must be extracted"
        );

        // 4. Reverse proxy appending client IP to attacker-spoofed X-Forwarded-For (Issue #246)
        let mut headers_spoofed_chain = HeaderMap::new();
        headers_spoofed_chain.insert(
            "x-forwarded-for",
            "198.51.100.99, 203.0.113.45".parse().unwrap(),
        );
        let proxied_spoof =
            resolve_client_ip(Some(trusted_peer), &headers_spoofed_chain, &trusted_proxies);
        assert_eq!(
            proxied_spoof, "203.0.113.45",
            "must extract the rightmost untrusted client IP, ignoring attacker-spoofed leftmost IP"
        );

        // 5. Multi-proxy chain with attacker spoof: [attacker, real_client, trusted_proxy_1] -> trusted_proxy_2 (peer)
        let mut headers_multi_proxy = HeaderMap::new();
        headers_multi_proxy.insert(
            "x-forwarded-for",
            "198.51.100.99, 203.0.113.45, 10.0.0.1".parse().unwrap(),
        );
        let proxied_multi =
            resolve_client_ip(Some(trusted_peer), &headers_multi_proxy, &trusted_proxies);
        assert_eq!(
            proxied_multi, "203.0.113.45",
            "must traverse right-to-left across all trusted proxies to reach the real untrusted client"
        );

        // 6. Malformed rightmost hop from proxy fails safe to peer socket
        let mut headers_malformed = HeaderMap::new();
        headers_malformed.insert("x-forwarded-for", "not_a_valid_ip".parse().unwrap());
        let proxied_malformed =
            resolve_client_ip(Some(trusted_peer), &headers_malformed, &trusted_proxies);
        assert_eq!(
            proxied_malformed, "127.0.0.1",
            "malformed header must fail safe to peer IP"
        );

        // 7. peer_ip is None -> fail-safe default, never trust unverified headers
        let no_peer = resolve_client_ip(None, &headers_spoofed_chain, &trusted_proxies);
        assert_eq!(
            no_peer, "127.0.0.1",
            "when peer_ip is None, must fallback to safe default without trusting headers"
        );

        // 8. X-Real-IP fallback from trusted proxy when XFF is absent
        let mut headers_real_ip = HeaderMap::new();
        headers_real_ip.insert("x-real-ip", "203.0.113.77".parse().unwrap());
        let proxied_real_ip =
            resolve_client_ip(Some(trusted_peer), &headers_real_ip, &trusted_proxies);
        assert_eq!(proxied_real_ip, "203.0.113.77");
    }

    #[test]
    fn test_oauth_state_cookie_formatting() {
        let cookie = oauth_state_cookie("test_state_123", true);
        assert_eq!(
            cookie,
            "rusty_oauth_state=test_state_123; Path=/auth/discord; HttpOnly; SameSite=Lax; Max-Age=600; Secure"
        );

        let cookie_insecure = oauth_state_cookie("test_state_123", false);
        assert_eq!(
            cookie_insecure,
            "rusty_oauth_state=test_state_123; Path=/auth/discord; HttpOnly; SameSite=Lax; Max-Age=600"
        );

        let expired = expired_oauth_state_cookie(true);
        assert_eq!(
            expired,
            "rusty_oauth_state=; Path=/auth/discord; HttpOnly; SameSite=Lax; Max-Age=0; Secure"
        );
    }

    #[tokio::test]
    async fn test_oauth_login_sets_binding_cookie() {
        let app = crate::state::AppState::bootstrap(test_config())
            .await
            .expect("bootstrap");
        let state = WebState::new(
            app,
            Arc::new(LoginRateLimiter::new()),
            Arc::new(DashMap::new()),
        );

        let headers = HeaderMap::new();
        let peer_addr = "127.0.0.1:12345".parse().unwrap();
        let response = login(
            State(state.clone()),
            axum::extract::ConnectInfo(peer_addr),
            headers,
        )
        .await
        .expect("login should succeed");

        assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);
        let loc = response
            .headers()
            .get("location")
            .unwrap()
            .to_str()
            .unwrap();
        let set_cookie = response
            .headers()
            .get(SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(set_cookie.starts_with("rusty_oauth_state="));
        assert!(set_cookie.contains("Path=/auth/discord"));
        assert!(set_cookie.contains("HttpOnly"));
        assert!(set_cookie.contains("SameSite=Lax"));
        assert!(set_cookie.contains("Max-Age=600"));

        let url = Url::parse(loc).unwrap();
        assert!(
            url.query_pairs().find(|(k, _)| k == "prompt").is_none(),
            "login authorize URL must not force prompt=none (#337)"
        );
        let state_param = url
            .query_pairs()
            .find(|(k, _)| k == "state")
            .map(|(_, v)| v.to_string())
            .unwrap();
        assert!(set_cookie.contains(&format!("rusty_oauth_state={state_param}")));
        assert!(
            state
                .app
                .sessions
                .consume_oauth_state(&state_param)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn test_oauth_callback_browser_binding_verification() {
        let app = crate::state::AppState::bootstrap(test_config())
            .await
            .expect("bootstrap");
        let state = WebState::new(
            app,
            Arc::new(LoginRateLimiter::new()),
            Arc::new(DashMap::new()),
        );

        let test_state = "valid-oauth-state-12345";
        state
            .app
            .sessions
            .save_oauth_state(test_state)
            .await
            .expect("save oauth state");

        // 1. Missing cookie -> rejected with 400 Bad Request
        let mut headers = HeaderMap::new();
        let query = OAuthCallback {
            code: Some("dummy_code".to_string()),
            state: test_state.to_string(),
            error: None,
            error_description: None,
        };
        let err = callback(State(state.clone()), headers.clone(), Query(query.clone()))
            .await
            .unwrap_err();
        assert_eq!(err.status, StatusCode::BAD_REQUEST);
        assert_eq!(
            err.message,
            "OAuth login was not initiated in this browser."
        );

        // 2. Mismatched cookie -> rejected with 400 Bad Request
        headers.insert(
            COOKIE,
            HeaderValue::from_static("rusty_oauth_state=wrong-state"),
        );
        let err = callback(State(state.clone()), headers.clone(), Query(query.clone()))
            .await
            .unwrap_err();
        assert_eq!(err.status, StatusCode::BAD_REQUEST);
        assert_eq!(
            err.message,
            "OAuth login was not initiated in this browser."
        );

        // State must NOT have been consumed by either failed call
        assert!(
            state
                .app
                .sessions
                .consume_oauth_state(test_state)
                .await
                .unwrap()
        );

        // 3. Matching cookie but unknown/expired state in store -> rejected with 400 Bad Request
        let mut non_existent_headers = HeaderMap::new();
        non_existent_headers.insert(
            COOKIE,
            HeaderValue::from_static("rusty_oauth_state=unknown-state"),
        );
        let query_unknown = OAuthCallback {
            code: Some("dummy_code".to_string()),
            state: "unknown-state".to_string(),
            error: None,
            error_description: None,
        };
        let err = callback(
            State(state.clone()),
            non_existent_headers,
            Query(query_unknown),
        )
        .await
        .unwrap_err();
        assert_eq!(err.status, StatusCode::BAD_REQUEST);
        assert_eq!(
            err.message,
            "Invalid OAuth2 login state or session expired."
        );
    }

    #[tokio::test]
    async fn test_oauth_callback_handles_denial_error_and_missing_code() {
        let app = crate::state::AppState::bootstrap(test_config())
            .await
            .expect("bootstrap");
        let state = WebState::new(
            app,
            Arc::new(LoginRateLimiter::new()),
            Arc::new(DashMap::new()),
        );

        let test_state = "error-oauth-state-12345";
        state
            .app
            .sessions
            .save_oauth_state(test_state)
            .await
            .expect("save oauth state");

        let mut headers = HeaderMap::new();
        headers.insert(
            COOKIE,
            HeaderValue::from_str(&format!("rusty_oauth_state={test_state}")).unwrap(),
        );

        // 1. Denial callback with error=access_denied
        let denial_query = OAuthCallback {
            state: test_state.to_string(),
            code: None,
            error: Some("access_denied".to_string()),
            error_description: Some("The user denied any required permissions".to_string()),
        };

        let err = callback(State(state.clone()), headers.clone(), Query(denial_query))
            .await
            .unwrap_err();
        assert_eq!(err.status, StatusCode::BAD_REQUEST);
        assert_eq!(
            err.message,
            "Discord authorization was denied or requires new consent. Please log in again."
        );

        // State was consumed atomically
        assert!(
            !state
                .app
                .sessions
                .consume_oauth_state(test_state)
                .await
                .unwrap()
        );

        // 2. Missing authorization code when error is also missing
        let test_state_2 = "missing-code-oauth-state-67890";
        state
            .app
            .sessions
            .save_oauth_state(test_state_2)
            .await
            .expect("save oauth state 2");

        let mut headers_2 = HeaderMap::new();
        headers_2.insert(
            COOKIE,
            HeaderValue::from_str(&format!("rusty_oauth_state={test_state_2}")).unwrap(),
        );

        let missing_code_query = OAuthCallback {
            state: test_state_2.to_string(),
            code: None,
            error: None,
            error_description: None,
        };

        let err_missing = callback(State(state.clone()), headers_2, Query(missing_code_query))
            .await
            .unwrap_err();
        assert_eq!(err_missing.status, StatusCode::BAD_REQUEST);
        assert_eq!(err_missing.message, "Missing Discord authorization code.");
    }

    #[test]
    fn test_is_supported_thread_parent_type_issue_401() {
        // Allowed: GuildText (0), GuildAnnouncement (5), GuildForum (15), GuildMedia (16)
        assert!(is_supported_thread_parent_type(0));
        assert!(is_supported_thread_parent_type(5));
        assert!(is_supported_thread_parent_type(15));
        assert!(is_supported_thread_parent_type(16));

        // Rejected: DM (1), GuildVoice (2), GroupDM (3), GuildCategory (4),
        // Threads (10, 11, 12), Stage (13), Directory (14), unknown types
        assert!(!is_supported_thread_parent_type(1));
        assert!(!is_supported_thread_parent_type(2));
        assert!(!is_supported_thread_parent_type(3));
        assert!(!is_supported_thread_parent_type(4));
        assert!(!is_supported_thread_parent_type(6));
        assert!(!is_supported_thread_parent_type(10));
        assert!(!is_supported_thread_parent_type(11));
        assert!(!is_supported_thread_parent_type(12));
        assert!(!is_supported_thread_parent_type(13));
        assert!(!is_supported_thread_parent_type(14));
        assert!(!is_supported_thread_parent_type(17));
        assert!(!is_supported_thread_parent_type(255));
    }
}
