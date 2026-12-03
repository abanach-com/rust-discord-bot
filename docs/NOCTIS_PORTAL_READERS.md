# Noctis account and editorial contract

## Account routes

Requests authenticate with the current Discord dashboard session. The subject is the
session's Discord user ID, even when its guild list is empty. A guild ID in an
attachment download identifies a stored file. The session determines the author.

| Route | Contract |
| --- | --- |
| `GET /api/account/privacy` | Read the imported account profile, Daily Blessing recipient totals and global dataset descriptions. |
| `POST /api/account/privacy/export` | Require the session CSRF header. Return a JSON download with the registered global datasets and the authenticated author's unexpired archive text. |
| `GET /api/account/privacy/attachments` | List up to 50 verified, unexpired files owned by the session user. Pass the returned `next` cursor as `after` for the next page. |
| `POST /api/account/privacy/attachments/{guild_id}/{attachment_id}` | Require CSRF and a matching message and file author. Return the bytes as a private binary download. Expired, absent and other authors' files return 404. |
| `POST /api/account/privacy/delete` | Require the session CSRF header and `{"confirm":true}`. Erase the registered global data and clear foreign PoB authorship and fork attribution in one transaction. |
| `GET /api/account/pob-builds/{id}` | Read an owned imported PoB build, including a private one. |
| `GET /api/account/pob-builds/{id}/share-link` | Recover its stable share path with the importer credential keyring. The result is delivered only to the owner. |
| `GET /api/pob/b/{token}` | Resolve a 32-character legacy share link for a currently public build. The response preserves the legacy name and Unix timestamp. Its ID is a decimal string. Unknown and private builds return 404. |

Account responses use `Cache-Control: private, no-store`. The download excludes
PoE OAuth credentials, encrypted share envelopes, guild datasets and other authors'
messages. Archived text is projected without guild, channel, reply or attachment
references. The exporter requires the source keyring when matching ciphertext exists.
PoB history exports registered revision metadata. Another person's private build history
stays private even if the exporting user once contributed to it.

The global erasure endpoint uses the same transaction lock and seal as the M‑03
importer. Enable public access after the final import has completed. After any accepted
erasure, legacy replay stays sealed, including when a repeated erasure affects zero
rows. Store only currently authorized Discord identities in sessions. Revoking or
expiring a dashboard session also removes its account access.

Daily Blessing account totals come from
`noctis_global_blessing_recipients(user_id, times_blessed, last_blessed_at)`.
The guild editor continues using its own guild message table. The global catalog
`noctis_global_blessing_messages` requires the M‑05 scheduled consumer and its operator
activation. With the M‑05 reservation dataset registered, global erasure clears its recipient
before deleting the aggregate and preserves the receipt needed to reconcile delivery.
The finalizer takes the same row lock before touching the recipient total. An already
dispatched Discord request may still complete. A new qualifying blessing after erasure
can create a new total. The account export has no portable payload for legacy
PoB proposals, comments, uploaded files or OAuth links while their ownership and
storage mappings are incomplete.

## CMS and Wiki

The public site reads only the server explicitly selected by `NOCTIS_PUBLIC_GUILD_ID`.
With the variable unset, public content is unavailable. No default guild or branding
values are imported from application source. Editorial reads and mutations take a
guild in the route and revalidate the session's permissions there. CMS requires guild
management access. A Wiki member with a row in `knowledge_editors` may edit. Only
`publish`, `admin` and users with Discord guild management access may approve or
withdraw a Wiki publication. The ACL row is held for the duration of a request's
content transaction when used. A legacy grant with no explicit publish authority maps
to `edit`.

| Route | Contract |
| --- | --- |
| `PUT /api/guilds/{guild_id}/portal/{kind}/{slug}` | Save a text draft and return its revision and compare-and-set timestamp. |
| `GET /api/guilds/{guild_id}/portal/{kind}/{slug}/revisions` | Read bounded editorial revision history. |
| `POST /api/guilds/{guild_id}/portal/{kind}/{slug}/revisions/{revision}/restore` | Copy an earlier revision to a new private draft. Existing public content stays live. |
| `POST /api/guilds/{guild_id}/portal/{kind}/{slug}/revisions/{revision}/publish` | Explicitly approve the current valid draft with `expected_updated_at` and CSRF. |
| `POST /api/guilds/{guild_id}/portal/{kind}/{slug}/unpublish` | Clear the public pointer with `expected_updated_at` and CSRF and preserve the draft. |
| `GET /api/public/cms/posts[/{slug}]`, `GET /api/v1/knowledge/pages[/{slug}]` | Read the approved snapshot. Private edits, authors, ACL and timestamps of unpublished changes stay out of public responses. |

Tests use the normal HTTP router with two verified test sessions and two synthetic
guilds. Revision numbers are local to the individual entry. Migration 0096 binds
both pointers to revisions on that same entry, without authorizing any old status flags.

## Import handoff

The M‑03 importer already writes the global datasets in 0081, unscoped archive in
0085, and CMS branding and taxonomy metadata. This change uses those schemas and
leaves the importer untouched. Text-only editorial records can be staged using the
following contract.

- Keep content scoped to the validated source `guild_id` and preserve its `legacy_id`.
  Preserve source revision IDs in the mapping ledger and produce unique positive local
  revision numbers for each entry, with normalized timestamps and verified actor IDs.
- The draft pointer can reference an imported private revision. Its validated text and
  title must also populate the editable row. For raw legacy material missing a safe
  projection or verified revision/author linkage, preserve it offline for resolution.
  Set `published_revision` to NULL until a guild publisher reviews the current draft.
  An old `published` flag or timestamp never becomes a public pointer on upgrade.
- The legacy Wiki identity is `(guild_id, game_slug, source_key)`. Retain that identity,
  `draft_revision_id`, `published_revision_id`, revision summary and typed sections in
  the import contract. Alias those routes only after adding a tenant- and game-qualified
  key and validating the section renderer. Keep historical `published_revision_id` as
  evidence for review.
- Preserve CMS `content_blocks_json`, revision `post_snapshot_json` and taxonomy edges
  for a future typed projection. Existing content is plain text limited to 64 KiB.
  Structured blocks, media references, game pages, Wiki sync proposals and delegated
  ACL administration need their own validated mappings and consumers before exposure.
