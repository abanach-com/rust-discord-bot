# Noctis Discord → Rusty Discord Bot Migration Blueprint

> **Security notice:** This document contains architecture, feature mappings, and schema design only. Never record production Discord IDs, VPS hostnames/IPs, database credentials, bot tokens, OAuth secrets, or user PII in this repository.

## 1. Executive Summary

The legacy production bot (**Noctis**, C++20 + Lua + MariaDB + Svelte dashboard) is being migrated end-to-end into **`rusty-discord-bot`** (Rust 1.100.1 + Serenity 0.12 + Songbird 0.6 + Axum 0.8 + SQLx / PostgreSQL 18.6 + sandboxed Lua 5.4 via `mlua`).

### Legacy Source Profile (Audited)
- **Runtime:** C++20 service + 64 Lua scripts + 143 documented Lua command names and 10 additional C++ host command names + embedded HTTP/Svelte dashboard + 4 scheduled systemd jobs (PoB release sync, PoE knowledge sync, DB backup, healthcheck).
- **Database:** 162 MariaDB tables across core Discord state, ProBot-style logging, TempVoice, leveling/XP history, voice affinity, economy, community engagement, PoE 1/2 economy & crafting, Path of Building (PoB) collaborative planner, aRPG timeline & Steam player monitors, Knowledge Wiki, and CMS.
- **Data Directories:** Media archive (~1.2 GiB), PoB web runtime (~787 MiB), vendored Path of Building Lua (~220 MiB), and PoE 1/2 generated datasets (~4.6 MiB).

### Target Architectural Rules (Non-Negotiable)
Per [`AGENTS.md`](../AGENTS.md) and [`SECURITY.md`](SECURITY.md):
1. **Rust owns all trust boundaries:** Discord Gateway/REST, PostgreSQL transactions, Songbird voice, HTTP egress (SSRF-validated), filesystem access, AEAD cryptography, and Lua resource bounds.
2. **Lua stays sandboxed:** No raw SQL, no raw HTTP, no raw filesystem, no bot/webhook tokens in Lua. All legacy `db.exec(...)` / `http.request(...)` / `discord.create_webhook(...)` calls in Noctis Lua MUST be replaced by typed `LuaAction` / validated host services.
3. **Snowflakes as `String`/`TEXT`:** Every `BIGINT UNSIGNED` Discord snowflake in MariaDB converts to `TEXT` in PostgreSQL and `String` across Rust, Lua, and JSON.
4. **Slash command limit (`<= 95` Lua commands):** Discord allows 100 `CHAT_INPUT` commands per scope (5 reserved by Rust host: `/policy`, `/duty`, `/help`, `/emoji`, `/sticker`). Legacy Noctis commands MUST consolidate into slash command groups + subcommands and/or a policy-guarded prefix compatibility layer (`!` opt-in per guild).
5. **Privacy Registry Parity:** Every migrated table storing user identifiers must be registered in `src/privacy/mod.rs` (`PRIVACY_DATASETS`) for GDPR export/erasure.

---

## 2. Feature & Domain Migration Matrix

| Wave | Noctis Domain | Current `rusty-discord-bot` Coverage | Migration Work Required | Target Owner |
| --- | --- | --- | --- | --- |
| **W1** | **Command Router & `!` Prefix Compatibility** | Slash commands (`MAX_LUA_COMMANDS = 95`) + `CommandPolicyEngine` | Consolidate legacy commands into subcommand groups; add optional, policy-checked guild prefix (`!`) bridge routed through the same `LuaAction` + `CommandPolicyEngine` pipeline | Agent 02 |
| **W1** | **Database Schema & MariaDB→PG ETL** | 95 PostgreSQL tables (`0001`–`0069`) | Add forward-only migrations `0070+`; build idempotent Rust/SQL ETL migrator (MariaDB → PostgreSQL, snowflake `BIGINT`→`TEXT`, AEAD re-encryption, data pruning, verification checksums) | Agent 03 |
| **W1** | **Secret Hygiene & CI Enforcement** | `cargo-deny`, AEAD preflight, `Config` debug redaction | Add pre-commit/CI secret scanner (`scripts/check-no-secrets.py`), audit every PR for zero secrets/PII/IDs | Agent 07 |
| **W2** | **ProBot Multi-Channel Logging & Archive** | Basic `scripts/logging` + `audit_events` | Add state snapshot tables (`logging_*_state`), 5-channel ProBot embed routing (member/voice/role/message/server), bounded message cache/archive + attachment retention policy | Agent 02 & 05 |
| **W2** | **TempVoice Suite (Full Parity)** | Basic `dynamic_voice_rooms` + `companion_channel_mappings` | Port creators, waiting rooms, `temp_voice_user_profiles`, interactive button panels, owner native permissions, action policies/overrides, staff roles, ACL reconciliation | Agent 02 & 05 |
| **W2** | **Leveling, Voice XP, Affinity & Wallet/Bank Economy** | `member_progress`, `store_items`, `economy_cooldowns`, `progression_seasons` | Add voice XP (`voice_xp_per_minute`), daily `member_xp_snapshots`, `level_rewards` (`remove_previous`), `xp_events` multipliers, `voice_affinity`, bank balance + safe transfers, `!rep` ledger | Agent 03 & 05 |
| **W2** | **Community Polish Suites** | `polls`, `giveaways`, `starboard`, `tickets`, `quotes`, `birthdays`, `tags`, `afk`, `recruitment` | Port **Daily Blessing** scheduler + SVG→PNG **`!card`** renderer, **Carry/LFG** board (`!lfg`), **Welcome recruitment prompts** (PoE1/PoE2/HS), **DM Modmail**, **Custom Commands** (`exact`/`contains` triggers), **Community Hub** (`!noctis`, `!squads`, `!events`) | Agent 02 & 05 |
| **W3** | **PoE 1/2 Live Economy & Member Links** | `gaming_hub` league isolation + `game_account_links` | Port `poe.ninja` poller (`!price`, `!trend`, `!league`), price history & watchlist alerts (`!watchlist`), trade board (`!wts`/`!wtb`), `member_links` (`/links`) | Agent 04 |
| **W3** | **PoE2 Crafting Engine & Mod/Meta DB** | None | Port 15 `poe2_*` tables (affixes, tiers, mods, exclusions, omens, trade stats, recipes, economy, meta builds/history/leagues) + deterministic Rust crafting/optimizer/quiz/meta endpoints | Agent 04 |
| **W3** | **Path of Building (PoB) Planner & Runtime** | None | Port `pob_builds`, versions, forks, proposals, comments, reactions, quota; AEAD-encrypted PoE OAuth/POESESSID import behind SSRF allowlist; `/pob` static mount + automated PoB release updater | Agent 04 & 06 |
| **W3** | **aRPG Timeline, Steam & Network Monitors** | `gaming_hub_game_statuses`, `steam_lfg_posts`, `feed_subscriptions` | Port `arpg_games`, `arpg_seasons`, `arpg_streams`, `arpg_news`, `arpg_steam_discord_monitors` (live channel name & panel updater), `arpg_steam_player_samples/aggregates`, `arpg_network_monitors/sources/items`, `.ics` + `/api/v1/*` | Agent 05 |
| **W4** | **CMS, Knowledge Wiki, PoEDB & Web Dashboard** | `web/static/` vanilla HTML/CSS/JS | Port Wygnańcy.GG Knowledge Wiki + sync proposals, WordPress-like CMS (`cms_*`), `/poedb` & `/poe2db` static mounts, and full admin/public UI views into `src/web/` + `web/static/` | Agent 06 |
| **W4** | **Media Migration, QA Parity & VPS Cutover** | `Dockerfile`, `compose.yaml` | Migrate media storage safely to large data volume, run dry-run ETL parity tests, verify the 143 Lua command names, 10 host command names and configured guild workflows, and execute atomic VPS cutover + rollback runbook | Agent 08 |

---

## 3. Critical Architectural Refactorings During Migration

### 3.1 Eliminating Legacy Lua Host Bypasses
Noctis C++ exposed `db.exec(raw_sql)`, `http.request(any_url)`, and `discord.create_webhook` directly to Lua. **This is forbidden in `rusty-discord-bot`.**
Every migrated feature MUST follow:
- **Typed Rust Storage Trait Methods** (`src/storage/mod.rs`, `postgres.rs`, `memory.rs`) with parameterized SQLx queries and row-level locking (`SELECT ... FOR UPDATE` / advisory locks).
- **Typed `LuaAction` Variants** (`src/lua/model.rs`, `src/discord/executor.rs`) or **Typed Host Services** (e.g., `poe_economy`, `poe2_craft`, `tempvoice`, `probot_log`, `arpg_monitor`, `daily_blessing`).
- **SSRF-Checked Egress Clients** (`src/integrations/mod.rs`) with explicit host allowlists for `poe.ninja`, `api.pathofexile.com`, `api.steampowered.com`, etc.

### 3.2 Handling `data/pob`, `data/vendor`, and `data/media`
Large static assets (~2.2 GiB total on VPS) MUST NOT be checked into Git:
- Configure explicit runtime paths via environment variables (`POB_STATIC_DIR`, `POEDB_STATIC_DIR`, `MEDIA_ARCHIVE_DIR`, `POE_DATA_DIR`).
- Mount them as read-only or scoped volumes in `compose.yaml` / systemd unit overrides on the host data partition.

### 3.3 Avoiding Command Explosion (Discord 100-Command Limit)
Group migrated Noctis commands into clean slash command namespaces + subcommands while preserving optional `!` prefix aliases:
- `/poe price|trend|league|watchlist|wts|wtb|links|pob`
- `/voice setup|panel|name|limit|lock|unlock|waiting|trust|ban|claim|transfer`
- `/rep give|top|history`
- `/lfg post|claim|close|list`
- `/blessing config|send|stats`
- `/modmail setup|reply|close`
- `/customcmd add|remove|list` and `/autoresponse add|remove|list`
- `/arpg timeline|players|streams|news`

---

## 4. Cutover Readiness Criteria
Migration to `rusty-discord-bot` is ready for live VPS switchover only when:
1. All CI gates pass (`check-latest-rust.sh`, `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test --all-features`, `cargo-deny`, `check-no-secrets.py`).
2. Restore the backup to an isolated instance and run the importer twice against the same source snapshot. Verify per-table counts and checksums after both runs, including documented retention filters and encrypted fields. An import into an empty target alone cannot demonstrate idempotence.
3. Compare each documented Lua and host command with its legacy behavior. Record the input, required permissions and observed reply or state change. Count a prefix alias under its source name and exercise each supported entry point. The three slash registrations in `slashsync` reuse existing names. Reconcile guild-defined triggers separately against the private frozen configuration. The [command inventory and replay tests](../tests/fixtures/noctis/README.md#command-inventory-at-integration-32abafb) identify the paths exercised locally. Verify commands, TempVoice, the five ProBot log channels, XP and level rewards, PoE1/PoE2, Steam live counters, Daily Blessing and dashboard OAuth login on a development guild before cutover.
4. Before switching traffic, stop legacy writes, apply the last data and media changes, and repeat verification against the frozen source. Rehearse rollback and account for writes received by the new service before reopening the old one.
