# Spec: cutover - V1

Module `cutover` of [capability-map.md](capability-map.md). Depends on all other
modules. Status: approved.

## Objective

Move production to the Rust program and PostgreSQL, able to return to the old
system if needed, then remove what is no longer used.

## Tech Stack

Docker Compose: `nginx` (reverse proxy), `app`, and `database` replaced by
PostgreSQL 18. Shell scripts for backup and restore.

## Commands

```
docker compose up -d --build           start the new stack
scripts/backup.sh                      database dump to a given folder
scripts/restore.sh <dump>              restore into an empty database
docker compose exec app xeb check      settings, database and keys
```

## Project Structure

```
docker-compose.yaml                    new stack; old database volume not referenced for writing
docker-compose.migrate.yaml            adds the old database, only for rehearsal and the switch
scripts/                               backup, restore
docs/DEPLOYMENT.md                     rehearsal, switch and rollback steps
```

## Behaviour

### Preparation

- Generate both keys and the program's database password, add them and the
  PostgreSQL settings to `.env`, and store a
  copy of the keys apart from the database backups.
- **Rehearsal, on the server:** load a fresh MySQL dump into a temporary database,
  run the copy and `xeb check`, then delete both. **The bot is never started on a
  copy of production data.**
- A restore of a backup into an empty database has been tried.
- The full parity suite passes on the release, and the pages and bot have been
  tried with a test bot token in a test group with empty data.

### The switch

1. Announce the maintenance window.
2. Stop bot, PHP and nginx. Take a final MySQL backup.
3. Run the copy; stop if it does not succeed.
4. Start the new stack. Check logs and `xeb check`.
5. In the test group: join, real CAPTCHA, expiry, a settings command, an existing
   welcome message with non-Latin text.
6. Decide to keep or roll back.

**Keep the window under 24 hours.** Telegram holds updates for about a day;
joins within that are challenged afterwards. Other messages older than 5 minutes
are ignored, and verification pages are down meanwhile.

### Rollback

Decided within 24 hours of the switch: start the previous release on the
untouched MySQL volume. Changes made since the
switch are lost. The rollback is rehearsed once before the switch.

### Backups

`scripts/backup.sh` writes a dump readable only by its owner. User data in it
stays encrypted; welcome messages and group IDs do not. Schedule it daily with
the host's scheduler, with copies kept off the server by whoever runs
it.

### Clean-up, after the switch is confirmed

- Delete the C#, Lua and PHP code, the MySQL setup, the migration command, its
  driver and the legacy test target.
- Remove the old phrase list with the old code. It remains in git history.
- Update `README.md`, `docs/DEVELOPMENT.md` and `.env.example`: Rust build,
  PostgreSQL, keys, phrase file, attempt limit, attack mode, `smartdetect` gone,
  `kickblacklisted` inactive.
- The old database volume and dumps are deleted **by you, after 30 days**.

## Code Style

```sh
#!/bin/sh
set -eu
umask 077
out="${1:?usage: backup.sh <folder>}/xeb-$(date +%F-%H%M).dump"
docker compose exec -T database pg_dump -U "$POSTGRES_USER" -Fc "$POSTGRES_DB" > "$out"
```

## Testing Strategy

- The switch and rollback are run end to end locally, from a stack running the
  old release with seeded data.
- Backup then restore, comparing contents.
- Server rehearsal as above.

## Boundaries

- Always: back up before each step that changes data; check before continuing.
- Ask first: every production step; deleting old code.
- Never: remove or reuse the MySQL volume (`down -v` is not used); run two bots
  on the production token; keep keys with database backups.

## Success Criteria

1. Locally: switch, rollback and switch again all succeed.
2. A restored backup matches the original.
3. In production: step 5 passes, and existing group settings are intact.
4. The old volume is unchanged after the switch.
5. After clean-up the repository holds no C#, Lua or PHP, and its documents
   describe only the new system.

## Out of Scope (Deferred)

- Rewriting git history to remove the phrase list.
- Continuous integration and published images.
- Monitoring and alerts.
- Automatic off-server backups.

## Open Questions

None.
