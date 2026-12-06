# Spec: data-store - V1

Module `data-store` of [capability-map.md](capability-map.md). Depends on
`parity-suite`. Status: approved.

## Objective

The foundation every Rust module builds on: one program that starts from its
settings, creates and upgrades a PostgreSQL schema, protects user data with
`pgcrypto`, and offers typed access to it. Nothing is deployed to production in
this module; the current bot keeps running unchanged.

## Tech Stack

| Item | Choice |
|------|--------|
| Language | Rust, current stable, pinned in `rust-toolchain.toml` (`sqlx` 0.9 needs 1.94 or later) |
| Database | PostgreSQL 18 with `pgcrypto` |
| Database library | `sqlx` 0.9, runtime-checked queries, built-in migrations |
| Other libraries | `tokio`, `thiserror`, `tracing`, `tracing-subscriber`, `clap` |
| Build | Docker multi-stage; no Rust needed on the host |

Versions are confirmed against official release pages when planning, and locked
in `Cargo.lock`.

## Commands

The program is `xeb`:

```
xeb serve                 run the bot and web pages (later modules fill this in)
xeb migrate               apply schema migrations, then exit
xeb check                 verify settings, database and keys, then exit
```

Development, run inside containers:

```
./tests/rust.sh           cargo fmt --check, clippy -D warnings, cargo test
./tests/run.sh            scenarios against today's code
TARGET=rust ./tests/run.sh
docker build ./app
```

## Project Structure

```
app/                      the Rust program (one crate)
  src/main.rs             command line
  src/config.rs           settings
  src/store/              database access, one file per table
  src/crypto.rs           key handling
  migrations/             numbered SQL files
  tests/                  tests against a real PostgreSQL
tests/targets/rust.py     the parity suite's PostgreSQL target
```

The old directories stay until `cutover`.

## Schema

| Table | Columns | Change from MySQL |
|-------|---------|-------------------|
| `configs` | `group_id` PK; `language`; filter flags; `verifyannounce`; `verifydelay`; `verifyask`; `verifymessage`; `mediadelaytime`; `dontdeletejoinmessage`; `max_attempts` | `smartdetect` removed; `verifymode` removed; `max_attempts` new, empty means no limit |
| `verify` | `id`; `user_hash`; `user_enc`; `group_id`; `challenge_hash`; `created_at`; `expires_at`; `verified_at`; `verified`; `notified`; `trusted`; `muted`; `message_id`; `join_message_id` | challenge kept only as a hash; `muted` new (Q14) |
| `verify_attempts` | `user_hash`, `group_id` PK; `failures` | replaces `verify_doubt`; any old rows become one failure each |
| `removals` | `id`; `user_hash`; `user_enc`; `group_id`; `cause`; `occurred_at` | |
| `blacklist` | `id`; `user_hash` unique; `user_enc`; `reason_enc`; `added_at` | duplicate old rows merge; nothing reads it yet |
| `cleanup` | `id`; `group_id`; `message_id`; `created_at`; `lifetime_seconds` | |

Defaults for new groups match today's (`verifyannounce` on, 30 minute verify
time, 30 hour media delay, other filters off), and every text column has an
explicit default. Times stay as whole seconds since 1970. Names given to
columns here are final once approved.

## Encryption

- Two secrets, `XEB_ENCRYPTION_KEY` and `XEB_HASH_KEY`: random, 32 bytes or more.
- Encrypt: `pgp_sym_encrypt(value, key, 'cipher-algo=aes256, s2k-mode=1')`. The
  fast key setting is acceptable only because keys are random, not passwords;
  short keys are refused at startup.
- Look up: `hmac(value, hash_key, 'sha256')`.
- Startup decrypts a stored check value and stops with a clear message if either
  key is wrong. It never writes under a wrong key.
- Keys are always bound parameters, never part of the SQL text or the logs.
- PostgreSQL runs with statement, duration and parameter logging off.
- The database has no published port. If it is ever on another host, TLS with
  certificate checking is required.

## Settings

`POSTGRES_HOST`, `POSTGRES_PORT`, `POSTGRES_DB`, `POSTGRES_USER`,
`POSTGRES_PASSWORD`, `XEB_DB_USER`, `XEB_DB_PASSWORD`, `XEB_ENCRYPTION_KEY`,
`XEB_HASH_KEY`, from the environment. `POSTGRES_USER` is the database
administrator; the program connects as `XEB_DB_USER`, an ordinary account.
The old `config.ini` file is not carried over. Each later module
adds its own settings, keeping today's names.

## Code Style

```rust
/// The newest verification record for a member of a group, if any.
pub async fn latest(&self, member: UserId, group: GroupId) -> Result<Option<Verification>, StoreError> {
    sqlx::query_as(
        "SELECT id, verified, trusted, verified_at FROM verify
         WHERE user_hash = hmac($1::text, $2, 'sha256') AND group_id = $3
         ORDER BY id DESC LIMIT 1",
    )
    .bind(member.to_string())
    .bind(self.keys.hash())
    .bind(group)
    .fetch_optional(&self.pool)
    .await
    .map_err(StoreError::from)
}
```

`rustfmt` and `clippy` defaults; distinct types for user and group IDs; no
`unwrap` outside tests; SQL only in `store/`; secrets in a type that prints as
`[redacted]`.

## Testing Strategy

- Tests in `app/tests/` run against a real PostgreSQL in Compose; no database mocks.
- Written before the code they cover.
- The parity suite gets its PostgreSQL target. Scenarios needing the bot or pages
  are reported as pending, not passed, until later modules provide them.

## Boundaries

- Always: bound parameters; migrations only add new numbered files once merged;
  a database failure is an error, never an empty result.
- Ask first: schema changes beyond this spec, libraries beyond those listed.
- Never: change the production compose file or volume in this module; commit
  keys, `.env` or dumps; log keys, user IDs in clear text or query parameters.

## Success Criteria

1. `xeb migrate` builds the schema on an empty database, and running it again
   changes nothing.
2. A raw table dump contains no test user ID, blacklist reason or verification
   link ID in clear text.
3. A member can be found by ID, and a verification record by its link ID.
4. A wrong or short key stops startup; nothing is written.
5. After a full test run, the database and program logs contain neither key.
6. A new group gets the same defaults as today.
7. Cyrillic, emoji and accented text read back unchanged.
8. With the database stopped, operations return errors and recover when it returns.
9. `./tests/rust.sh` passes, and `./tests/run.sh` still passes against today's code.

## Out of Scope (Deferred)

- Copying production data: `data-migration`.
- Production compose, backups and key backup: `cutover`.
- Changing keys after the fact.
- Compile-time checked queries: worth revisiting once the schema settles.

## Open Questions

None.
