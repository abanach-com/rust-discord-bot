# Noctis cutover and erasure rehearsal

The historical migration can upsert `webhook_registry.created_by_user_id`.
The application erases this field by guild and subject and retains the
webhook. The sequence below ends historical imports before the target
accepts erasure requests.

## Final import and handover

1. Use a dedicated PostgreSQL login for the target side of ETL. Grant only
   the database, schema and dataset privileges required by the import.
   Use a separate owner and a separate application login. Keep the importer
   outside all role memberships and object ownership. Record how ETL
   workers and connection pools authenticate to PostgreSQL.
2. Keep target erasure traffic closed during final reconciliation. Finish
   the final import, verify its counts and checksums, then stop ETL
   launchers, scheduled jobs and retries. Retire the target credential
   from workers and pools. Preserve accepted and pending erasure requests
   from the previous system for replay during handover.
3. Connect to the target database using the cutover operator account and
   run the fence through `psql`. This account needs role management,
   permission to terminate importer sessions and authority over their
   target grants. Confirm the authenticated PostgreSQL login is the
   importer role supplied to the script.

```sh
psql -X --dbname "$TARGET_ADMIN_DSN" \
  --set "import_role=$NOCTIS_IMPORT_ROLE" \
  --file deploy/fence-noctis-importer.sql
```

The script commits `NOLOGIN` before draining existing sessions. This also
rolls back open transactions. It checks prepared transactions, removes
direct grants in the target database and asserts there are no surviving
importer sessions or public-schema table writes. Use the script with
`psql`'s normal per-statement transaction handling.

4. Hold target erasure traffic closed until the fence completes and
   the importer session count is zero. If a prepared import transaction
   remains, inspect it and roll it back with the database operator before
   rerunning the fence. Reconcile any changes made during shutdown and
   replay pending erasures. Check that the application login can clear
   the creator while retaining the webhook and its credential. Then route
   erasure requests to the target and keep historical ETL disabled.

## Restore or rollback

Keep a durable erasure journal outside the databases and storage snapshots
that may be restored or rolled back together. Record the minimum scoped
keys needed for replay, the request's sequence, and its completion state.
Protect access to this journal as user data. Persist accepted requests
before acknowledgement and retain the replay range for every eligible
backup and rollback point.

Restore any backup into an isolated database. Treat restored role and ACL
configuration as part of the backup. Reapply the importer fence and the
reviewed application grants while user traffic is held. Replay erasures
since the snapshot's verified journal watermark, including accepted
requests whose first execution was interrupted. Apply the operations by
guild and subject and make replay safe to repeat. Check the final journal
watermark, pending count and application permissions before switching
traffic. Hold new requests in the journal while applying the final delta.

For rollback to Noctis, keep the old instance isolated and replay the same
journal against the legacy privacy schema. For webhook attribution this
means clearing legacy `created_by` for the guild and subject while keeping
the webhook. Verify the legacy app honors the replay and that queued work,
retired import credentials and stale replicas cannot reapply historical
attribution. Switch traffic only after both the replay and these checks
complete.

## Local verification and target checks

Run `bash tests/noctis_privacy_cutover.sh` on a Linux host with local
Docker and the pinned PostgreSQL 18.6 image. It uses synthetic records
and an isolated container. The test exercises the database statements
for attribution erasure and historical replay, two already-connected ETL
sessions, a rejected new login, and replay into a restored database.

On the target, confirm the actual pool login, grants and operators,
request-routing gate, recovery journal storage and watermark, and replay
against the legacy MariaDB schema. Rehearse a target backup restore and
the Noctis rollback with synthetic requests before opening traffic.

PostgreSQL documents login attributes and confirmed session termination
in its [role attribute reference](https://www.postgresql.org/docs/18/role-attributes.html)
and [administration function reference](https://www.postgresql.org/docs/18/functions-admin.html).
