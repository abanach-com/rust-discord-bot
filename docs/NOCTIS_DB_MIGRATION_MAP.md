# Noctis MariaDB → RustyBot PostgreSQL 18.6 Database Migration Map

> **Security notice:** Schema metadata only. Never commit SQL dumps, credentials, Discord IDs, tokens, or user data to GitHub.

## 1. Type & Semantic Conversion Rules

| MariaDB Type (Noctis) | PostgreSQL 18.6 Type (`rusty-discord-bot`) | Transformation Rule |
| --- | --- | --- |
| `bigint(20) unsigned` (Discord IDs: `guild_id`, `user_id`, `channel_id`, `role_id`, `message_id`, `webhook_id`, `attachment_id`, `interaction_id`, `actor_id`, `target_id`) | `TEXT` | Cast `CAST(col AS CHAR)` (`u64::to_string()`); validate `/^[0-9]{15,22}$/` where non-null |
| `bigint(20) unsigned` (Surrogate/sequence IDs) | `BIGINT` / `BIGSERIAL` or `UUID` | Preserve source integer IDs in dedicated `legacy_id` or `BIGINT` PKs (and sync `setval()`), or deterministic UUIDv5 when mapping into existing UUID-keyed tables (`scheduled_events`, `giveaways`, `tickets`, `moderation_cases`) |
| `tinyint(1)` | `BOOLEAN` | `0 -> false`, `!= 0 -> true` |
| `longtext` / `mediumtext` / `text` with JSON (`*_json`, `payload`, `shares`) | `JSONB` | Parse & validate JSON in ETL before insert; fail or quarantine malformed JSON instead of silent loss |
| `enum(...)` | `TEXT` + `CHECK (...)` | Map to lowercase canonical strings matching `rusty-discord-bot` `CHECK` constraints |
| `timestamp` / `datetime` / `datetime(6)` | `TIMESTAMPTZ` | Treat Noctis MariaDB UTC timestamps as `UTC`; handle `'0000-00-00 00:00:00'` gracefully as `NULL` |
| `binary(32)` (`item_key`) / `mediumblob` | `BYTEA` | Direct binary transfer; for `pob_poe_oauth_tokens` and `webhook_registry.token`, re-encrypt with `rusty-discord-bot` AEAD (`CredentialCrypto` `enc:v1:...`) |
| `double` / `decimal` | `DOUBLE PRECISION` / `NUMERIC` | Enforce `isfinite()` checks for `DOUBLE PRECISION` |

---

## 2. Source inventory and proposed destinations

A read-only check of the source MariaDB catalog on 2026-12-02 found 162 base tables. The groups below describe intended destinations. An implemented import needs matching source columns, a destination consumer, and verification of counts and values on a consistent snapshot. Recheck the catalog and any empty-table decisions after the final write freeze.

For each source table, check the disposition enforced by the [importer's coverage matrix](../tools/noctis-migrator/source-coverage.csv). The [replay handoff](../tools/noctis-migrator/ACTIVE-HANDOFF.md) records the remaining decisions on retention, ownership and activation.

### A. Core Discord Guilds, Users, Settings & Policy
| Noctis Table | Active Rows (Est.) | Target PG Table (`rusty-discord-bot`) | Strategy |
| --- | --- | --- | --- |
| `guilds` | Low | `guilds` (new `0070`) or `guild_module_settings` | Migrate active guild metadata (`guild_id` as `TEXT`, `command_prefix`, `locale`) |
| `users` | ~750 | `noctis_global_users` | Preserve each global Discord account under its original ID. Export and erasure use the verified account identity, including after the user leaves a guild. |
| `guild_members`, `guild_member_roles`, `guild_roles` | ~2.5k | `guild_roster_members`, `guild_roster_roles` (new) | Keep roster cache for dashboard/CMS & level role reconciliation |
| `guild_roster_sync`, `guild_settings` | Low | `guild_roster_sync`, `guild_module_settings` | Normalize settings into `guild_module_settings.config` JSONB |
| `autoroles` | Active | `guild_module_settings` (`welcome.auto_roles` / `autorole_rules`) | Preserve `delay_seconds` and validate `!managed` + `!is_privileged_role_permissions` |
| `module_settings`, `module_state` | Active | `guild_module_settings` | Map legacy package keys to `rusty-discord-bot` module IDs and JSONB config |
| `module_setting_audit` | Low | `audit_events` | Append with `module_id` and JSONB `data` |
| `script_packages`, `script_state` | Low | `guild_module_settings` / `install.xml` | Map enabled/disabled flags per guild |
| `command_cooldowns`, `command_cooldown_rules`, `command_permissions` | Low | `command_policy_rules`, `command_policy_revisions` | Normalize `subject_kind`/`resource_kind`/`effect` to lowercase per `CommandPolicyRule::normalize()` |
| `slash_command_registry`, `interaction_logs` | Low | Native `src/discord/commands.rs` + `audit_events` | Skip stale cache; migrate recent audit summary only if needed |

### B. Logging, Moderation, Gatekeeper, Tickets & Archive
| Noctis Table | Active Rows (Est.) | Target PG Table (`rusty-discord-bot`) | Strategy |
| --- | --- | --- | --- |
| `logging_settings`, `logging_channel_state`, `logging_guild_state`, `logging_member_state`, `logging_role_state` | ~350 | New `logging_settings`, `logging_*_state` (`0071`) | Essential for ProBot-compatible diff embeds without re-baselining from zero |
| `audit_logs`, `audit_log_cursor` | ~32k | `audit_events` + `audit_log_cursor` | Migrate recent 45 days to respect `rusty-discord-bot` retention janitor (`prune_audit_events`), or keep configurable retention |
| `discord_gateway_events` | ~38k (~82 MB) | **DO NOT migrate bulk raw log** (or optional 7-day window) | Raw gateway log bloat; retain only cursor/recent 7 days if diagnostics require |
| `archived_messages`, `archived_attachments` | Part of the ~24k archive and cache rows, with 1.2 GB of media at inventory | `archived_messages`, `noctis_unscoped_archive`, `archived_attachments` | Preserve retention deadlines. Keep messages without a reliable guild in the author-only archive. For retained stored files, match the parent author and verify the bytes and SHA-256 against the frozen manifest. Preserve Discord's declared size separately. |
| `message_cache`, `message_backfill_status` | Included in the archive and cache estimate above | `noctis_guild_message_cache`, `noctis_archive_backfill_runs` | Preserve attributed previews until their original expiry. Keep completed guild backfills separate from active channel cursors. |
| `automod_rules`, `automod_events` | Empty | `guild_module_settings` (`automod`) + `audit_events` | Config parity |
| `moderation_cases` | Empty | `moderation_cases`, `moderation_case_counters` | Direct schema mapping if populated before cutover |
| `modmail_settings`, `modmail_threads`, `modmail_messages` | Empty | New `modmail_*` (`0072`) | Migrate schema + active threads |
| `tickets`, `ticket_panels` | Empty | `tickets`, `ticket_panels`, `ticket_transcripts` | Encrypt any transcripts via `TranscriptCrypto` on import |
| `reaction_roles`, `reaction_role_messages` | Empty | `reaction_role_bindings` | Validate non-privileged roles on import |
| `gatekeeper_events`, `verification_events`, `error_history`, `privacy_erasure_log` | Empty | `audit_events` / `privacy_erasure_log` | Preserve erasure log for compliance |

### C. TempVoice & Voice Affinity
| Noctis Table | Active Rows (Est.) | Target PG Table (`rusty-discord-bot`) | Strategy |
| --- | --- | --- | --- |
| `temp_voice_creators`, `temp_voice_channels`, `temp_voice_user_profiles` | ~47 | New `temp_voice_*` tables (`0072`) | **High priority:** preserves live creator channel & 35 user channel name/status presets |
| `temp_voice_interface_messages`, `temp_voice_permissions`, `temp_voice_staff_roles`, `temp_voice_action_policies`, `temp_voice_action_overrides`, `temp_voice_text_chats`, `temp_voice_events`, `temp_voice_acl_reconciliation` | ~13 | New `temp_voice_*` tables (`0072`) | Full TempVoice state & ACL parity |
| `voice_affinity` | 1,770 pairs at inventory | `voice_affinity` | Preserve elapsed time and the last meeting for each pair in its guild. |
| `voice_state_cache` | Transient sessions | Deferred | Keep the private source copy within its existing retention period. Rebuild live sessions from Discord on reconnect. Time in the backup contributes no voice XP. |

### D. Leveling, Economy, Community & Scheduler
| Noctis Table | Active Rows (Est.) | Target PG Table (`rusty-discord-bot`) | Strategy |
| --- | --- | --- | --- |
| `member_xp`, `leveling_settings`, `level_rewards`, `xp_events` | ~720 | `member_progress` + `member_xp_details` + `level_rewards` + `xp_events` | Preserve exact `text_xp`, `voice_xp`, `level`, `message_count`, `voice_seconds`, and 7 active role reward tiers |
| `member_xp_snapshots` | ~112k (~14 MB) | `member_xp_snapshots` (partitioned or indexed by `(guild_id, snapshot_date, user_id)`) | Batch-import (`COPY` / multi-row `INSERT`) preserving historical XP charts |
| `economy_wallets` | Empty at catalog review | `member_progress`, `economy_bank_balances` | Import the wallet balance and last claim into member progression and the bank balance into the guild's bank record. |
| `economy_transactions` | Empty at catalog review | `economy_ledger` (proposed) | Import remains deferred until the participants, signed deltas and transaction provenance can be reconciled. A populated source blocks apply and verification. |
| `reputation`, `reputation_events` | Empty | `member_progress.reputation` + `reputation_events` | Full parity |
| `daily_blessing_config`, `daily_blessing_messages`, `daily_blessing_recipients` | ~661 | New `daily_blessing_*` tables (`0073`) | **High priority:** migrates 571 curated messages, 89 recipient histories, and 21:37 schedule |
| `lfg_requests`, `lfg_claims` | ~3 | New `carry_lfg_requests`, `carry_lfg_claims` (`0073`) | Migrate active carry/LFG posts |
| `community_games`, `community_member_profiles`, `community_game_members`, `community_applications`, `community_events`, `community_event_signups`, `community_squads`, `community_squad_members`, `community_staff_shifts` | ~9+ | `community_*` (`0073`) or bridge to `scheduled_events`/`recruitment_applications` | Preserve all 9 configured games & community hub records |
| `custom_commands`, `polls`, `poll_options`, `poll_votes`, `giveaways`, `giveaway_entries`, `reminders`, `social_feeds`, `thread_registry`, `welcome_settings`, `welcome_recruitment_messages`, `kv_store`, `managed_roles`, `webhook_registry` | ~75+ | Existing `rusty-discord-bot` tables + `custom_commands` + `welcome_recruitment_messages` | **Encrypt `webhook_registry.token` with `CredentialCrypto`**; preserve the 75 PoE/HS recruitment prompt records |
| `starboard_settings`, `starboard_entries`, `starboard_messages`, `starboard_reactions` | Empty at inventory | Guild module settings and `starboard_entries` for representable state | Recheck all four counts. If populated, reconcile guild settings, source and destination message IDs, reaction identities and scores. The target entry requires a destination message ID. Preserve unpublished entries separately until they have a mapping. |
| `music_queues`, `music_tracks` | Empty at inventory | Songbird manages the runtime queue in memory | Recheck both counts. If either is populated, reconcile queue order, playback settings and track disposition before switching. Validate track sources against the existing music policy before any replay. |
| `scheduled_tasks` | ~101k rows including history | `noctis_recurring_schedules` | Stage supported pending jobs with their original deadlines and retry limits. A pending job of an unknown kind blocks replay. Execution requires an explicit transfer after the Noctis scheduler stops. See the [activation procedure](noctis-recurring.md#cutover-and-operator-commands). |

### E. Path of Exile, PoB, PoE2 Crafting & Member Links
| Noctis Table | Active Rows (Est.) | Target PG Table (`rusty-discord-bot`) | Strategy |
| --- | --- | --- | --- |
| `member_links` | Empty at catalog review | `linked_accounts` | The importer restores unverified PoE profiles in their source guild. Unsupported providers, verification flags or conflicting identities abort the transaction. See the [accepted source formats](../tools/noctis-migrator/ACTIVE-HANDOFF.md#memberlinks-replay). |
| `poe_economy` (`poe_price_history`, `poe_price_watchlist`), `poe_builds`, `poe_build_snapshots` | Schema active | New `poe_*` tables (`0074`) | Keep strict PoE 1 vs PoE 2 namespace separation |
| `pob_builds`, `pob_build_versions`, `pob_proposals`, `pob_comments`, `pob_reactions`, `pob_storage_usage`, `pob_user_files`, `pob_poe_oauth_tokens` | ~20+ | New `pob_*` tables (`0074`) | **Re-encrypt `pob_poe_oauth_tokens` under `CredentialCrypto`**, never log/export raw tokens |
| `poe2_affixes`, `poe2_affix_tiers`, `poe2_build`, `poe2_build_asset`, `poe2_currencies`, `poe2_economy_currency`, `poe2_economy_meta`, `poe2_meta_build`, `poe2_meta_history`, `poe2_meta_league`, `poe2_mods`, `poe2_mod_exclusions`, `poe2_omens`, `poe2_recipes`, `poe2_trade_stats` | ~23,000+ | New `poe2_*` tables (`0075`) | Batch-import all reference crafting/meta/economy tables; validate `DOUBLE PRECISION` finiteness |

### F. aRPG Timeline, Steam & Network Monitors
| Noctis Table | Active Rows (Est.) | Target PG Table (`rusty-discord-bot`) | Strategy |
| --- | --- | --- | --- |
| `arpg_games`, `arpg_seasons`, `arpg_news`, `arpg_streams` | ~170+ | New `arpg_*` tables (`0076`) | Preserve game catalog + 137 seasons |
| `arpg_network_monitors`, `arpg_network_sources`, `arpg_network_items` | ~12,490 | New `arpg_network_*` tables (`0076`) | Preserve watermarks & `item_key BYTEA` so migration does NOT re-spam old news to Discord! |
| `arpg_steam_discord_monitors`, `arpg_steam_league_memory`, `arpg_steam_player_aggregates`, `arpg_steam_player_records`, `arpg_steam_player_samples` | ~45,650 | New `arpg_steam_*` tables (`0076`) | Preserve live Discord monitor configs (`panel_message_id`, `channel_id`) & 45k samples |
| `arpg_api_clients`, `arpg_api_tokens` | Empty | New `arpg_api_*` tables (`0076`) | Only hashed credentials (`secret_hash`, `token_hash`) |

### G. CMS, Knowledge Wiki & Dashboard Sessions
| Noctis Table | Active Rows (Est.) | Target PG Table (`rusty-discord-bot`) | Strategy |
| --- | --- | --- | --- |
| `cms_site_settings`, `cms_game_pages`, `cms_posts`, `cms_post_revisions`, `cms_taxonomies`, `cms_posts_taxonomies`, `cms_menus`, `cms_menu_items`, `cms_media`, `cms_bot_settings`, `cms_audit`, `discord_cms_templates`, `discord_cms_interaction_logs` | ~10+ | New `cms_*` & `discord_cms_*` tables (`0077`) | Preserve site branding, game landing config, posts, and templates |
| `knowledge_pages`, `knowledge_page_revisions`, `knowledge_editors`, `knowledge_audit` | ~10+ | New `knowledge_*` tables (`0077`) | Preserve drafts, published revisions, and editorial ACLs |
| `dashboard_sessions` | Empty | `dashboard_sessions` (existing) | **DO NOT migrate sessions:** force clean Discord OAuth2 re-login after cutover |
| `schema_version` | 79 | `_sqlx_migrations` (SQLx native) | Record migration baseline/ETL completion in a dedicated `noctis_etl_runs` audit table |

---

## 3. ETL Safety & Verification Contract

1. Prepare an isolated PostgreSQL target with the application migrations from the same revision as the importer. The [round-trip test](../tests/noctis_import_round_trip.rs) initializes the target with the application's migration runner.
2. Supply `SOURCE_MYSQL_URL`, `TARGET_DATABASE_URL` and `INTEGRATION_CREDENTIAL_KEY` privately. For retained stored attachments, also supply the frozen media root and manifest described in the [importer instructions](../tools/noctis-migrator/README.md#frozen-media-input).
3. Use `--dry-run` to inspect source coverage and validate supported rows against the target schema. It can report deferred data and finish successfully. If it stops before the archive stage, file verification by the importer is still outstanding.
4. Both `--apply` and `--verify` reject populated deferred datasets or an unverified source catalog. On a covered fixture, `--apply` reads batches of up to 1,000 rows and commits one PostgreSQL transaction after comparing row counts and SHA-256 checksums. Repeating the import against the same snapshot should report zero changed dataset rows. Then run the read-only `--verify` comparison.
