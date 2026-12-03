# RustyBot VPS templates

The VPS Compose file is a standalone configuration. Keep the existing
development Compose configuration for local development. Use a locally
available bot image built from the intended release and preload the pinned
PostgreSQL image before maintenance. Use Docker Compose 2.30 or later for the
raw environment file format.

## Storage and service configuration

1. Define a persistent systemd mount unit for a separate data filesystem, for
   example `/srv/rustybot-data`. Keep the mountpoint on the root filesystem
   empty when unmounted. Use a real mount path with no symlink or trailing slash.
2. With the filesystem mounted, create `.rustybot-data-volume` as a regular
   root-owned file at its root. Create `postgres`, `media`, `pob`, `poedb`,
   `poe-data` and `backups` directly under the mounted path. Give the app
   UID/GID 10001 write access to `media` and read access to the three asset
   directories. The same UID/GID needs write access to the asset directories
   when the hourly updater is enabled. Make the PostgreSQL bind directory
   writable and traversable by the image's postgres UID/GID. Determine
   these with docker run --rm --network none --entrypoint id against
   the pinned PostgreSQL image and use the host-mapped IDs if user
   namespaces are enabled. Make the backup directory root-owned with mode 0700.
3. Install the release and templates under `/opt/rustybot`. Copy
   `vps.env.example` to `/etc/rustybot/vps.env` and set the real values on the
   host alone. Use a private, unused Docker subnet and its gateway address.
   The unit derives `DATA_MOUNT` from the unit instance.
4. Store the database password and the bot's raw environment file outside
   Git with restrictive permissions. Use `NAME=value` lines in the bot file.
   Set `DATABASE_URL` for the `rusty_discord_bot` database and user at host
   `postgres`, with the same password and URL encoding where required.
   Supply Discord settings and both encryption keys through this file.
   Set the Discord OAuth redirect to the dashboard's HTTPS callback URL.

Install the service and timer files into `/etc/systemd/system`, then run
`systemctl daemon-reload`. Use the escaped mount path for each instance.

```sh
mount_instance=$(systemd-escape --path /srv/rustybot-data)
# Use the cutover procedure below for the first live start.
```

Use this unit for startup and restart. It binds the stack lifecycle to the
configured mount and checks the filesystem, marker and directories before
each start. Docker's restart policies are disabled for both containers.
Each data bind requires an existing host path, and both containers require
the marker file. The PostgreSQL bind covers `/var/lib/postgresql`, including
the PostgreSQL 18 `PGDATA` directory. The bot mounts the media directory for
writes and the three asset directories read-only. Asset and media consumers
are integrated in the later migration waves.

## Dashboard and scheduled operations

Render `nginx-dashboard.conf.example` as an HTTP-level Nginx include. Set
`DASHBOARD_SERVER_NAME`, `DASHBOARD_PORT`, `DASHBOARD_TLS_CERT` and
`DASHBOARD_TLS_KEY`. Substitute only those variables so the Nginx variables
remain available.

```sh
envsubst '${DASHBOARD_SERVER_NAME} ${DASHBOARD_PORT} ${DASHBOARD_TLS_CERT} ${DASHBOARD_TLS_KEY}' \
  < deploy/nginx-dashboard.conf.example
```

Run `nginx -t` before loading the configuration. Nginx terminates TLS and
overwrites client IP headers at the edge. Docker exposes the dashboard on
loopback and the bot trusts the configured bridge gateway. Verify the
upstream peer address on the target Docker host. The Compose healthcheck
calls `/health/ready`, which checks application readiness. Monitor that
endpoint from the host or HTTPS edge as part of the rollout.

Enable `rustybot-vps-backup@<mount-instance>.timer` after checking disk
capacity and the stack's readiness. It runs a nightly custom-format
`pg_dump` on the data filesystem and moves the completed dump into place
atomically. Set a retention policy and verify restore separately before
operating the timer.

Enable `rustybot-vps-hourly@<mount-instance>.timer` once both updater
programs exist. The PoB updater receives the writable PoB directory. The
knowledge updater receives the writable PoEDB and PoE data directories.
Both programs run with UID/GID 10001 and an empty supplementary group list.
The job exits with an error if either updater fails.

## Cutover and rollback

Rehearse the full procedure on isolated instances before the maintenance
window. Record the release, source snapshot, per-dataset counts and
checksums, and the old and new Nginx routes in the private operations log.

1. Restore a recent MariaDB backup to a private fixture or staging server.
   Apply the reviewed PostgreSQL migrations to an isolated target. Run
   the integrated importer in dry-run mode, then apply twice and verify
   counts and checksums after both runs. Include deferred datasets,
   encryption, retention and media references in the acceptance review.
   Record the reported counts of unresolved replies and unverified embeds.
   A successful checksum comparison covers the projected fields only.
   Resolve any omitted source content and verify the frozen file manifest
   before switching the production service.
   A dry run of a partial importer does not clear the remaining datasets.
2. Stage the reviewed images and Nginx configuration. Run the offline
   RustyBot readiness check, verify the mounted storage and rehearse
   the media copy with the checksum-based procedure below. Compare file
   counts and hashes and retain the legacy media. Keep production
   Discord credentials out of this rehearsal.
3. At the start of maintenance, block incoming dashboard writes. Pause
   the legacy watchdog, scheduled jobs and all other writers that can
   restart Noctis or modify its data. Record their boot enablement and
   disable automatic legacy startup. Stop the Noctis bot and confirm
   its Discord process has exited. Preserve MariaDB and the old
   configuration, and keep the frozen source readable for ETL.
4. Follow the [final frozen copy procedure](#final-frozen-copy). Import
   from the verified copy, fence the importer login and replay outstanding
   erasures while both applications are still closed to writes. Record the
   verified journal watermark in the private handover log. Follow the
   [importer fence and erasure replay procedure](noctis-privacy-cutover.md).
   Abort the handoff if any acceptance check fails.
5. Start `rustybot-vps@$mount_instance.service`. Check the local
   `/health/ready` endpoint and the Compose health state. Install the
   prepared Nginx route with an atomic rename within its configuration
   filesystem. Run `nginx -t` and restore the old route if validation
   fails. Reload only after validation succeeds and confirm HTTPS readiness.
   Verify the agreed Discord and dashboard smoke tests before opening
   the dashboard for writes. Track new Discord writes from the moment
   the bot connects.
6. Enable the RustyBot stack at boot and start its timers only after
   accepting the handoff. Keep the legacy startup disabled throughout
   the soak. Retain the old services, media, backups and Nginx route.

## Final frozen copy

Rehearse with disposable databases, a staging directory and an external
erasure journal. Keep the candidate importer pointed at an isolated
PostgreSQL target initialized by the reviewed SQLx migrations.

1. Close application writes and inventory every path that can still change
   MariaDB or media. Stop ingress at the dashboard and Discord, stop the
   scheduler and watchdog, and stop retention, archive, retry, upload and
   backfill workers. Drain or isolate outstanding work. Fence the database
   identities used by these writers and connection pools. Verify that old
   sessions have exited, reconnects are blocked, and no media worker can
   rewrite the source tree. Account for privileged database sessions and
   local scripts separately. Use the reviewed fence for the actual host.
2. Keep any requests accepted during maintenance in the durable external
   erasure journal. Record the last erasure applied to both source data
   and media. Capture a fresh, transactionally consistent MariaDB archive
   and a checksum manifest of the frozen media. Keep the pair and its
   watermark in the private handover log. Restore the archive into an
   isolated MariaDB instance and verify the data and media against that
   pair. Abort if the source changed after it was fenced.
3. Build a fresh target from the final copy. An upsert into a previous
   target can retain rows already deleted from the source. Run the
   reviewed importer and verify the full scope and checksums. Record its
   counts of unresolved replies and unverified embeds in the private handover
   log. Those counts describe source material outside the target checksum.
   Reconcile them against the [archive handoff](../tools/noctis-migrator/ACTIVE-HANDOFF.md#archive-coverage-against-the-reviewed-source-snapshot).
   Defer the handover while required content, a dataset or a scheduled task
   remains unaccounted for.
4. Stop ETL and fence its login. Replay journal entries after the
   verified watermark against the candidate database and media. Apply
   each erasure by its verified owner and scope. Verify pending requests,
   both stores and the unaffected data before opening user access. Hold
   the handover when replay requires unresolved attribution.

### Media verification

Noctis records the attachment's declared size when ingesting the message.
Its downloader writes the response body and records whether the file was
stored. The database length and the archived length can therefore differ.
The byte count and SHA-256 of the archived file verify the payload copied
during migration. Keep the declared size as separate source metadata.
Record a difference from the declared size when the actual length and hash
match the frozen manifest. A missing expected file, missing manifest entry,
or mismatch with the manifest blocks acceptance.
A matching manifest establishes that the copy matches the source archive.
Upstream payload provenance requires separate evidence.

Use a dedicated staging directory. Review the deletion plan in the
private operations log and check that the source and destination are
distinct. With the source frozen, preview and apply the same selection.

```sh
rsync -rltci --dry-run --delete-delay -- "$legacy_media/" "$staged_media/"
rsync -rltci --delete-delay -- "$legacy_media/" "$staged_media/"
```

Repeat the preview and compare the full manifests. Verify the database
references, file counts, actual bytes and content hashes before applying
pending journal entries. Recheck the retained files and erasures after
replay.

## Returning to Noctis

Keep the dashboard and both applications closed to writes. Pause
RustyBot jobs and timers. Keep MariaDB available for controlled
reconciliation. Use the rollback helper to disable boot startup, apply
a runtime mask and stop the RustyBot stack.

```sh
freeze=$(bash deploy/rollback-noctis.sh freeze "$data_mount" "$legacy_bot_unit")
freeze_id=${freeze#freeze_id=}
```

Preserve the stopped target database and media as a pair. Verify the
database backup by restoring it in the isolated environment and compare
the media manifest. Use an isolated copy for inspection while the
managed stack remains stopped. Compare target changes since the
handover against the durable write log or verified baseline. Reconcile
every accepted database or media change into Noctis, including
deletions. Replay erasures through the verified journal watermark using
the [privacy rollback procedure](noctis-privacy-cutover.md). Keep
Noctis stopped if any changes cannot be represented or verified.
The importer handles the forward direction. The operator owns the
reverse reconciliation and records its evidence in the private log.

After verifying the target backup, both change sets and the erasure
watermark, place a mode-0600 receipt in the private rollback state
directory. Set each write result to `replayed` for a reconciled change
set or `none` when the comparison proved that no writes occurred.
Populate the values from the private verification log.

```sh
receipt_dir="$data_mount/backups/.noctis-rollback"
receipt=$(mktemp "$receipt_dir/.receipt.XXXXXXXX")
printf '%s\n' \
  "freeze_id=$freeze_id" \
  target_snapshot_verified=yes \
  "database_writes=$verified_database_result" \
  "media_writes=$verified_media_result" \
  erasure_replay_verified=yes > "$receipt"
mv -T -- "$receipt" "$receipt_dir/$freeze_id.verified"
bash deploy/rollback-noctis.sh resume "$data_mount" "$legacy_bot_unit"
```

The helper accepts a receipt only for the current stop, boot and legacy
service. It checks the runtime mask, systemd state and all RustyBot
project containers before starting Noctis. The start attempt consumes the
current freeze before contacting systemd. If the start or its confirmation
is interrupted, check the service and its writes. A second attempt requires
a fresh freeze and reconciliation after stopping the legacy writer.
Check the preserved data, Noctis readiness and the restored Nginx route before reopening traffic
or re-enabling the legacy watchdog. Run `nginx -t` before reloading the
route. A new RustyBot cutover attempt requires an explicit runtime
unmask after the operator has closed legacy writes again.

## Local validation

Use disposable data and configure the bot with `OFFLINE_MODE=true`. Run
`docker compose -f deploy/compose.vps.yaml config --quiet` with example
settings, a disposable environment file and a test mount path. Use
`systemd-analyze verify` on the units and `nginx -t` on the rendered proxy
configuration with a temporary TLS certificate.

Exercise startup, then restart the stack while a disposable filesystem is
mounted. Confirm `/health/ready`, query a test row and read a media file
written before restart. Stop the unit and remove the test mount. A start
attempt with the mount unavailable must fail. Confirm the underlying root
directory remains empty and the stack starts again after remount.

Run the isolated backup and rollback regressions on a disposable Linux host:

```sh
bash tests/vps-rollback.sh
bash tests/vps-media-delta.sh
bash tests/noctis-final-copy.sh
sudo bash tests/vps-backup-rehearsal.sh
```

The backup test uses the VPS Compose PostgreSQL service, a private tmpfs
mount, and synthetic rows. It restores to an empty database with
`pg_restore --single-transaction --exit-on-error`, verifies values and
constraints, and checks that a failed dump publishes no new archive.
Set `REHEARSAL_BOT_IMAGE` to a preloaded RustyBot image to also exercise
offline startup, readiness and persistence across a stack restart.
The rollback test uses local doubles for systemd and Docker. The final
copy test uses preloaded MariaDB images in two network-disabled containers.
It fences two writer identities, verifies a fresh dump and media sync,
and replays an erasure accepted after the snapshot. Its assertions cover
the backup, staging and handover procedure. Importer coverage and the
production writer inventory require separate acceptance.
