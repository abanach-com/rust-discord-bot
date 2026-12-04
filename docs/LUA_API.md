# Lua module API

This is the entry point for ZuckerBot's Lua API **1**, checked against source snapshot [`10a2ba1`](https://github.com/abanach-com/rust-discord-bot/tree/10a2ba1780a2becd6d7ba2bfc5c4f7a2fecc9882) on 2026-11-04. The [Lua author handbook](lua/README.md) contains the complete reference, and [examples/lua](../examples/lua/README.md) contains three installable example packages. For a Polish introduction, start with [Polski szybki start](lua/quickstart-pl.md).

Lua receives a context and returns action requests. Rust owns authorization, persistent state, Discord delivery and service execution. The [support matrix](lua/support-matrix.md) separates implemented paths from helpers, registrations and future features.

## Complete reference

| Chapter | Scope |
| --- | --- |
| [1. Runtime](lua/runtime.md) | Discovery, loading, fresh VMs, configuration and execution phases |
| [2. Quickstart](lua/quickstart.md) | Complete module, JSON defaults and XML installation |
| [3. Manifests](lua/manifests.md) | Every manifest, command, option and installer field |
| [4. Contexts and events](lua/contexts-events.md) | Callback signatures, nested options and all five dispatched events |
| [5. Actions](lua/actions.md) | All 16 action types, fields, bounds, delivery and permissions |
| [6. Host services](lua/services.md) | State ownership, reserved module identities and service results |
| [7. Progression](lua/progression.md) | Profiles, balances, daily rewards, transfers and staff adjustments |
| [8. Scheduler](lua/scheduler.md) | Durable jobs, policies, time syntax, ownership and retries |
| [9. Tickets](lua/tickets.md) | Opening, policies, participants, transcripts and lifecycle |
| [10. Moderation cases](lua/moderation-cases.md) | Cases, sanctions, notes, evidence and visibility |
| [11. Helpers and translations](lua/helpers-i18n.md) | Complete helper table, argument rules and catalogue loading |
| [12. Security and errors](lua/security-errors.md) | Sandbox, resource budgets, authorization and partial execution |
| [13. Testing](lua/testing.md) | Engine fixtures, configuration validation and diagnostic workflow |
| [14. Recipes](lua/recipes.md) | Complete packages and practical callback fragments |
| [15. Support matrix](lua/support-matrix.md) | Current limitations, known defects and bundled module inventory |

## Module contract

A module file must return a table containing its `manifest` and exported callbacks. Returning only a manifest, or defining a global callback without exporting it, is not this contract.

```lua
return {
    manifest = {
        id = "hello", name = "Hello", version = "1.0.0",
        description = "A minimal module", category = "examples",
        commands = {{ name = "hello", description = "Greet the invoking user" }},
        config_schema = { type = "object", additionalProperties = false },
    },
    on_command = function(command, ctx)
        if command ~= "hello" then return {} end
        return {{
            type = "reply",
            content = "Hello, " .. rustybot.escape_mentions(ctx.user_name) .. ".",
            ephemeral = true,
        }}
    end,
}
```

Install packages through an `install.xml` whose root is `installer` or `install`, or use the documented legacy discovery mode. See [quickstart](lua/quickstart.md) for the complete file layout. The host evaluates source in a fresh VM for each invocation; globals and closures do not persist between calls.

The callbacks are `on_command(command, ctx)` and `on_event(event, ctx)`. Both return a dense, one-based array of action tables; `{}` means no actions. Always use the array wrapper and do not rely on malformed keyed tables producing a particular error.

## Manifest

Required fields are `id`, `name`, `version`, `description` and `category`. Optional fields include `default_enabled`, `commands`, `events`, `config_schema`, `author` and `folder`. The [manifest reference](lua/manifests.md) describes defaults and validation; the XML installer has a separate selection/metadata contract.

Declare an object configuration schema when the callback expects an object. Saved guild configuration replaces package defaults; it is not a deep merge. Loading compiles the schema but does not validate the package's actual `config.json` against it. Validate defaults explicitly; [#128](https://github.com/abanach-com/rust-discord-bot/issues/128) records failures in shipped packages at this snapshot.

## Command definition

Commands declare their name, description, nested options, default member permissions and installation/interaction contexts. Required ordinary options precede optional ones. Discord IDs and permission bitsets are decimal strings; avoid converting IDs through numeric types.

### Consolidated slash commands and legacy aliases

A flat Lua command can set `slash_group` and an optional `slash_subcommand`.
Discord registers the command as `/<slash_group> <slash_subcommand>` and the
leaf defaults to `name`. The host calls `on_command(name, ctx)` with the original
name and flat options. The original module and command name remain the policy
and rate-limit keys. This keeps old rules in effect when a manifest moves a
command into a group.

For example, the TempVoice migration can declare the following entry:

```lua
{
  name = "voiceinterface",
  description = "Open the voice room panel",
  slash_group = "voice",
  slash_subcommand = "panel",
}
```

This entry registers `/voice panel` and continues to accept `!voiceinterface`
when the bridge is enabled. A command without grouping metadata keeps its
existing slash registration. An existing native group keeps its option nesting.
The registry rejects reserved names, duplicate routes, and groups that would
change a command's installation context or age restriction. Each top-level
group or standalone command counts once toward the 95 Lua command limit.
Discord also allows at most 25 options per level.

Use these roots when porting legacy packages. Each package supplies the Lua
handlers and manifest entries for the commands it ports.

| Legacy entry or feature | Slash location |
| --- | --- |
| PoE prices, trends, league, watchlist, trade and links | `/poe price\|trend\|league\|watchlist\|wts\|wtb\|links` |
| `!pob` | `/poe pob` |
| `!tempvoice`, `!voiceinterface` and room controls | `/voice setup\|panel\|name\|limit\|lock\|unlock\|waiting\|trust\|ban\|claim\|transfer` |
| `!lfg` | `/lfg post\|claim\|close\|list` |
| Reputation | `/rep give\|top\|history` for newly ported handlers |
| Daily Blessing cards and settings | `/blessing card\|config\|send\|stats` |
| aRPG timeline and monitors | `/arpg timeline\|players\|streams\|news` |
| `!modmail` | `/modmail setup\|reply\|close` |
| `!cmd` and `!autoresponse` | `/customcmd add\|remove\|list`, `/autoresponse add\|remove\|list` |

### Guild message prefix

Administrators enable message commands with `/policy prefix enabled:true`.
The default is disabled. The setting is scoped to one guild and audited even
when used in a development guild. The gateway needs the Message Content intent
for guild message commands.

The command name, its optional `prefix_aliases`, and the consolidated
`!group subcommand` path resolve to the same Lua handler. Prefix arguments are
positional and follow manifest order. Quote an argument to preserve spaces.
A final free-text option can consume the remaining words. IDs use decimal
strings or the matching Discord mention syntax. An attachment option accepts
an attachment ID from the invoking message.

Both transports enforce guild module enablement, declared permissions, command
policy and per-user and per-guild command quotas. The host checks guild context
and channel access before accepting a message command. Public replies go to the
invoking channel. Private replies and denial messages go by DM to the invoker.
A failed DM has no public fallback.

### Noctis migration coverage

The source inventory covers 143 distinct Lua registrations under
`data/scripts`, using both `bot.command` and `rev:command`, and the ten host
names in `src/bot/noctis_bot.cpp`. Legacy `slashsync` registers `ping`,
`status` and `tasks` as slash entries. Guild-authored trigger names are
database records outside the static inventory.

#### Wired entries and effects

| Legacy Lua input | RustyBot entry and canonical policy resource | Effect and rollout requirements |
| --- | --- | --- |
| `ping` | `!ping`, `/ping` · `core/ping` | The bundled core callback replies on both surfaces. |
| `echo`, `whoami` | `!echo`, `!whoami`, `/legacy echo`, `/legacy whoami` · `noctis_compat/echo`, `noctis_compat/whoami` | The reply disables mentions. The identity reply is private and uses host-supplied Discord IDs. |
| `remindme` | `!remindme <seconds> <message>`, `/remind` · `scheduler/remind` | Both return the scheduler create action. RustyBot enforces its reminder bounds and mention preferences. |
| `deposit`, `withdraw` | `!deposit <amount or all>`, `!withdraw <amount or all>`, `/bank deposit` or `/bank withdraw` · `progression/bank` | Move coins between the caller's wallet and bank in the invoking guild. Both storage backends save the two balances and ledger entry together. |
| `reptop` | `!reptop`, `/leaderboard metric:reputation` · `progression/leaderboard` | Read the current guild's reputation ranking with the default limit of ten. Both use the same ordering and send a private reply. |
| `card` | `!card`, `/blessing card` · `community/card` | With Community enabled, render the caller's player card and attach one PNG in the invoking channel. This compatibility variant takes no arguments. The prefix also needs its guild opt-in. See the [card contract and source gaps](../scripts/community/NOCTIS_M05.md#daily-blessing-player-card). |
| `ticket`, `claim`, `close` | Legacy spelling and `/ticket open`, `/ticket claim`, `/ticket close` · `tickets/ticket` | Use the native ticket configuration, private channel and support guards. Free-form legacy subjects also supply the required description. Close follows the RustyBot archive policy. Merge legacy policy rows deliberately because the existing ticket policy resource covers all its subcommands. |
| `wts`, `wtb` | `!wts <item> \| <price>`, `!wtb <item> \| <price>`, `/poe wts or wtb` · `poe_economy/poe_wts`, `poe_economy/poe_wtb` | Both validate text and dispatch the same mention-disabled action. The configured destination must be usable by the actor and the application in the current guild. Empty destination uses the current channel. Existing explicit-game prefix syntax remains supported. |
| `price`, `trend`, `league` | Legacy spelling with optional leading `poe1` or `poe2`, `/poe price, trend or league` · `poe_economy/poe_price`, `poe_economy/poe_trend`, `poe_economy/poe_league` | The host reads only from the fixed M-04 provider. `default_game` and `league_poe1` or `league_poe2` select the market. An unset league uses the provider catalog. The current snapshot is bounded. The trend labels its counter currency. With PostgreSQL it also shows up to three timestamped Chaos prices recorded for the resolved game, league and currency in the last 30 days. Import of legacy history, dated league descriptions, countdown and item-level search remain open. |
| `watchlist` | `!watchlist`, `/poe watchlist` · `poe_economy/poe_watchlist` | List, set or remove the caller's price thresholds in the chosen game and league. Guild settings control alert delivery. The worker checks current membership before sending a DM and records the attempt. |
| `links` | `!links`, `/poe links` · `memberlinks/poe_links` | View, replace or remove the caller's self-reported profiles in this guild. Verified and role-synced identities are protected. The slash root `/links` continues to show official guild links. |
| `poehelp`, `poeinfo` | Legacy spelling and `/poe help` · `poe_economy/poe_help` | Shows the economy routes available in this package. |
| `pob` | `!pob [list [game]]`, `/poe pob` · `poe_economy/poe_pob` | PostgreSQL returns builds visible to the requesting member in that guild and game. Creation, show metadata, notes and legacy data require the M-04 and M-03 contracts. |
| `voice name`, `voice limit` | Same prefix syntax and `/voice name or limit` · `tempvoice/voice_name`, `tempvoice/voice_limit` | With M-05 enabled and M-03 tables installed, Rust locks the current guild's room record for the owner, verifies the live voice channel and application permission, updates Discord, and persists room settings after Discord confirms. ACL, privacy, deletion, owner overrides, creator management and panel commands require M-05. |
| `modmail` setup, in-thread reply, in-thread close | `/modmail setup, reply or close` and corresponding `!modmail` routes · `modmail/modmail_setup`, `modmail/modmail_reply`, `modmail/modmail_close` | The application owner must also have Discord staff access in the current guild. The host checks the private destination and the case binding. Legacy numeric SQL case IDs and staff-initiated `open` require an M-03/M-05 binding and workflow. Reply and close operate inside the active case. |
| Explicitly addressed Modmail DM | `!modmail <guild> open <message>`, `!modmail <guild> <thread> <message>` · `modmail/modmail_dm` | Rust verifies the sender's DM and guild membership before policy evaluation. The Lua event can only return the requested operation. The host verifies the case owner for each relay. |
| Guild-defined exact trigger | `!<name>` · `custom_commands/<name>` | The opted-in M-05 router reserves bundled routes and binds each lookup to the invoking guild. It evaluates the command and send-action policies before dispatch. Ordinary contains triggers only inspect regular message text. Management, counts and import need M-05/M-03. |

The PoE package is registered by the installer and disabled by default per
guild. Configure it through the guild module settings. Prefix access remains
an opt-in. Translate legacy command policy keys to the canonical resources
above before enabling the bridge for an imported guild. Interactive action
rules use the same verified channel, thread-parent, voice and role context
as command rules. The policy key for market and planner reads is `poe_read`.

The [source-based community notes](../scripts/community/NOCTIS_M05.md#source-based-parity)
identify the bank and reputation operations. The audited notes and
[M-05 task](../tasks/M-05-tempvoice-probot-blessing-arpg.md) support the
`reptop` ranking. Legacy argument spellings, omitted-amount behavior, exact
replies, and the behavior of `tophelpers` and `ranking` still need the legacy
handlers. The compatibility prefix accepts decimal integers from 1 to
1,000,000,000,000 or the explicit, case-insensitive word `all`. A missing
amount is rejected. The existing slash command moves the full available
balance when the amount option is omitted.

Bank moves require the enabled Progression module and
`NOCTIS_COMMUNITY_ENABLED=true` within the configured development guild scope
when one is set. The prefix also requires the guild's opted-in prefix bridge
and normal channel access. PostgreSQL persists both balances and the ledger
across restarts. MemoryStore keeps them for the lifetime of the store.
The authenticated privacy export and erasure include the caller's guild-scoped
bank balance and ledger in either backend. The
[importer mapping](../tools/noctis-migrator/src/datasets.rs) projects legacy
wallet and reputation totals into `member_progress`. Its
[`economy_wallets` mapping](../tools/noctis-migrator/src/datasets/active.rs)
projects bank balances into `economy_bank_balances`. The current import
mapping leaves legacy `economy_transactions` history unresolved. Bank moves
consume those projected balances and preserve existing ledger rows.

The host suppresses a replay of a bank action with the same guild and Discord
event ID in the running process for ten minutes. A fresh message or
interaction is a new request. Discord also rejects a second initial
acknowledgement of the same slash interaction. The in-process replay guard
does not provide persistence across restart or coordination across workers.

#### Source inventory by package

The base registry contains 21 direct name matches. Several implement different
behavior, such as the free `coinflip` game versus Noctis's wallet wager.
The table accounts for all 143 source names. The wired entries above take
precedence when reading the outstanding dependencies below.

| Noctis package | Same-name root in the base registry | Other names in the Noctis source |
| --- | --- | --- |
| admin | — | moduleconfig, whoami |
| ai | ai | resetai |
| community | giveaway, rep, starboard, suggest | builds, card, comhelp, cominfo, guide, lfg, news, poll, pomocni, poradnik, ranking, reminder, rephistory, reptop, tierlist, tierlisty, tophelpers |
| core | ping | echo |
| custom_commands | — | autoresponse, cmd |
| economy | balance, coinflip, daily, economy, pay | baltop, cf, coins, coinstats, deposit, eco, ecohelp, ecoinfo, ecostats, history, richest, rob, steal, transactions, withdraw, work |
| interactions | — | slashsync |
| levels | leaderboard, rank | levelhelp, levelinfo, levelreward, levelsettings, levelstats, xpadd, xpreset, xpstats |
| logging | — | logchannel, modlog |
| memberlinks | links | — |
| moderation | case, kick, warn | automod, ban, casestats, clearwarnings, lock, modhelp, modinfo, modstats, purge, roleadd, roleremove, slowmode, softban, timeout, unban, unlock, untimeout, warnings |
| modmail | — | modmail |
| noctis | apply, games | applications, approve, eventcreate, events, noctis, profile, reject, signup, squadcreate, squadjoin, squads |
| poe_economy | — | league, poehelp, poeinfo, price, trend, watchlist, wtb, wts |
| poe_planner | — | pob |
| policy | — | commandallow, commanddeny, cooldown |
| privacy | — | privacy |
| reaction_roles | — | rradd, rrpanel, rrremove, verifyrole |
| roles | role | — |
| scheduler | — | remindme, runtasks, saylater, tasks |
| social | — | feed, twitchalert, youtubealert |
| tempvoice | — | tempvoice, voice, voiceinterface |
| threads | — | thread |
| tickets | ticket | claim, close, supportstats, tickethelp, ticketinfo, ticketpanel, ticketsetup, ticketstats |
| verification | — | verifypanel |
| webhooks | — | webhook |
| welcome | — | autorole, goodbye, welcome, welcometest |

#### Remaining domain and authorization work

| Packages | Integration still required |
| --- | --- |
| admin, interactions, policy, privacy, scheduler | `moduleconfig` and `slashsync` require an administrative registration and configuration workflow. Legacy command ACLs and cooldown keys need M-03 translation. Privacy actions require the existing authenticated export/deletion workflow and migrated datasets. The source inventory identifies `saylater` and `runtasks` as bot-owner operations and the `tasks` slash entry as staff-gated. Their argument contracts and exact effects still need the legacy handlers. |
| ai, roles, reaction_roles, welcome, social, webhooks, threads | Compare actual handlers and scope. Role assignment and configured channels require guild tenancy and role hierarchy. Privileged configuration, webhooks and cross-service integrations require migrated settings and authorized Rust adapters. The same-name `ai` and `role` commands have distinct input contracts. |
| moderation, logging, tickets, verification | The Rust moderation and ticket actions provide tenant and role checks. Legacy staff role mappings, review of action-specific permission and case semantics, ticket panels, verification, transcript settings and ProBot log lanes need M-03/M-05. Name matches such as `case`, `kick` and `warn` still need a behavior comparison. |
| community, custom_commands, economy, levels, noctis, modmail, tempvoice | M-05 owns LFG/Carry, member and application workflows, bank transactions, wagers, XP/tier data, reputation history, schedules and the unported voice and Modmail branches. The existing `apply`, `games`, `daily`, `pay`, `balance`, `rank`, `leaderboard` and launcher commands need their domain data and behavior checks. Legacy bank wagering remains separate from the free coin flip. |
| memberlinks, poe_economy, poe_planner | The Discord and dashboard paths support self-service profile management and watchlist thresholds. The [profile importer](../tools/noctis-migrator/ACTIVE-HANDOFF.md#memberlinks-replay) restores unverified `poe_account` and `poe_ninja` profiles with matching account IDs and URLs. Remaining work includes verification evidence for protected accounts, other legacy profile formats, watch import, channel delivery permissions, import of legacy price history, full PoB content and crafting. See the [PoE coverage table](../scripts/poe_economy/README.md). |
| M-08 rehearsal | Exercise the wired commands against an isolated Discord guild after module settings, roles and command rules have been imported. The gateway mock covers both trade entries, a command-policy denial and a foreign delivery target. |

#### Host entries

| Noctis host names | Target or gap |
| --- | --- |
| `help` | `!help [page-or-module]` and `/legacy help` list installed guild commands by page or module under `noctis_compat/legacy_help`. The catalog uses the guild settings and manifest permissions. The Rust host still reserves `/help` for help-forum workflows. |
| `scripts` | `!scripts` and `/legacy scripts` show installed modules and effective guild enablement under `noctis_compat/scripts`. |
| `status`, `metrics` | The runtime and metrics endpoints expose service diagnostics under their own access policy. A Discord runtime-status view remains open. |
| `reloadscripts`, `reloadlua` | `!reloadscripts` and `!reloadlua` take no arguments and atomically reload the local Lua registry. Both use the `host.command_router/reloadscripts` command policy and shared quota. The prefix bridge must be enabled in the invoking guild, and the Discord application owner must pass the usual channel access checks. |
| `loadscript`, `unloadscript`, `loadlua`, `unloadlua` | Use an authorized install and configuration workflow with confined paths. Legacy owner-only runtime load aliases remain unavailable. |

Reload reads the configured scripts directory for the running process and
requires live Discord ownership verification, including the owner of a
team-owned application. The registry serves every guild in that process.
Changes to command declarations require a restart so Discord registration
matches the registry. Invalid candidates leave the active scripts in use.
Replies go to the invoker by DM. The invoking guild's audit log records the
request and result without script paths, contents or command arguments.

### Installation and interaction contexts

The default is guild installation and guild interaction. `integration_types` supports `guild` and `user`; `contexts` supports `guild`, `bot_dm` and `private_channel`. Private-channel interaction requires user installation. Deprecated `dm_permission` cannot be combined with `contexts`. See [the full context rules](lua/manifests.md) for registration differences and validation.

## Command context

`ctx` contains `guild_id` (optional), `channel_id`, `user_id`, `user_name`, `member_roles`, `member_permissions`, `locale`, `options` and `config`. [The field reference](lua/contexts-events.md) describes their types and origin.

Subcommands are nested in `options`; there is no host-supplied `options.subcommand` discriminator. For `/economy transfer recipient:... amount:...`, read:

```lua
local transfer = (ctx.options or {}).transfer
if transfer then
    local recipient = transfer.recipient -- ID string from the option declaration
    local amount = transfer.amount
    -- Route this branch and return supported actions from the callback.
end
```

For a group, the shape is `options.<group>.<subcommand>.<option>`. The [complete router](../examples/lua/nested-router/module.lua) demonstrates both shapes. [#126](https://github.com/abanach-com/rust-discord-bot/issues/126) identifies shipped modules using a different, incompatible pattern.

## Event context

`ctx` contains `name`, optional `guild_id`, `channel_id` and `actor_id`, plus `data` and `config`. Event callbacks do not receive the command context's user name, permission bits, locale or option fields. The actual dispatched events are below; a syntactically accepted subscription name does not create a new host event.

### `message_create`

Eligible guild messages provide message/author/content metadata. Bot authors and messages excluded by the handler's filters are not dispatched. See the [complete payload and filters](lua/contexts-events.md#message_create).

### `message_update`

Only eligible updates with usable content and a verified non-bot author (`event.author` or cached `new.author`) reach Lua. Edits with an unconfirmed/missing author are dropped by the gateway handler (fail-closed) to protect against unverified actor execution and false moderation actions; dropped edits increment `message_updates_unknown_author_total`. See [the update payload](lua/contexts-events.md#message_update).

### `message_delete`

Deletion supplies identifiers, not the deleted message body or author. See [the deletion payload](lua/contexts-events.md#message_delete).

### `guild_member_add`

Join events have a guild and actor but no event channel. See [the member-add payload](lua/contexts-events.md#guild_member_add).

### `guild_member_remove`

Leave events likewise have no event channel. See [the member-remove payload](lua/contexts-events.md#guild_member_remove).

## Actions

The top-level types are `reply`, `send_message`, `send_direct_message`, `delete_message`, `timeout_member`, `kick_member`, `ban_member`, `add_role`, `remove_role`, `purge`, `music`, `progression`, `scheduler`, `ticket`, `moderation_case` and `audit`. The [action reference](lua/actions.md) documents every field and bound.

The engine decodes and validates the entire list before execution, with a maximum of 25 actions. Ordinary message content must contain 1–2,000 Unicode scalar values. Validation does not make the subsequent Discord/storage effects one transaction. For commands, the first `reply` is delivered before non-reply actions, even when it occurs later in the list. See [execution and partial effects](lua/security-errors.md#execution-order-and-partial-effects).

### Reply

[`reply`](lua/actions.md#reply) responds to the interaction; additional replies become follow-ups. In event context it becomes a channel message, so `ephemeral` cannot make it private.

### Send message

[`send_message`](lua/actions.md#send-message) targets a channel, subject to scope and destination checks. Review the known permission-resolution limitation in [#110](https://github.com/abanach-com/rust-discord-bot/issues/110).

### Send direct message

[`send_direct_message`](lua/actions.md#send-direct-message) asks Rust to deliver a direct message. Delivery can still fail because of the recipient's Discord settings.

### Delete message

[`delete_message`](lua/actions.md#delete-message) requires the documented channel/message identifiers and permission checks.

### Timeout member

[`timeout_member`](lua/actions.md#timeout-member), like other moderation actions, is subject to actor, application and hierarchy rules.

### Kick member

See [`kick_member`](lua/actions.md#kick-member) for fields and authorization.

### Ban member

See [`ban_member`](lua/actions.md#ban-member) for fields, deletion-window bounds and authorization.

### Add or remove role

See [`add_role` and `remove_role`](lua/actions.md) for role identifiers and hierarchy/managed-role restrictions.

### Purge

See [`purge`](lua/actions.md#purge) for count, age and permission constraints.

### Music

[`music`](lua/actions.md#music) uses a string `operation`. It depends on the host voice/media configuration and context.

### Audit

[`audit`](lua/actions.md#audit) accepts an event name and JSON-compatible map. Keep data small and omit secrets or unnecessary private content; the action validator does not impose a separate data size/depth bound.

### Moderation case

[`moderation_case`](lua/moderation-cases.md) uses a nested `operation` table and enforces case visibility, moderator and action-specific rules. It has no reserved module ID.

### Restricted host services

| Action | Required `manifest.id` | Additional context |
| --- | --- | --- |
| `progression` | `progression` | Guild and actor; staff adjustment also requires interactive authorization |
| `scheduler` | `scheduler` | Interactive command, guild and actor |
| `ticket` | `tickets` | Interactive command, guild, channel and actor |
| `poe` | `poe_economy` | Interactive guild command. The action specifies `game` and an operation. Watch operations list, set or remove the caller’s price thresholds under the `poe_watch` action policy. Market operations accept a configured league and use the fixed Rust provider. The planner uses authenticated guild and actor IDs. |
| `member_links` | `memberlinks` | Read or change self-reported profiles for the authenticated actor in the invoking guild. |
| `noctis_catalog` | `noctis_compat` | Interactive guild command. `operation.op` selects `help` with an optional `selection`, or `scripts`. |

These service actions use nested `operation` tables. Rust renders their results after Lua returns; a callback cannot synchronously query a service result. The [service guide](lua/services.md) explains these boundaries. [#129](https://github.com/abanach-com/rust-discord-bot/issues/129) documents invalid progression operations and module identities in two shipped modules.

### TempVoice

The `temp_voice` action is available to interactive commands in the trusted
`tempvoice` module. `operation` is one of the following tables:

| `op` | Fields |
| --- | --- |
| `create` | `name`, optional `category_id` and `user_limit` |
| `edit` | `channel_id` and at least one of `name` or `user_limit` |
| `edit_owned` | At least one of `name` or `user_limit`. Rust derives the live channel from the actor and requires the tracked room owner. |
| `delete` | `channel_id` |
| `move` | `user_id`, `channel_id` |
| `disconnect` | `user_id` |
| `overwrite` | `channel_id`, `target = { kind = "role" or "member", id = "..." }`, decimal permission strings `allow` and `deny` |

All targets must belong to the invoking guild. The host checks the actor and
bot against the relevant channels and validates the role hierarchy for member
and role operations. Channel changes require Manage Channels, moves require
Move Members, and overwrites require Manage Roles and the affected permissions.
Voice overwrites can target ordinary roles and members below the actor and
bot in the role hierarchy. The voice overwrite mask permits View Channel,
Connect, Speak, Stream, and Use Voice Activity. Existing bits outside that mask are preserved. User limits
are integers from 0 to 99, with 0 meaning unlimited. An owned room edit is
scoped by the persisted guild, channel and owner. This path requires the
actor to have View Channel and Connect, and the bot to have Manage Channels.

### Rich logs

The `logging` module can return `{ type = "log_embed", categories = { "member",
"role" }, embed = { title = "...", description = "...", color = 0x5865F2,
fields = { { name = "...", value = "...", inline = true } } } }`. Available
categories are `member`, `voice`, `role`, `message`, and `server`. The guild's
enabled `logging` configuration maps these names to channel ID strings in
`probot_channels`. The existing `log_channel_id` is the fallback when the map
is absent. Missing routes are skipped and duplicate channels receive one embed.

The host escapes mentions in titles, descriptions and fields and checks embed
limits after escaping. It checks every configured destination's guild and bot
permissions before delivering. Interactive dispatch also requires Manage
Server and actor access to the destination. The audit records the send count
if Discord accepts only part of a fan-out.

### DM Modmail

An enabled `modmail` module declares `staff_channel_id` in its guild settings
and may subscribe to `modmail_dm`. The channel must be a guild text channel
that denies View Channel to everyone by default. Give access and Manage
Threads only to the intended staff. The bot needs access, Create Private
Threads, Manage Threads, Send Messages in Threads, Read Message History and
Embed Links. The host processes only explicitly addressed DMs from guild
members. The `!modmail <guild-id> open <message>` and
`!modmail <guild-id> <thread-id> <message>` forms send the selected module
`ctx.data` containing an `open` or `relay` operation. The module may return that
exact operation as `{ type = "modmail", operation = ctx.data }`. Other outputs
from this DM event are ignored.

The Discord application owner or team owner can configure the server inbox
with `{ type = "modmail", operation = { op = "setup", staff_channel_id = "..." } }`.
The host also requires access to the private staff text channel.

A staff command uses `{ type = "modmail", operation = { op = "reply",
content = "..." } }` or `{ type = "modmail", operation = { op = "close" } }`.
The same owner requirement applies to staff replies and closure. The host derives the case from the invoking private thread. It verifies guild,
configured parent and bot ownership and retrieves the bot-authored binding
message inside that thread. The binding selects the DM recipient for replies
and authorizes the sender for incoming relays. Keep the case thread name and
its first host message intact. Close locks and archives the thread. Case
content stays in Discord and is excluded from host action audits.

### SVG cards

Use `{ type = "render_card", svg = "<svg ...>...</svg>" }` from an interactive
guild command. The host renders directly to PNG in memory and attaches the
image to the invoking channel. The actor and bot need permission to send an
attachment in that channel. Input is limited to 32 KiB and output to 1200 by
1200 pixels. Use simple shapes, paths, groups and inline vector gradients.
Convert lettering to paths. The restricted profile rejects SVG text, scripts,
image references, embedded CSS, filters and external resources. Rendering
uses a bounded worker pool and never invokes an external process.

The policy action keys are `temp_voice`, `log_embed`, `modmail`, `poe_read`, `noctis_catalog`, and
`render_card`. Host action audits record the action and result without
payloads, and Discord mentions are disabled on generated messages.

## Built-in helper API

`rustybot` and `zuckerbot` reference the same table:

| Entry | Meaning |
| --- | --- |
| `api_version` | Integer `1` |
| `escape_mentions(text)` | Inserts U+200B after each `@` |
| `truncate(text, maximum)` | First N Unicode scalar values; no added ellipsis |
| `unix_time()` | Host wall-clock Unix time in seconds |
| `t(key, argument2, argument3)` | Translation lookup, locale selection and interpolation |
| `translate(...)` | Alias of the table's `t` function |

The host also exposes global `t`; there is no global `translate`. See [helpers and translations](lua/helpers-i18n.md) for complete argument rules, locale fallback and catalogue loading. Catalogues load once per process; command descriptions are localized, while command names are not automatically localized by this snapshot.

## Sandbox

Before deserializing a Lua manifest, the host enforces depth 32 from the root,
16,384 visited values and 128 KiB of string data. Keys and each occurrence of
a shared table count toward those limits. A failed reload keeps the previous
registry. A command admitted by the old registry can use only its authorized
module revision. An invocation still queued when that revision is replaced
returns a command-unavailable response.

The host removes `collectgarbage`, `coroutine`, `debug`, `dofile`, `io`, `load`, `loadfile`, `loadstring`, `os`, `package`, `pcall`, `print`, `require`, `warn`, and `xpcall`, and limits VM resources. Standard Lua `print` and `warn` cannot write to host stdout or warning streams; diagnose expected validation errors by returning ephemeral `reply` actions or bounded `audit` actions (`audit` is subject to retention, 64-key / 16 KiB limits, and never include secrets or private user data), or let unexpected runtime failures propagate to Rust as `LuaEngineError::Runtime`. Default budgets are 8 MiB and 500,000 instructions with a hook every 1,000 instructions. These are not an elapsed-time deadline. See [security and errors](lua/security-errors.md) for exact environment settings and failure behavior.

There is no generic filesystem, HTTP, SQL, key-value storage, cross-module call, timer callback or persistent global state. Buttons, modals and autocomplete do not have a complete Lua callback/response path in this snapshot; an existing Rust helper or registration flag does not supply one. See [current support](lua/support-matrix.md#components-modals-and-autocomplete).

## Module development checklist

1. Read the [quickstart](lua/quickstart.md) and choose a unique module ID and command names.
2. Return the module wrapper, export callbacks and declare the commands/events they handle.
3. Validate package defaults and candidate guild configuration against the manifest schema.
4. Route actual nested options, retain IDs as strings and return dense action arrays.
5. Check the action/service permissions and context requirements before choosing an output.
6. Run the relevant [syntax, engine and integration checks](lua/testing.md), recording which layers actually ran.
7. Consult [known snapshot defects](lua/support-matrix.md#known-snapshot-defects-affecting-module-authors) before copying shipped patterns.

Primary implementation sources: [models](../src/lua/model.rs), [engine](../src/lua/engine.rs), [interaction/event handler](../src/discord/handler.rs) and [executor](../src/discord/executor.rs). The handbook describes their contract; it does not assert that the full Rust suite or live Discord integration passed during documentation preparation.
