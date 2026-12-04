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
| CMS game pages, posts, revisions, post taxonomy links and Discord templates | Branding and taxonomy definitions replay. Post taxonomy links have only post and taxonomy IDs in the source. They need a supported parent post mapping and a same-guild match on both ends. CMS posts and revisions need a verified block and revision snapshot format, plus evidence linking the published version to its contents. Game pages need validated section, navigation and reference formats. Discord templates need validated embeds, components and destination ownership. |
| Wiki pages, revisions and editor grants | Verified source keys and explicit revision links support the plain-summary subset described below. Nonempty sections require the source section format and a validated renderer. Live Wiki publication requires explicit review in the portal. |
| MemberLinks | Unverified PoE profiles replay into the guild and user identities used by Discord and the dashboard. Verified flags, ambiguous ownership and other formats stop replay. |
| Community game catalog | The global catalog imports with original visibility. Any future role or announcement channel requires verified guild attribution. |
| PoE2 reference data | Source series, pattern sets, recipes, version observations and ordered reconstructed builds now replay. The craft and dashboard workers must read these identities. The asset refresher must independently verify a local file before treating a source freshness observation as a verified cache hit. |
| `voice_state_cache` | The source contains ephemeral Discord session identifiers. Keep the cache in the private source backup under its existing retention rules. Rebuild live sessions from Discord after reconnect; do not accrue XP from the backup. |

### TempVoice event history

The source catalog has populated `temp_voice_events`, but does not describe
the event types, the payload fields identifying the participants, the meaning
of an absent channel, or the expiry rule. Replay needs the Noctis event writer
and retention logic, or anonymized examples that establish those details.
In the Rust [ownership transfer handler](../../src/discord/tempvoice_acl/transfer.rs),
`target_user_id` identifies the former owner. Permission repair follows the
room's explicit `owner_transfer_event` pointer to a runtime event. Imported
history must stay separate from the live repair queue.

### MemberLinks replay

`member_links` identifies accounts by `(guild_id, user_id, provider)`. The
source guild must exist. A flag of `verified = 0` maps to the native
self-reported representation in `linked_accounts`. The update timestamp is
the recorded profile time. No role is assigned. A nonzero flag requires
evidence of who verified the account, how ownership was established and
whether any role or protected state should carry over.

The accepted `poe_account` shape pairs a literal ASCII account name and its
canonical HTTPS Path of Exile profile URL. `poe_ninja` requires a canonical
HTTPS `poe.ninja/profile/` URL with one account segment. The external ID
must match the segment or the entire URL. The reader reconstructs the
canonical link. The separate display label stays in the source because
MemberLinks has no corresponding display field.

An inconsistent URL, unsupported provider, multiple claims within a guild,
missing guild or conflicting target link aborts replay. PostgreSQL's native
owner and subject keys protect local identities. The importer adds rows
without replacing existing profiles and verifies the checksum and count of
profiles it manages. Independently created profiles remain outside that
count. Native guild privacy export and erasure cover the imported profiles.
Finish replay before enabling writers. An accepted erasure seals the import.

### Wiki replay

The MariaDB catalog identifies a page by its unsigned row ID and its scoped
`(guild_id, game_slug, source_key)` key. The importer keeps both identities
and the optional source slug. The existing editor addresses a staged page as
`legacy-wiki-<page-id>` within its guild. Native route aliases for game and
source keys belong to the portal layer.

Revisions retain their source ID, nullable summary, note, author and timestamp.
Local revision numbers start at one and follow ascending source revision ID
within a page. An empty JSON section array allows the title and plain summary
to serve as the editor's title and body. Malformed JSON, other JSON shapes,
nonempty sections, unlinked heads and orphan revisions abort the transaction.
A page must have at least one linked head. Publication timestamps require a
matching historical publication pointer. Rows with IDs outside PostgreSQL's
signed page ID range also block replay.

The editable row reflects the source draft if present, or the linked historical
publication otherwise. Both historical references are constrained to the same
page and guild. The live publication pointer and date start unset. The legacy
editor grant supplies only `edit` in its original guild. The source author,
updater, publisher, revision editor and grantor use the guild privacy registry.
Erasure clears their attribution, removes a subject's own grant and seals replay
under the existing import lock.

Use an empty target for the frozen Wiki snapshot. An identical retry checks the
same values and writes zero rows to these datasets. A different target row or
changed snapshot fails comparison so a replay cannot replace local content or
permissions.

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
