# Path of Exile migration

The Rust provider reads the public [poe.ninja economy API](https://poe.ninja/docs/api) through fixed HTTPS routes and a public-address resolver. Responses are bounded and redirects are disabled. The cache isolates game, league and category, honors ETags, and distinguishes fresh and stale data. Prices are in Chaos Orbs. For PoE2, the upstream trend can come from an exchange pair with another counter currency.

The installer registers the guild-only `/poe` group. Activate the package through the guild module settings. Choose a default game and optionally configure each economy league and the trade channel. Trade sends a mention-disabled offer through the Rust executor. With the prefix bridge enabled, use `!wts Item name | 2 ex` or `!wts poe2 "Item name" "2 ex"`. [The command matrix](../../docs/LUA_API.md#noctis-migration-coverage) lists the routing and policy resources.

## Discord price watches and profile links

- Enable the economy module for the guild. Use `/poe watchlist` with `list` (the default), `set`, or `remove`. The latter two take a currency name or supported alias and the economy league ID, unless the guild configured a league for the selected game. `set` also takes `above` or `below` and a positive threshold in Chaos Orbs. Both comparisons include equality.
- With the guild prefix bridge enabled, use `!watchlist list poe2`, `!watchlist set poe2 "Divine Orb" above 100 Standard`, or `!watchlist remove poe2 "Divine Orb" Standard`. Omit the game to use the guild default. Quote a name containing spaces.
- Set `watch_dms_enabled` to `true` in the guild's economy module settings to enable private alerts. The market worker uses only fresh samples from the existing approved currency feed. The first matching sample and a later transition back into a match can each produce one DM. The worker checks current membership and rechecks the watch and guild settings before sending. A crossing must still be matched and less than one hour old when claimed. The worker records the attempt before sending. Uncertain delivery stays visible in the list and the same crossing is never replayed. A later crossing can produce another alert.
- Enable the Member Links module separately. Use `/poe links` or `!links list` to see your own profiles. Set a PoE account name with `/poe links operation:set provider:poe_account value:Name#1234` or an HTTPS poe.ninja profile URL with `provider:poe_ninja`. Select `remove` and a provider to unlink a self-reported profile. The slash command keeps the supplied value and reply private. Prefix replies use DMs, while the original command message remains visible in its channel.
- `/links` continues to display the server's official links. Discord command policies can target `poe_economy/poe_watchlist` and `memberlinks/poe_links`, with action keys `poe_watch` and `member_links`. Member Links obtains the subject's guild and user from the Discord event and cannot target another member.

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

`!trend` and `/poe trend` keep the current quote and the provider’s percentage in its original counter currency. With PostgreSQL, the reply includes up to three recent recorded Chaos prices for that exact market, newest first. Each sample has its own timestamp. A market with no recorded samples shows the existing quote. The presentation of historical prices in the original bot still requires its command handler.

PostgreSQL is required for histories, watches, the PoB planner and the reference-backed crafting routes. Migration 0084 adds watch direction, enabled state and evaluation state. Pre-existing rows stay disabled until a member supplies a direction and threshold. The live worker checks the default and explicitly watched active leagues every 15 minutes using the provider's refresh intervals. It stores fresh currency samples for up to 30 days, deduplicates repeated samples, and records the last transition into a matched state. Migration 0109 adds DM attempt state to the same watch row. Offline mode suppresses the worker.

Crafting resolves `{class}` against the string array in `poe2_affixes.item_classes`. Each joined tier needs `group`, `side`, `weight` and an optional `value_range` in its `stats` JSON. Tier IDs are `{affix_key}:{tier}`. Exclusions use the pair of imported mod groups. A request can supply the starting item and steps. The server supplies the tier weights. A missing class returns 404.

## Comparison with Noctis

| Noctis source | Implemented | Remaining |
| --- | --- | --- |
| `poe_economy/commands.lua`, `history.lua`, `ninja.lua` | Both games' current quotes, upstream pair trends, new Chaos histories, active leagues and Discord price, trend and league aliases | Import historical samples, dated league descriptions and countdowns, legacy partial search ranking and trend presentation. |
| `poe_economy/trade.lua` | Guild-only WTS and WTB actions, a configurable default game, pipe aliases and safe mentions | The separate legacy trade cooldown remains open. |
| `poe_economy/watchlist.lua` | Discord and dashboard add, list and remove, above/below checks, guild/game isolation, and opt-in owner DMs with durable attempt state | Legacy channel destinations and permission checks, historical delivery state import, and exact legacy argument and response compatibility. |
| `memberlinks/commands.lua` | Members can privately list, set, replace and remove their own self-reported profiles from Discord and the dashboard | Staff verification workflow, legacy profile import, and exact legacy normalization, uniqueness rules and responses. |
| `poe_planner/init.lua`, PoB web routes | Private and shared guild builds, editing metadata, deletion, version history, forks, persistent quotas and a guild-scoped Discord list | Remaining Discord commands and legacy build notes/metrics, proposals, comments, reactions, share tokens, cloud file manager, combined file quota and browser client integration. |
| PoB OAuth/import web routes and `tools/pob_update.sh` | Encrypted OAuth credential storage and the configured static mount | GGG OAuth authorization, callback, refresh and character import, legacy POESESSID character/passives/items/build import, runtime update job and migration of encrypted credentials. |
| `poe2_craft_core.hpp` and `poe2_craft_analysis.hpp` | Seeded step simulation and one-roll odds on a curated item class | The legacy affix-tier importer and exclusion translation must supply the documented pool. Remaining mechanics include advanced currency and omen behavior, variants of Vaal/quality/fracture and special item classes, recipe validation and optimizer search. |
| Noctis PoE2 craft, meta and admin API | Existing public reference/catalogue and meta summary reads | Meta detail and history, assay, dispensary, quiz, recipe management, mod editing, admin reseed and private upstream build feed. |
| Noctis dashboard views | Documented server API contract | Existing website screens are covered in M-06. End-to-end use with those screens and a test Discord remains to be verified. |

The offline HTTP price test uses separate cached fixtures for PoE1 and PoE2. Run `cargo test --locked --test web poe_` and `cargo test --locked --lib price_watches_record_transitions` with `DATABASE_URL` pointing to an isolated loopback PostgreSQL instance to exercise the synthetic database paths. The tests create and drop their own databases. Run `cargo test --locked --lib discord_watchlist_transitions` and `cargo test --locked --lib discord_memberlinks_self_service` for the synthetic Discord paths. The ignored live economy test makes public upstream reads and is outside the offline suite.

## Imported PoE2 scheduled refreshes

| Imported job | Noctis behavior | Runtime source and status |
| --- | --- | --- |
| `poe2_stats_sync` | Daily GGG trade-site stat IDs, groups and canonical labels. The regex and trade links read this dictionary. | Blocked. GGG's third-party reference and data exports omit the website's trade-stat dictionary. Preserve the imported rows until GGG authorizes an equivalent dictionary with stable trade IDs. |
| `poe2_economy_sync` | Hourly currency exchange for the default indexed league. Publishes league rates, per-currency quotes and prices in the crafting catalogue. | Prepared adapter for the documented public poe.ninja PoE2 league catalogue and current currency exchange overview. Reuses the Rust provider's HTTPS allowlist, response bounds, conditional requests and backoff. The scheduler registration is in M-02's scope. |
| `poe2_meta_sync` | Hourly ranked ascendancy counts and shares from poe.ninja build-index-state. Writes the league snapshot and its history together. | Blocked. The poe.ninja build index is internal. GGG's approved ladder scope returns a capped ladder and would describe a different sample. No approved equivalent feed or aggregation contract is configured. |
| `poe2_builds_sync` | Weekly reconstruction from curated character exports, a versioned GGG tree, base items and PoB gem data. Validates loadable builds and keeps last-good records on failed conversion. | Blocked. The poe.ninja character and build routes are internal. GGG's tree export is authorized, but it does not supply character records. A permitted character/build source with player privacy and a verified asset manifest are needed before activation. |

See the [GGG third-party policies](https://www.pathofexile.com/developer/docs#third-party-policy), [GGG supported API and ladder scope](https://www.pathofexile.com/developer/docs/reference#leagues), [GGG data exports](https://www.pathofexile.com/developer/docs/data) and [poe.ninja API reference](https://poe.ninja/docs/api). The implementation makes no request to undocumented trade, build or character feeds.

### M-02 supervisor integration

The domain adapter lives in `gaming_hub::poe2_recurring`. Keep the import staged. The [central supervisor](../../docs/noctis-recurring.md) checks `source_status(job_kind)` for status and operator activation. The approved economy source is eligible for takeover. The other three kinds stay staged until their sources are approved.

After the supervisor checks that the occurrence is due and one worker owns it, call `prepare_economy().await`. It performs read-only, cached preparation with an 18-second time limit. Do this only in a live, enabled worker. The existing price-history timer may still use the same cache and writes to different tables. It does not publish to the imported PoE2 exchange catalogue.

Call `publish_economy(&mut effect, &prepared).await` in the same PostgreSQL transaction or savepoint as the scheduler effect. Both `Published` and `Unchanged` are successful outcomes. Return `ECONOMY_INTERVAL_SECONDS` to the supervisor and let it advance the deadline with the effect. A fetch or publish error should use the existing retry budget. Roll back the savepoint on failure so valid quotes, rates and crafting prices remain visible. A new process can repeat the pending occurrence. The database watermark and digest survive process restart and prevent stale or duplicate publication.

The adapter requires a complete valid snapshot. It uses the provider league ID and currency IDs, and retains the league display name for the imported catalogue key. The default league's quote set, Divine conversion rates and unambiguous exact-name matches in the crafting price catalogue are published atomically. Other leagues, unmatched crafting records and crafting mechanics are preserved. Failed, empty, stale or partial snapshots preserve the previous data. A later revalidation of identical content can advance the watermark without rewriting quote rows. It can still refresh the crafting catalogue when the default league changes back. An older market observation cannot overwrite newer global crafting prices. Where the source trend uses a different counter currency, the legacy unlabelled change is left empty and the live price route retains the currency label.

The public portal economy route reads the imported and refreshed catalogue. It keeps the existing Chaos `price` field where a conversion is known, exposes Divine and volume as separate fields and preserves the previous canonical price source as a fallback. The general PoB planner and PoE2 simulator remain independent. Imported reconstructed builds still need a PoB compatibility/asset verifier before being exposed as loadable. The simulator still expects the curated tier pool and does not infer a resolved crafting pool from the imported category/pattern rows.

Run `cargo test --locked --lib poe2_recurring` and `cargo test --locked --test web poe_` with an isolated loopback PostgreSQL instance to exercise synthetic provider preparation, concurrent publication, old-data visibility, transaction rollback, retry after reconnect and the portal/PoB/crafting routes.
