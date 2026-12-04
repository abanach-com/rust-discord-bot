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
| `src/services/daily_blessing_selection.hpp`, scheduler case `daily_blessing`, `data/scripts/community/card.lua` | Scheduled posts use cache visibility and recent XP activity to approximate candidate activity. The original source uses last-seen timestamps and recipient counts. Historical message-cycle and recipient counters require ETL. RustyBot exposes a self-card through `!card` and `/blessing card`. The legacy argument and visual contract remains open. |
| `data/scripts/modmail/modmail.lua`, `data/scripts/custom_commands/custom_commands.lua`, `data/scripts/community/carry.lua`, `data/scripts/welcome/welcome.lua`, `data/scripts/noctis/community_hub.lua` | M-02 provides the Modmail relay. This change responds to imported exact and contains triggers. Import and administration of definitions, usage counters, Carry/LFG claims, game-specific welcome prompts and hub commands remain. |
| `src/services/{arpg_timeline_core,steam_player_monitor_core,game_network_monitor_core}.hpp` | Count renaming, editing an existing panel, count samples and Steam-news deduplication are wired. Timeline views and calendar export, chart rendering, panel creation, rollups, Reddit and YouTube sources, relevance filters, and per-destination delivery retries remain. |

M-03's current ETL includes the `member_xp` and `member_xp_snapshots` paths.
Creators, profiles, logging configuration/snapshots, Blessing data and monitor
settings/watermarks still require private rehearsal imports. M-02 and M-03
must be integrated before a Discord rehearsal.

## Daily Blessing player card

Enable the Community module on the current server. For `!card`, also enable
that server's message prefix bridge with `/policy prefix enabled:true`.
Both are opt-in. The command uses the `community/card` command policy
and the `render_card` action policy. Type `!card` without arguments in an
eligible server channel, or invoke `/blessing card` there. The caller and bot
need to be able to view the channel, send messages and attach files there.
Prefix invocation also checks the caller's Use Application Commands permission.
Both routes post one `card.png` in the invoking channel.

The card uses a neutral 640 × 224 layout and the caller's Discord display
name, falling back to their username when Discord supplies no display name.
The layout shows up to 22 characters. It renders supported characters in
uppercase, maps Polish diacritics to their Latin base letters and displays
a question mark for unsupported characters. Only the server command context
supplies the name. The card reads no profile or Blessing records and creates
only the usual host action audit. Lua generates bounded SVG paths and the
existing Rust renderer creates the PNG in memory.

The repository command inventory names the Noctis `card` registration.
The W2 blueprint and the M‑02 and M‑05 tasks identify it as an SVG-to-PNG
player card. The tracked references point to `data/scripts/community/card.lua`.
They establish the command's purpose. The Noctis handler and artwork are
needed to determine whether it accepts a target member or theme, the original
language and design, and which profile, avatar or Blessing fields were shown.
The no-argument self-card and its visual design are RustyBot compatibility
choices.

The loopback Discord test dispatches both message and slash events to the
ordinary handler. It captures the actual multipart upload and verifies the
PNG dimensions, artwork and name pixels. It also checks opt-in defaults,
argument rejection, actor and bot attachment permissions, the command policy
and channel isolation on two synthetic servers.

```sh
cargo test --locked --all-features --lib blessing_card_delivers_a_real_png_and_enforces_guild_scope
```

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

## Imported community schedules

The four effects in `src/discord/noctis_recurring.rs` follow the scheduler
cases in `src/services/scheduler_service.cpp` and the recipient ordering in
`src/services/daily_blessing_selection.hpp` from Noctis. The
[source handoff](../../tools/noctis-migrator/ACTIVE-HANDOFF.md#recurring-schedules) defines the
staged timestamps and the operator's cutover responsibilities. PostgreSQL
remains the only scheduler backend for imported work. Configuration and
activation use the [central supervisor and operator commands](../../docs/noctis-recurring.md).

| Job | Supervisor integration and effect |
| --- | --- |
| `voice_xp_tick` | Call `CommunityDiscord::voice_tick(tx, VoiceTick::Xp, guild)` in the claim savepoint. Complete with a 60-second interval from execution. The guild Progression or `levels` module must be enabled and set a positive `voice_xp_per_minute`. Award one current minute, including the active XP boost, and update the rank and UTC snapshot together. |
| `voice_affinity_tick` | Call `CommunityDiscord::voice_tick(tx, VoiceTick::Affinity, guild)` in the claim savepoint. Complete with a 60-second interval from execution. Enable `voice_affinity_enabled` in the guild Progression or `levels` module. Track pairs sharing a channel, independent of the XP rate. |
| `tempvoice_cleanup` | Call `CommunityDiscord::tempvoice_cleanup(tx, now, guild)` while the supervisor owns the occurrence. Advance by its returned interval. The adapter uses the staged guild scope, age and batch limit, with defaults of 300 seconds, 600 seconds and 25 rooms and the legacy floors of 60 seconds. It checks live occupancy, respects a later creator expiry, and reconciles missing voice/companion channels by immutable Discord ID. |
| `daily_blessing` | Call `CommunityDiscord::daily_blessing(pool, guild, due_at, now)` while the supervisor still owns the original occurrence. It uses a separate database connection so its reservation commits before Discord receives a request. Advance to the exact returned civil deadline on `Complete`. Persist a paused state without advancing `due_at` or issuing an automatic retry on `NeedsReconciliation`. |

Supply the live Serenity cache, HTTP client and shard manager from the same
application instance. Wait for healthy shards and snapshots. Keep the
migration runtime opt-in, fence single-development-guild workers, and leave
activation to the cutover operator. Any paused or exhausted runtime row
continues to suppress the old writer in its scope. The native voice loop can
still reconcile tier roles after the supervised XP transaction commits. The
first tick after an outage samples current occupants once. Imported voice
state rows and missed minutes never generate back pay. AFK, bots and members
whose bot status is unknown are excluded from the two accruals. Cleanup counts
all occupants, including bots. Discord has no atomic check-and-delete for an
empty channel. The last gateway check occurs immediately before the REST call.

For imported Blessing, bind the job to its verified destination guild and set
`daily_blessing_config.settings.use_global_catalog` to true. Use its configured
civil time and IANA zone, and preserve the imported `last_post_on` date. The
source uses Warsaw civil time. The adapter accepts additional configured zones
with the same civil-clock semantics. An enabled local guild catalog stays with
its existing timer. No global catalog, guild, channel or new voice setting is
enabled by default. Blessing uses the global recipient counters, cached live
members and voice state, and the guild's imported last-seen or recent XP time.
It rotates eligible catalog entries by last delivery timestamp, so a stable
catalog cycles without clearing historical delivery dates. Its known-member
cohort can be smaller than the legacy roster until Discord fills the cache.

A confirmed Blessing changes the global message and recipient totals and the
civil-date marker in one transaction. A lost Discord response, ambiguous
receipt or process crash leaves a durable reservation. The operator must
locate the message in the stored channel before using the operator command.
The adapter verifies the bot author and unique receipt footer before counting
it. The posting channel requires permission to send and embed links. Keep the
job paused if Discord cannot prove the result. The operator command `confirm-blessing` verifies the original bot and
commits the receipt and deadline together. The adapter preserves
the settled occurrence and its next deadline until another delivery replaces
it, so a further crash between the receipt and scheduler commit cannot send
the same occurrence again. The privacy registry clears the pending recipient
on verified erasure while retaining the delivery reservation itself.

### Isolated recurring-effect verification

Use an empty PostgreSQL database named `m05_recurring_fixture` on `127.0.0.1`.
Set `M05_RECURRING_DATABASE_URL` to that fixture. The tests apply the repository
migrations automatically. Recreate the database before another run.

```sh
cargo test --locked --all-features --lib noctis_recurring -- --include-ignored
```

The fixture checks the SQL effects with two pools, claim rollback and retry,
ignored imported voice state, tenant isolation, cleanup occupancy and lost
DELETE response, global Blessing counts after lost POST, and Warsaw daylight
saving transitions. The fixture uses synthetic Discord responses. Before
activation, verify the integrated supervisor wiring, OAuth application channel
permissions, gateway reconnect and operator receipt reconciliation on an
isolated Discord environment.

## Imported monitor consumers and TempVoice ownership

The regular community timers consume M-03's typed monitor and source rows.
An administrator enables each network monitor and its sources after verifying
the destination channel. Imported monitors start disabled. The native game-wide
Steam news route excludes imported monitors. Each imported Steam source uses its
own AppID. Identical public requests can share a response while each monitor
applies its own ASCII case-insensitive title and author terms, exclude rules and
`strict` or `source_scoped` mode. The monitor's limit is clamped to 1 to 8 sends
across sources in a five-minute window. Channel ownership and the bot's View
Channel, Send Messages and Embed Links permissions are checked before claiming
work.

The first successful response on this runtime records a silent baseline even
when the imported source was already initialized. Later polls queue fresh
items through the monitor's SHA-256 deduplication key and accepted URL and
retain overflow for later polls within their 48-hour lifespan. Imported
`posted`, `delivering` and `pending` rows remain historical. Dispatch selects
new runtime rows only. A publication request is claimed before sending. If
Discord does not confirm the response, its durable `delivering` state prevents
replay. A local `module_kv` cursor records the baseline and latest read per
server, monitor and source. The change needs no new schema migration or importer
registration.

Steam uses the [public Steamworks news API](https://partner.steamgames.com/doc/webapi/ISteamNews).
Reddit and YouTube source rows remain stored and inactive on this consumer.
Reddit needs an approved OAuth data-access and retention contract. YouTube
needs an authorized Data API project and a quota and retention plan for its
imported search queries.

An imported player-count monitor needs `settings.activate_imported = true`.
The counter requires Manage Channels on the verified voice destination. The
panel uses the configured `panel_channel_id`, or the count channel's chat.
Panel access needs View Channel, Read Message History, Send Messages and
Embed Links. Discord permits content updates by the original author.
`settings.replace_imported_panel = true` lets the current bot publish a new
panel and switch the stored pointer after a confirmed response. The prior
message stays in place. A durable reservation prevents a repeat if the new
post has an uncertain outcome. Resolve its delivery and update the pointer
before clearing `panel_replacement_pending`. [Discord message API](https://docs.discord.com/developers/resources/message#edit-message)

TempVoice's own panel exposes **Transfer ownership**. The creator setting
`restore_imported_controls = true` lets the current bot create its own panel
when the current owner joins an imported room. The same room records one
reservation and one confirmed panel message. The operation checks the current
owner again when the selector is submitted. The configured transfer policy
and per-user/per-role overrides apply. The creator or guild setting
`owner_can_transfer = false` disables the owner grant in that policy. An
explicit transfer policy can also deny that grant. The actor and the target must be
present in the same live voice room. Transfers use the recipient's saved
profile for that guild and creator, with the creator's name template as a
fallback. The ownership row, activity entry and ACL retry job commit together.
The worker removes the former owner's native grants, reapplies their ordinary
trusted or blocked access, and updates the voice name, status and any verified
companion text channel. It asks for Manage Channels, Manage Roles and Set Voice
Channel Status before committing the transfer. Disappearing members are rejected
before the write. A Discord failure after commit keeps the repair queued.
A pre-existing foreign TempVoice panel stays in place. If Discord loses the
response to posting the new controls, the room keeps `controls_pending`.
Check that channel before clearing the reservation or recording the message
ID. The panel supports deliberate transfer to another present member. The
ownerless claim command and full modal suite remain open.

### Two-server monitor fixture

Use disposable loopback MariaDB and PostgreSQL instances. Set
`M05_MONITOR_DATABASE_URL` to the PostgreSQL database `m05_monitor_fixture`.
The fixture startup test runs the normal SQLx migrations.

```sh
cargo test --locked --all-features --lib -- --ignored --exact arpg::tests::prepare_m05_monitor_fixture
```

Populate MariaDB with the stock fixtures used by
`tests/noctis_import_round_trip.rs` in their listed order, including empty
catalog stand-ins and the synthetic archive manifest. Resolve the intentional
blocking rows as that test does. Run the standalone importer twice with
`--apply` and once with `--verify` before turning on any fixture monitor.
Then run the isolated consumer checks. Use a fresh target before rerunning.

```sh
cargo test --locked --all-features --lib m05_monitor_ -- --ignored --test-threads=1 --skip prepare_m05_monitor_fixture
```

The fixture feeds synthetic Steam responses through the worker's parser,
watermark, delivery claims and a fake Discord sink. It uses two imported
monitors with distinct filters and channels and verifies that the first read
is silent. The Steam panel test checks replacement races and stored receipts. The
TempVoice test uses a loopback Discord Gateway and REST server. It exercises
a creator join, a member picker and transfer in one guild, refusal for the
same actor in another guild, and a lost panel response followed by a fresh
database connection. A test Discord guild is still required to confirm live
role hierarchy and compatibility with the archived Noctis behavior.
