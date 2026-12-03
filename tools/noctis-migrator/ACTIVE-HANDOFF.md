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

The [runtime readiness matrix](../../docs/noctis-recurring.md#readiness-matrix)
lists the producer and activation prerequisites for each of the ten source jobs.
The supervisor connects XP snapshots, the conditional retention sweep, four
guild-specific community jobs and the PoE2 economy refresher. The three
remaining PoE2 refreshers require approved sources and stay staged.
Noctis owns these schedules until its scheduler stops and the operator transfers
them. Reconcile ambiguous Discord deliveries against their original receipt.

## Subject scope and publication decisions

| Active sources | Decision or missing contract |
| --- | --- |
| Global users, PoB and Daily Blessing | The storage layer uses the approved global account scope. It retains private/public PoB visibility and stable encrypted share tokens. The authorization boundary is a verified Discord session and no guild membership is required. The account endpoints use that session for export and erasure. The scheduled Blessing adapter uses the global catalog after explicit activation. |
| `archived_messages`, `archived_attachments`, `message_cache`, `message_backfill_status` | Retained messages and previews preserve their original deadlines. Guild reply links require a retained original with matching guild, channel and author. Embeds and unresolved references retain evidence flags without foreign content. The importer verifies file bytes against the frozen manifest. The retention worker expires files and messages transactionally. The account portal lists and downloads a file only for its authenticated author. |
| `audit_logs`, `interaction_logs`, `module_setting_audit`, `cms_audit`, `knowledge_audit`, `temp_voice_events` | Establish which subjects can appear in the deferred payloads and which retention policy governs them. The four logging snapshot mappings preserve only the typed fields consumed by M-05. Bind authorization and erasure before migrating remaining diagnostic content. |
| `arpg_network_monitors`, `arpg_network_sources`, `arpg_network_items` | The importer preserves the original per-monitor hash and seeds #439 history and eligible Steam cursors. Keep migrated monitors disabled until the worker enforces per-monitor source membership, terms, limits and destination authorization. RSS identities that differ from Steam JSON use the no-publication first-poll baseline. Reddit and YouTube are preserved as inactive history and need native consumers. Existing Steam panel IDs still require Discord application ownership verification. |
| `autoroles`, `module_settings`, `module_state`, `social_feeds` | Confirm a fixed mapping to installed modules and currently authorized roles and channels. Applying stale role masks or assuming outbound destinations from text could activate privileged or external actions. |
| `cms_game_pages`, `cms_posts`, `cms_posts_taxonomies`, `discord_cms_templates`, `knowledge_pages`, `knowledge_page_revisions` | Branding and taxonomy rows already replay. For remaining content, require the structured block renderer and separate draft and published pointers. Preserve revision ACL and links to the correct content before exposing public routes. |
| Community game catalog | The global catalog imports with original visibility. Any future role or announcement channel requires verified guild attribution. |
| PoE2 reference data | Source series, pattern sets, recipes, version observations and ordered reconstructed builds now replay. The craft and dashboard workers must read these identities. The asset refresher must independently verify a local file before treating a source freshness observation as a verified cache hit. |
| `voice_state_cache` | The source contains ephemeral Discord session identifiers. Keep the cache in the private source backup under its existing retention rules. Rebuild live sessions from Discord after reconnect; do not accrue XP from the backup. |

### Archive coverage against the reviewed source snapshot

Migration 0097 adds support for one of the 18 previously deferred active
tables, `archived_attachments`. Its 908 retained rows had matching parent
scope and author at the read-only review. Of those, 906 require a manifest
entry and 2 have metadata only. The frozen production bytes were not used
by the synthetic rehearsal and remain to be verified by the operator.

Of the 1,681 previously deferred guild messages, 1,249 have a verified
reply link and no embeds. The other 432 preserve the row's own content
and an evidence flag. Of those original 1,681, 418 had unverified embeds
and 17 had unresolved replies. Three had both. The CLI recomputes these
counts on the source snapshot. It never outputs original IDs or content.

The CLI reports unresolved replies and unverified embeds. Its checksum
verification covers the stored author content and flags. Reconcile the
outstanding source material before accepting a complete production replay.
The decisions above apply to activation and access to those records. The
operator retains ownership of final synchronization and VPS cutover.
