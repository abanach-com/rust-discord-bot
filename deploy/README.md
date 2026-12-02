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
systemctl enable --now "rustybot-vps@$mount_instance.service"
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
