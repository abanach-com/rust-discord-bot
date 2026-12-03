# Noctis community migration (M-05)

The Discord gateway dispatches TempVoice, ProBot logging and imported custom
responses. Three independent periodic loops handle voice XP, Daily Blessing and
cleanup. Steam counters and Steam news have their own bounded polling loops.
The Rust host owns every Discord, database and HTTP operation.

## Configuration and rollout

Set `NOCTIS_COMMUNITY_ENABLED=true` on a rehearsal instance after applying
M-03 and its privacy registry. It defaults to off. In rehearsal, set
`DISCORD_DEV_GUILD_ID` to an isolated Discord guild. This also scopes database
archive expiry and text XP mirroring. The memory backend continues to run the
existing modules. Imported PostgreSQL data drives the M-05 hooks.

| Workflow | Settings and storage |
| --- | --- |
| TempVoice | An enabled row in `temp_voice_creators` points to a voice channel and optionally a destination category in the same guild. A stored name and status are restored from `temp_voice_user_profiles`. The room chat has owner-only Save and Info buttons. Known empty rooms expire in ten minutes. Setting `owner_native_admin` explicitly allows the room owner to manage that channel. |
| Logging | `logging_settings.config` uses `enabled` and the five lane keys `member_channel_id`, `voice_channel_id`, `role_channel_id`, `message_channel_id`, and `server_channel_id`. Use strings for channel IDs. Message audit notifications require `log_message_events`. |
| Message archive | Enable `archive_enabled` and set `archive_channel_ids` to an array of channel-ID strings. Individual messages have a 14-day lifetime, with up to 4,000 content characters and ten attachment metadata entries. |
| XP | Set `voice_xp_per_minute` on the guild's Progression module. This also accepts a legacy `levels` settings row. The worker awards XP using authoritative cached voice sessions and excludes AFK and bot users. Existing text XP and voice ticks update daily UTC snapshots in M-03. |
| Daily Blessing | Enable a `daily_blessing_config` row for a guild with a valid text channel and timezone, typically `21:37` in `Europe/Warsaw`. The worker prioritizes live or recently active members, then uses delivery history to spread recipients and rotate enabled messages. The daily claim survives restart and clock changes. |
| Custom responses | Import a `custom_commands` row per trigger. Use a lowercase name, `definition.enabled=true`, `definition.match_mode` of `exact` or `contains`, and a `definition.response` string. Reserved command dispatch remains with the existing router. |
| Steam counts | `arpg_steam_discord_monitors` joins `arpg_games` for the Steam AppID. The host updates the voice counter and edits an existing panel. The panel can target `settings.panel_channel_id` and otherwise uses the voice chat. |
| Steam news | `arpg_network_sources.source_key='steam_news'`, a Steam AppID, and enabled `arpg_network_monitors.settings.game_key` identify the feed and destinations. Convert existing source cursors to UTC timestamps and preserve the original SHA-256 item keys. A fresh source establishes a baseline without posting history. |

Archive content is stored in PostgreSQL under the M-03 privacy registry.
Attachment binary storage remains an open gap. Public logging emits object IDs
and changed field names with mentions disabled. Discord destinations are
checked for guild ownership. Steam requests have fixed HTTPS hosts, a response
size limit, timeouts and redirects disabled. The daily post and news delivery
claim before sending. A crash or uncertain Discord response after the claim
can omit an announcement.

## Source-based parity

Reviewed the Noctis Lua and C++ source paths below in the local source tree. No
runtime settings or data snapshots are embedded here.

| Noctis source | Implemented and remaining |
| --- | --- |
| `data/scripts/tempvoice/{init,state,ui,actions,permissions,cleanup}.lua` | Creator join, destination category, profile restoration, owner room management and cleanup are wired. Waiting-room admission, the full button and modal suite, per-creator profiles, staff scopes, overrides, and ACL reconciliation still need implementation or schema mapping. |
| `data/scripts/logging/probot.lua` | Five destinations, bounded message and attachment metadata archival, and member/role/guild/channel snapshot fields are covered. Legacy audit-log attribution, all event types and field mapping, startup rehydration, binary media retention, and bulk backfill remain. |
| `data/scripts/levels/levels.lua`, `data/scripts/economy/economy.lua`, `data/scripts/community/reputation.lua`, scheduler cases `voice_xp_tick` and `voice_affinity_tick` | Voice ticks and pair seconds, the existing RustyBot text XP flow and cumulative snapshots work with M-03. Live RustyBot ranks still use its existing curve while imported detail snapshots use the legacy cubic curve. M-03 currently models `xp_events` as award records and omits the legacy time-window multiplier configuration and `level_rewards.remove_previous`. Full tier replacement, voice reward grants, bank withdrawals/deposits, `rob`, `coinflip`, and reputation history require follow-up. |
| `src/services/daily_blessing_selection.hpp`, scheduler case `daily_blessing`, `data/scripts/community/card.lua` | Scheduled posts use cache visibility and recent XP activity to approximate candidate activity. The original source uses last-seen timestamps and recipient counts. Historical message-cycle and recipient counters require ETL. The interactive player-card renderer and prefix alias are provided by M-02. |
| `data/scripts/modmail/modmail.lua`, `data/scripts/custom_commands/custom_commands.lua`, `data/scripts/community/carry.lua`, `data/scripts/welcome/welcome.lua`, `data/scripts/noctis/community_hub.lua` | M-02 provides the Modmail relay. This change responds to imported exact and contains triggers. Import and administration of definitions, usage counters, Carry/LFG claims, game-specific welcome prompts and hub commands remain. |
| `src/services/{arpg_timeline_core,steam_player_monitor_core,game_network_monitor_core}.hpp` | Count renaming, editing an existing panel, count samples and Steam-news deduplication are wired. Timeline views and calendar export, chart rendering, panel creation, rollups, Reddit and YouTube sources, relevance filters, and per-destination delivery retries remain. |

M-03's current ETL includes the `member_xp` and `member_xp_snapshots` paths.
Creators, profiles, logging configuration/snapshots, Blessing data and monitor
settings/watermarks still require private rehearsal imports. M-02 and M-03
must be integrated before a Discord rehearsal.

## Verification

Run the standard workspace checks. Unit tests cover the Steam counter response,
source URL and timestamp validation, legacy item hashes, event lane selection,
snapshot comparisons, the local Blessing schedule, TempVoice profile naming and
permissions, voice affinity ordering, and custom trigger priority.

For the ignored database tests use an empty PostgreSQL database named
`m05_community_fixture` on loopback. Apply base migrations 0001 and 0002 and
M-03 migrations 0070, 0071, 0072, 0073, 0076 and 0078 to that fixture. Point the
test environment variable `M05_TEST_DATABASE_URL` at the fixture and run
`cargo test --locked --all-features --lib database_ -- --ignored`. The fixture
must be reset between runs. The tests cover the same SQL used by runtime
workers and do not call Discord. A two-bot rehearsal still needs to check live
Discord permissions, the voice gateway, control panels and delivery.

## Follow-up after #428

The existing integration and import PRs stay separate. Runtime migration 0090
can run on either branch before M-03 and introduces a local sequence plus
guild-scoped configuration and monitor state. The community runtime remains
opt-in, and user records continue to use tables and privacy rules owned by M-03.
The sequence allocates negative IDs for new entries whose original Noctis IDs
were positive. Never rerun source imports over live writable state.

| Workflow | Attempted parity and remaining differences |
| --- | --- |
| TempVoice ACL and waiting | Room controls restore public, locked and hidden access, add or clear trusted and blocked members, toggle a waiting channel and approve a waiting member. User overrides beat role overrides, role denial wins among matching roles, and the default manager/moderator checks mirror `data/scripts/tempvoice/permissions.lua`. A moderator can block or clear a block by default. A support role carries no rights. Configured overwrites for the room are reconciled on the verified Discord channel and retried with backoff. Postgres 0080 creator delay and saved creator associations remain usable. Ownership transfer, full modal suite, per-creator status editing and migration of old policies still need work. |
| XP and tiers | Enabled overlapping text and voice windows apply the highest percent, following `039_xp_events.sql` and the Noctis scheduler. The target uses `noctis_xp_boost_windows` because `xp_events` already contains personal award records. Imported `level_rewards.remove_previous` removes lower configured roles only after permitted grants, with role hierarchy and permission checks. Enable `noctis_xp_curve` in Progression to display and award cubic levels. Other Progression guilds keep the default curve. Admin XP adjustments and all voice-affinity scheduling handoffs still need consolidation. |
| Wallet, bank and reputation | `/bank deposit` and `/bank withdraw` move a specific amount or the entire available balance and atomically append the ledger. `/balance` reports the caller's bank. `/rep` uses the Noctis per-giver/per-recipient cooldown and records the reason when the 0080 schema is installed. `/rephistory` shows the caller's received entries. Use `/leaderboard reputation` for the ranking. The legacy prefix aliases, economy summary, combined leaderboard, robbery and coinflip remain open. |
| Existing Modmail cases | Set `compatibility_enabled` on currently approved `modmail_settings.config` with a verified staff parent. Plain DMs resume a uniquely matching open case. Explicit `!modmail <guild> <thread> <message>` selects an open case belonging to the caller. Staff replies and close run in the current private thread with Manage Threads on the parent. Invalid or public imported channels require remapping. The M-02 path still owns opening new cases, and the imported bridge still needs the legacy case ETL and retention handoff. |
| Monitor import | A Steam news checkpoint now belongs to the monitor and source, with SHA-256 deduplication scoped to a monitor. An uninitialized pair always establishes a silent baseline. The importer may carry explicit `initialized_at` and `watermark_at` with the original keys into 0090. Existing Steam panels are edited only if owned by the active bot. `replace_imported_panel=true` permits replacing an unavailable or foreign-authored panel in the verified destination. Network retries after ambiguous Discord delivery still favor preventing reposts. Timeline, chart/rollups and other providers remain open. |

TempVoice reads the optional waiting-channel string `waiting_room_channel_id`
from the guild module or creator config. It accepts a typed `permission_state`
when present and writes the same enum under the existing permissions JSON.
Staff-role scope can come from the imported column or the guild setting
`staff_role_scopes` keyed by textual role ID. The remaining M-03 mapping work
includes those ACLs and policies, XP windows, Modmail tables and per-monitor
Steam news state. Apply the mapping and test imported ID ownership before any
Discord rehearsal. Global Blessing, attachments, complete logging and
remaining community workflows from the original parity list are still open.

For the follow-up database suite, use the loopback fixture instructions above
and apply the complete M-03 migrations through 0080 followed by migration 0090.
The fixture checks lock contention in the bank and reputation paths, the XP
scope and maximum rule, room permissions loaded from imported rows, Modmail
case selection and transcript rows, and news replay across monitor scopes.
