# Path of Exile migration

The Rust provider reads the public [poe.ninja economy API](https://poe.ninja/docs/api) through fixed HTTPS routes and a public-address resolver. Responses are bounded and redirects are disabled. The cache isolates game, league and category, honors ETags, and distinguishes fresh and stale data. Prices are in Chaos Orbs. For PoE2, the upstream trend can come from an exchange pair with another counter currency.

The installer registers the guild-only `/poe` group. Activate the package through the guild module settings. Choose a default game and optionally configure each economy league and the trade channel. Trade sends a mention-disabled offer through the Rust executor. With the prefix bridge enabled, use `!wts Item name | 2 ex` or `!wts poe2 "Item name" "2 ex"`. [The command matrix](../../docs/LUA_API.md#noctis-migration-coverage) lists the routing and policy resources.

## Supported requests

The guild routes require a Discord session and current membership. Writes also require the session CSRF token. Guild and user scope come from the route and session. The API accepts game values of `poe1` or `poe2` and returns PoB IDs as strings.

| Request | Behavior |
| --- | --- |
| `GET /api/gaming-hub/leagues/{version}` | Economy leagues for one game |
| `GET /api/gaming-hub/prices/{version}` | Quotes and upstream changes. Optional `league`, `item` and `category=fragments` |
| `GET /api/gaming-hub/history/{game}?league=…&item=…` | Up to 168 hourly or finer Chaos-price samples, newest first |
| `GET /api/guilds/{guild}/poe/links` | The current member's PoE account and poe.ninja profiles, including verification status |
| `PUT /api/guilds/{guild}/poe/links/{provider}` | Create or replace a self-reported profile using `{"value":"..."}`. Providers are `poe_account` and `poe_ninja` |
| `DELETE /api/guilds/{guild}/poe/links/{provider}` | Remove the current member's self-reported profile |
| `GET /api/guilds/{guild}/poe/{game}/watches` | List the member's watches and the latest threshold match |
| `PUT /api/guilds/{guild}/poe/{game}/watches` | Set a watch with `league`, `item`, `direction` (`above` or `below`) and a positive Chaos `threshold` |
| `DELETE /api/guilds/{guild}/poe/{game}/watches?league=…&item=…` | Delete that watch |
| `GET`, `POST /api/guilds/{guild}/poe/{game}/builds` | List visible PoB builds or create one with `title`, `league`, `visibility` and `code` |
| `GET`, `PUT`, `DELETE /api/guilds/{guild}/poe/{game}/builds/{id}` | Read the latest share code or edit `title` and `visibility` or delete the owned build |
| `GET`, `POST /api/guilds/{guild}/poe/{game}/builds/{id}/versions` | List versions without their codes or append a new `code` as owner |
| `GET /api/guilds/{guild}/poe/{game}/builds/{id}/versions/{version}` | Read one visible version |
| `POST /api/guilds/{guild}/poe/{game}/builds/{id}/fork` | Create a private copy of a visible build using a new `title` |
| `POST /api/public/poe2/craft/simulate/{class}` | Run seeded crafting steps against the stored pool using `item`, `steps` and `seed` |
| `POST /api/public/poe2/craft/odds/{class}` | Calculate one-roll odds using `item`, target `group`, `minimum_index`, `cost` and an optional `constraint` |

Self-reported profiles can be replaced without an unlink and retain their row identity. Protected identities include verified profiles and links with a synced role. The old identity endpoint directs new PoE writes to MemberLinks and applies the same deletion guard to these providers. The privacy export and erasure cover self-reported PoE links in both stores.

PostgreSQL is required for histories, watches, the PoB planner and the reference-backed crafting routes. Migration 0084 adds watch direction, enabled state and evaluation state. Pre-existing rows stay disabled until a member supplies a direction and threshold. The live worker checks the default and explicitly watched active leagues every 15 minutes using the provider's refresh intervals. It stores fresh currency samples for up to 30 days, deduplicates repeated samples, and records the last transition into a matched state. Offline mode suppresses the worker.

Crafting resolves `{class}` against the string array in `poe2_affixes.item_classes`. Each joined tier needs `group`, `side`, `weight` and an optional `value_range` in its `stats` JSON. Tier IDs are `{affix_key}:{tier}`. Exclusions use the pair of imported mod groups. A request can supply the starting item and steps. The server supplies the tier weights. A missing class returns 404.

## Comparison with Noctis

| Noctis source | Implemented | Remaining |
| --- | --- | --- |
| `poe_economy/commands.lua`, `history.lua`, `ninja.lua` | Both games' current quotes, upstream pair trends, new Chaos histories, active leagues and Discord price, trend and league aliases | Import historical samples, dated league descriptions and countdowns, legacy partial search ranking and trend presentation. |
| `poe_economy/trade.lua` | Guild-only WTS and WTB actions, a configurable default game, pipe aliases and safe mentions | The separate legacy trade cooldown remains open. |
| `poe_economy/watchlist.lua` | Member-scoped add, list and remove, above/below checks, durable matched state and guild/game isolation | Discord command adapter, DM/channel delivery, destination permissions, notification acknowledgement or retry, and migration of legacy watch rows. |
| `memberlinks/commands.lua` | Ordinary members can link, list, replace and remove self-reported profiles via the dashboard API | Discord command adapter, moderator confirmation UI, legacy profile migration and decisions on the legacy normalization and uniqueness rules. |
| `poe_planner/init.lua`, PoB web routes | Private and shared guild builds, editing metadata, deletion, version history, forks, persistent quotas and a guild-scoped Discord list | Remaining Discord commands and legacy build notes/metrics, proposals, comments, reactions, share tokens, cloud file manager, combined file quota and browser client integration. |
| PoB OAuth/import web routes and `tools/pob_update.sh` | Encrypted OAuth credential storage and the configured static mount | GGG OAuth authorization, callback, refresh and character import, legacy POESESSID character/passives/items/build import, runtime update job and migration of encrypted credentials. |
| `poe2_craft_core.hpp` and `poe2_craft_analysis.hpp` | Seeded step simulation and one-roll odds on a curated item class | The legacy affix-tier importer and exclusion translation must supply the documented pool. Remaining mechanics include advanced currency and omen behavior, variants of Vaal/quality/fracture and special item classes, recipe validation and optimizer search. |
| Noctis PoE2 craft, meta and admin API | Existing public reference/catalogue and meta summary reads | Meta detail and history, assay, dispensary, quiz, recipe management, mod editing, admin reseed and private upstream build feed. |
| Noctis dashboard views | Documented server API contract | Existing website screens are covered in M-06. End-to-end use with those screens and a test Discord remains to be verified. |

The offline HTTP price test uses separate cached fixtures for PoE1 and PoE2. Run `cargo test --locked --test web poe_` and `cargo test --locked --lib price_watches_record_transitions` with `DATABASE_URL` pointing to an isolated loopback PostgreSQL instance to exercise the synthetic database paths. The tests create and drop their own databases. The ignored live economy test makes public upstream reads and is outside the offline suite.
