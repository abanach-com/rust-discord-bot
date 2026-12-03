# Decisions for full Noctis replay

The [source coverage matrix](source-coverage.csv) is the authoritative list
of table dispositions checked by the importer. This inventory used read-only
MariaDB catalog, count and relationship checks. Recheck it after the write
freeze. An active deferred table still blocks `--apply` and `--verify`.

## Pending work

The observed snapshot contained one pending job for each of the ten kinds below.
All jobs were unclaimed and had zero attempts. The source scheduler renews
these jobs. Eight carried empty parameter objects. The TempVoice cleanup
and data-retention jobs carried configuration, including their interval and
batch size. This inventory reports field presence without exporting values.

| Legacy kind | Runtime handoff |
| --- | --- |
| `daily_blessing` | M-05 has its own timer and duplicate-send guard. Establish the scoped message and recipient history before activating it. |
| `voice_xp_tick` | M-05 has a native minute timer. Preserve elapsed XP rules and verify a single active timer after cutover. |
| `tempvoice_cleanup` | M-05 owns a timer but uses fixed delay and batch settings. Preserve native guild scope and bind the legacy interval, age and limit before activation. |
| `data_retention` | Map each source retention policy to an approved target dataset and executor. Roster and media cleanup require their own scope and deletion rules. |
| `member_xp_snapshot` | The target can write XP snapshots. Assign its daily producer before importing a next-run obligation. |
| `voice_affinity_tick` | Historical affinity can be imported. Assign a producer that reads verified live voice state and retains the AFK exclusion. |
| `poe2_stats_sync`, `poe2_economy_sync`, `poe2_meta_sync`, `poe2_builds_sync` | M-04 exposes catalog readers and some live provider routes. Name an owner for each refresh job and verify its idempotent writes and timing. |

The integration decision is to approve a typed handoff from the source jobs
to the native producers. It must specify which producer owns each job, how
its next run is transferred, and how the first run avoids a duplicate send or
deletion. That requires changes in the job owners' runtime paths and an
integration rehearsal. Pending job history stays visible as a cutover blocker
until that handoff is implemented.

## Subject scope and publication decisions

| Active sources | Decision or missing contract |
| --- | --- |
| `users` | Fourteen source accounts had no guild roster relation. Approve an application-wide identity scope with its own authorization, export and erasure, or supply an authoritative guild attribution for every account. |
| `daily_blessing_messages`, `daily_blessing_recipients` | The source catalog and recipient counters are global. Approve their destination scope and preserve aggregate counters as counters. The source has no individual message deliveries to reconstruct. |
| `pob_builds`, `pob_build_versions`, `pob_storage_usage` | The source is account-scoped and the target consumers are guild-scoped. Approve guild ownership or a global PoB account scope. Agree on whether legacy sharing links remain valid. If they do, bind the protected share secret to the approved scope and verify its restoration without publishing it. |
| `archived_messages`, `archived_attachments`, `message_cache`, `message_backfill_status` | Approve the archive retention and media root, resolve the three archived rows missing guild attribution, and define the deletion contract for external blobs and embedded reply authors. The backfill progress is guild-wide in MariaDB and channel-scoped in the current target. |
| `audit_logs`, `interaction_logs`, `module_setting_audit`, `cms_audit`, `knowledge_audit`, `temp_voice_events`, `logging_channel_state`, `logging_guild_state`, `logging_member_state`, `logging_role_state` | Establish which subjects can appear in the source payloads and which retention policy governs them. Bind authorization and erasure at the same scope before moving those payloads. |
| `arpg_network_monitors`, `arpg_network_sources`, `arpg_network_items` | The old deduplication key belongs to a monitor and the M-05 consumer uses a source key while delivering to multiple monitors. Agree on the per-monitor delivery scope, lease recovery and consumer key conversion before enabling posts. Existing Steam panel IDs also require verification that the active Discord application may edit their messages. |
| `autoroles`, `module_settings`, `module_state`, `social_feeds` | Confirm a fixed mapping to installed modules and currently authorized roles and channels. Applying stale role masks or assuming outbound destinations from text could activate privileged or external actions. |
| `cms_game_pages`, `cms_posts`, `cms_posts_taxonomies`, `cms_site_settings`, `cms_taxonomies`, `discord_cms_templates`, `knowledge_pages`, `knowledge_page_revisions` | Confirm the structured block renderer and revision activation. The M-06 public handlers read a text body and one current status. Noctis stores block collections and separate draft and published pointers. Preserve both before exposing public routes. |
| `community_games` | The catalog is global in Noctis. Approve a destination global catalog or define its guild assignment for role and announcement IDs. |
| `poe2_affix_tiers`, `poe2_build`, `poe2_build_asset`, `poe2_economy_currency`, `poe2_meta_history`, `poe2_mod_exclusions`, `poe2_recipes` | The source uses league or group identities absent from the current target projections. No tier resolved uniquely by category, group, side and source. Fifty-two live currency quotes lacked a unique crafting-currency name match. Confirm independent typed identities where the target currently requires those foreign keys. Historical shares, exclusion patterns, recipe ownership and asset storage also need runtime adapters. |
| `voice_state_cache` | The source contains ephemeral Discord session identifiers. Decide the cutover disposition and session-retention policy before loading a cache that live voice consumers might treat as active. |

The unresolved source rows remain in the matrix and still block a full import.
The decisions above apply to activation and access to those records. The
operator retains ownership of final synchronization and VPS cutover.
