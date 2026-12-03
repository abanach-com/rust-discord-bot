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
