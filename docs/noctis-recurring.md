# Imported Noctis recurring schedules

The host recognizes the ten staged Noctis jobs listed in the [import handoff](../tools/noctis-migrator/ACTIVE-HANDOFF.md#recurring-schedules).
The staged rows are source evidence. Each keeps its exact pending deadline
and retry limit. Only explicit operator activation creates an executable
runtime row. Use the same database for activation and for the bot worker.

## Cutover and operator commands

Use the deployed binary with the target PostgreSQL `DATABASE_URL` and an
already migrated schema. Management requires the cutover operator's database
credentials. Blessing confirmation also requires the deployed bot's
`DISCORD_TOKEN` so it can verify a Discord receipt.

1. Check the staged deadlines and retry limits with `status`.
2. Stop the Noctis scheduler before attesting to takeover. Confirm the
   mapped guild and enable the appropriate guild configuration before
   activating a community job.
3. Start the intended bot process. The online process uses one supervisor
   with the live Discord client and the approved PoE2 provider. Community
   execution also requires `NOCTIS_COMMUNITY_ENABLED=true`. Single-guild
   development configurations skip the imported worker. Offline mode polls
   for the snapshot and retention effects only.
4. To return to Noctis, pause the handed-off jobs, stop the RustyBot workers,
   and reconcile any effects committed during the stop. Paused and exhausted
   runtime rows keep their guild allocation and suppress the old RustyBot
   timer within that allocation.

```text
rusty-discord-bot --noctis-recurring status
rusty-discord-bot --noctis-recurring activate member_xp_snapshot --legacy-scheduler-stopped
rusty-discord-bot --noctis-recurring activate voice_xp_tick --guild GUILD_ID --legacy-scheduler-stopped
rusty-discord-bot --noctis-recurring pause voice_xp_tick
rusty-discord-bot --noctis-recurring resume voice_xp_tick --guild GUILD_ID --legacy-scheduler-stopped
```

All four community jobs require an explicit mapped guild. TempVoice also
checks any guild saved by the source. A runtime row keeps its original
scope when activated again or resumed. When a native voice tick has already
accounted for the current minute, the worker preserves the imported
deadline and waits until the next minute to claim it. Resume grants a new
retry budget and retains the pending deadline.

### Confirm an uncertain Blessing delivery

The worker durably reserves the occurrence and bot identity before calling
Discord. `delivery_pending` indicates that a send is still in progress or
the result requires reconciliation. An uncertain result pauses the
occurrence. Retrieve the original message ID in the recorded channel and run:

```text
rusty-discord-bot --noctis-recurring confirm-blessing GUILD_ID MESSAGE_ID --legacy-scheduler-stopped
```

The command checks the guild, channel, message ID, bot author and unique
receipt footer against the reservation. It settles the counters and moves
the exact civil deadline in one transaction. If the receipt is absent or
cannot be matched, keep the job paused. An uncertain delivery requires a
receipt before normal resume, so a restart never sends it again.

## Ownership and restart

PostgreSQL grants one worker the due runtime row with `FOR UPDATE SKIP LOCKED`.
A lost database connection rolls back transactional effects and the claim.
A savepoint rolls back a failed effect while the outer transaction persists
the retry count and a delay between 30 seconds and 15 minutes. A connected
gateway and available guild cache are prerequisites for community execution.
An observed gateway outage leaves the deadline and attempt count in place.
Native voice, TempVoice and local Blessing hold a shared advisory lock for
their effect. Activation obtains the corresponding exclusive lock before
taking over a guild.

XP and affinity sample current eligible voice occupants once. Each effect
commits with its schedule update. TempVoice retries use the same
immutable channel snowflakes. If Discord already removed the room, the
adapter reconciles the missing channel and completes local cleanup. Discord
exposes current occupancy and a separate channel deletion endpoint, so the
adapter checks the gateway just before deletion. PoE2 uses its existing
cached read, then commits the approved snapshot and cadence together. The
database watermark prevents a stale observation from replacing newer data.

## Readiness matrix

| Noctis kind | Status after wiring | Scope and activation prerequisite |
| --- | --- | --- |
| `member_xp_snapshot` | Ready | Global database snapshot. Existing UTC day key and 86,400-second cadence. |
| `data_retention` | Conditional | Global database sweep with supported windows and deletion contracts. |
| `voice_xp_tick` | Ready | Mapped guild, live gateway, enabled progression and a positive voice XP rate. Samples one live minute. |
| `voice_affinity_tick` | Ready | Mapped guild, live gateway and enabled voice affinity. Samples live pairs independently of XP. |
| `tempvoice_cleanup` | Ready | Mapped guild matching any imported specific scope, live occupancy and Discord channel permissions. |
| `daily_blessing` | Ready with recovery | Mapped guild with the global catalog enabled, verified text channel, live gateway and prior delivery date. The configured civil clock determines the next run. |
| `poe2_economy_sync` | Ready | Global approved poe.ninja currency feed. The previous dataset stays visible through retries. |
| `poe2_stats_sync` | Blocked | Approved trade statistic dictionary from GGG remains required. |
| `poe2_meta_sync` | Blocked | Approved comparable build statistics feed remains required. |
| `poe2_builds_sync` | Blocked | Approved character feed and verified asset manifest remain required. |

## Retention scope

The supervised sweep deletes expired author-only archive rows, attributed
message previews, guild messages, attachments and dashboard sessions using
their stored expiry deadlines. Due files expire independently. Deleting a
parent message also removes its child attachments and clears incoming reply
links. The sweep and schedule advancement commit in one transaction.

Each directly selected batch per table is bounded by the configured size
(default 500, range 1–10,000). A full batch schedules another pass an hour
later. Normal cadence uses the imported interval with a one-hour floor.
Positive unresolved windows for Modmail, automod, voice state, diagnostic
errors and voice affinity block activation. Gateway records and terminal
source schedules are outside replay.


## Isolated verification

Point `M02_RUNTIME_DATABASE_URL` at an empty loopback PostgreSQL database
named `m02_runtime_fixture`. The two-worker test uses the real supervisor,
real domain adapters, a synthetic Discord HTTP server and live cache
fixtures, and a cached synthetic PoE2 feed. It covers the cutover lock,
gateway loss, restart, cross-guild isolation, uncertain delivery, receipt
recovery, TempVoice cleanup after a lost response and one economy
publication.

```shell
cargo test --locked --all-features --lib live_supervisor_recovers_scoped_community_and_economy -- --ignored
```
