# Decisions for full Noctis replay

The [source coverage matrix](source-coverage.csv) is the authoritative list
of table dispositions checked by the importer. This inventory used read-only
MariaDB catalog, count and relationship checks. Recheck it after the write
freeze. An active deferred table still blocks `--apply` and `--verify`.

## Recurring schedules

A read-only check found one pending row for each of the ten kinds below.
All were unclaimed, carried no diagnostic text and had zero attempts.
Eight parameter objects were empty. The importer validates the shape,
preserves each exact pending timestamp and retry limits, and stages the
two nonempty parameter sets as typed columns. A separate operator-owned
runtime table starts empty. No schedule executes as an import effect.

| Legacy kind | Sole intended RustyBot producer | Continuation and activation evidence |
| --- | --- | --- |
| `daily_blessing` | M-05 Daily Blessing timer | Warsaw civil time from the configured guild with the prior delivery date. Replace the timer's current guild message query with the global catalog, preserve the recipient totals, and prove no duplicate Discord post after a restart. |
| `voice_xp_tick` | M-05 voice XP timer | Every 60 seconds after execution. Coordinate elapsed-voice XP and observe only live voice sessions. Bind the imported due time and retire the independent interval for the migrated job. |
| `tempvoice_cleanup` | M-05 TempVoice cleanup timer | Use the imported interval, age, batch size and optional guild scope. Legacy defaults are 300 seconds, 600 seconds and 25. The minimum age and interval are 60 seconds and the batch range is 1–100. Verify Discord live occupancy before deletion. |
| `data_retention` | Rust PostgreSQL retention worker | Imported interval, 86,400-second default and 3,600-second floor or backlog delay. Preserve the 1–10,000 row batch limit and policy windows. Map every active target, including effects on media and global records, before activation. |
| `member_xp_snapshot` | Rust PostgreSQL XP snapshot worker | `Storage::run_due_noctis_xp_snapshot` commits UTC-day snapshots and the next run together. Advance by 86,400 seconds from execution. The isolated test races two callers and starts a fresh pool after the commit. Wire the storage worker into supervision before cutover. |
| `voice_affinity_tick` | M-05 voice affinity timer | Every 60 seconds. Read verified live state, excluding AFK and bot users, and apply each pair delta once per scheduled occurrence. |
| `poe2_stats_sync` | M-04 PoE2 trade stats refresher | Refresh the canonical trade stat dictionary every 86,400 seconds. Prove a single owner and use key-based writes. |
| `poe2_economy_sync` | M-04 PoE2 market refresher | Every 3,600 seconds. Use native league and provider currency keys and replace snapshots atomically. |
| `poe2_meta_sync` | M-04 PoE2 meta refresher | Every 3,600 seconds. Commit the league snapshot and history for the same provider observation. |
| `poe2_builds_sync` | M-04 PoE2 public-build refresher | Every 604,800 seconds. Preserve source build keys and checksum-controlled assets. |

The schedule rows are recorded as staged in the coverage matrix. The
first nine non-XP effects and storage/runtime wiring remain activation
blockers. The XP snapshot executor is the only one with a tested
restart-safe claim and effect in this PR. Noctis remains the sole owner
until the operator stops its scheduler and enables the integrated RustyBot
processes. Treat a Discord send with an ambiguous outcome as pending
reconciliation before retrying it.

## Subject scope and publication decisions

| Active sources | Decision or missing contract |
| --- | --- |
| Global users, PoB and Daily Blessing | The storage layer uses the approved global account scope. It retains private/public PoB visibility and stable encrypted share tokens. The authorization boundary is a verified Discord session and no guild membership is required. Add the account-only endpoints and wire the global Daily Blessing catalog into its timer before exposing these paths. |
| `archived_messages`, `archived_attachments`, `message_cache`, `message_backfill_status` | The author-only unscoped subset now preserves Noctis deadlines. Guild archive rows still require media attribution, retention, and a deletion contract for external blobs and embedded reply authors. The backfill progress is guild-wide in MariaDB and channel-scoped in the current target. |
| `audit_logs`, `interaction_logs`, `module_setting_audit`, `cms_audit`, `knowledge_audit`, `temp_voice_events` | Establish which subjects can appear in the deferred payloads and which retention policy governs them. The four logging snapshot mappings preserve only the typed fields consumed by M-05. Bind authorization and erasure before migrating remaining diagnostic content. |
| `arpg_network_monitors`, `arpg_network_sources`, `arpg_network_items` | The importer preserves the original per-monitor hash and seeds #439 history and eligible Steam cursors. Keep migrated monitors disabled until the worker enforces per-monitor source membership, terms, limits and destination authorization. RSS identities that differ from Steam JSON use the no-publication first-poll baseline. Reddit and YouTube are preserved as inactive history and need native consumers. Existing Steam panel IDs still require Discord application ownership verification. |
| `autoroles`, `module_settings`, `module_state`, `social_feeds` | Confirm a fixed mapping to installed modules and currently authorized roles and channels. Applying stale role masks or assuming outbound destinations from text could activate privileged or external actions. |
| `cms_game_pages`, `cms_posts`, `cms_posts_taxonomies`, `cms_site_settings`, `cms_taxonomies`, `discord_cms_templates`, `knowledge_pages`, `knowledge_page_revisions` | Confirm the structured block renderer and revision activation. The M-06 public handlers read a text body and one current status. Noctis stores block collections and separate draft and published pointers. Preserve both before exposing public routes. |
| `community_games` | The catalog is global in Noctis. Approve a destination global catalog or define its guild assignment for role and announcement IDs. |
| `poe2_build`, `poe2_build_asset`, `poe2_meta_history`, `poe2_mod_exclusions`, `poe2_recipes` | The source uses league or group identities absent from the current target projections. Historical shares, exclusion patterns, recipe ownership and asset storage need typed runtime adapters. Imported affix-tier and market-quote reads use independent public reference identities and require consumer wiring. |
| `voice_state_cache` | The source contains ephemeral Discord session identifiers. Decide the cutover disposition and session-retention policy before loading a cache that live voice consumers might treat as active. |

The unresolved source rows remain in the matrix and still block a full import.
The decisions above apply to activation and access to those records. The
operator retains ownership of final synchronization and VPS cutover.
