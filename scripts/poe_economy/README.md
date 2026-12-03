# PoE economy and trade

The Rust provider reads the public [poe.ninja economy API](https://poe.ninja/docs/api) with fixed HTTPS routes, a public-address resolver, no redirects and bounded responses. The provider caches each market by game, league and category, uses ETags, and distinguishes fresh and stale data. It exposes prices in Chaos Orbs. PoE 2's exchange sparkline follows the exchange pair indicated in the response. Treat it as a different series from the displayed Chaos price when the pair uses another currency.

The installer registers the guild-only `/poe` group. Activate the package through the guild module settings. Choose a default game and optionally configure each economy league and the trade channel. Trade sends a mention-disabled offer through the Rust executor. With the prefix bridge enabled, use `!wts Item name | 2 ex` or `!wts poe2 "Item name" "2 ex"`. [The command matrix](../../docs/LUA_API.md#noctis-migration-coverage) lists the routing and policy resources.

The dashboard serves public league data at GET /api/gaming-hub/leagues/{version} and quotes at GET /api/gaming-hub/prices/{version}. Both routes accept poe1 or poe2. Pass an item such as divine to the prices route to resolve one currency. The optional league selects an active economy league for that game and category=fragments selects fragment prices.


## Migration status

| Noctis path | Port and integration dependency |
| --- | --- |
| League, price and trend | Public dashboard routes for leagues and typed price snapshots. League selection follows the upstream catalog for the chosen game. Trend shows the upstream change and its counter currency. Durable history, dated league descriptions, countdown, and full legacy price search remain open. |
| Trade board | The grouped commands and legacy pipe-delimited aliases use the shared command quota. The separate legacy trade cooldown setting remains open. |
| Watchlist | Direction and threshold comparison covered. M-03's watch model must preserve direction, enabled state, notify-channel or DM delivery and last-successful notification state. Add a worker and durable claim/update semantics before enabling delivery. |
| Member Links | Rust validates and saves self-reported PoE accounts and poe.ninja profiles in the existing identity store. Unlink with an atomic self-reported-provider predicate, safe replacement, command registration, legacy member_links import and privacy export/deletion for linked_accounts remain open. |
| PoE2 crafting and meta | Reference reads against M-03 tables, seeded core simulation, and weighted odds for a single roll. The dashboard needs trusted conversion of imported item-class, weight, range, exclusion and omen data into the simulation pool. Full omen and currency modifiers, optimizer search, assay, dispensary, quiz and admin reseed remain open. Supported public poe.ninja economy routes cannot replace the legacy private build feed. |
| PoB planner | Guild and game scoped PostgreSQL create/list/read/edit/delete, append-only versions, private forks, and owner quotas for saved codes and versions. Discord lists builds visible in the current guild and game. The remaining Discord and web workflows, memory persistence parity, legacy command metadata/notes, proposal and comment threads, target-specific reactions and a combined storage quota remain open. |
| PoB import/runtime | PostgreSQL OAuth credential storage uses CredentialCrypto with guild, user and field as authenticated context. M-06 supplies a POB_STATIC_DIR mount in its separate PR. GGG client configuration, callback and refresh, character export and an artifact update job remain open. M-03 defers legacy OAuth token import. Legacy POESESSID routes are outside the [documented GGG API](https://www.pathofexile.com/developer/docs/reference). |

The migration reuses M-03 migrations 0074 and 0075. It adds no tables. Use an isolated local database named m04_fixture, apply those two migrations, and set M04_TEST_DATABASE_URL to its loopback URL to run the ignored planner and reference test. The ignored live economy test reads public economy data for both games from a temporary loopback HTTP server. The remaining tests use synthetic data.
