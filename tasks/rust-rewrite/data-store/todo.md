# Todo: data-store

See [plan.md](plan.md). Paths are relative to the repository root. Tests are
written before the code they cover. Every task ends with `./tests/rust.sh` and
`./tests/run.sh` passing. The production compose file is not touched.

## Phase 1: Skeleton

- [ ] **T1: Program skeleton and test command** (M; depends: parity-suite)
  - Acceptance:
    - `xeb` builds in Docker with `serve`, `migrate` and `check` listed in help; unfinished ones exit with a clear message.
    - `./tests/rust.sh` runs format check, `clippy -D warnings` and tests in a container.
    - Rust version, image tags and `sqlx` features are confirmed and locked.
  - Verify: `docker build ./app`; `./tests/rust.sh`; a deliberate warning fails it.
  - Files: `app/Cargo.toml` (with lock), `app/rust-toolchain.toml`, `app/src/main.rs`, `app/Dockerfile`, `tests/rust.sh`

- [ ] **T2: Settings and secrets** (S; depends: T1)
  - Acceptance:
    - Settings come from the environment; a missing one is named in the error.
    - Keys under 32 bytes are refused.
    - Secrets print as `[redacted]`, including in debug output.
  - Verify: unit tests.
  - Files: `app/src/config.rs`, `app/src/crypto.rs`, `app/tests/config.rs`

## Checkpoint A
- [ ] Builds and tests pass; review

## Phase 2: Schema and encryption

- [ ] **T3: Connection, migrations and group settings** (M; depends: T2)
  - Acceptance:
    - `xeb migrate` builds the schema on an empty database; a second run changes nothing.
    - A new group gets today's defaults; settings can be read and changed.
    - Cyrillic, emoji and accented text read back unchanged.
  - Verify: tests against PostgreSQL.
  - Files: `app/migrations/0001_configs.sql`, `app/src/store/mod.rs`, `app/src/store/configs.rs`, `app/tests/configs.rs`, `tests/rust.sh`

- [ ] **T4: pgcrypto and key check** (M; depends: T3)
  - Acceptance:
    - The extension and key check are created by migration, by an account that is not the administrator.
    - A wrong, swapped or short key stops startup and writes nothing.
    - A missing check value with user data present is refused.
  - Verify: tests for each case; compare the database before and after a refused start.
  - Files: `app/migrations/0002_crypto.sql`, `app/src/crypto.rs`, `app/src/store/keys.rs`, `app/tests/keys.rs`, `app/db-init/01-app-user.sh`

## Checkpoint B
- [ ] Encryption approach confirmed working; review before building on it

## Phase 3: Access

- [ ] **T5: Verification records and attempts** (M; depends: T4)
  - Acceptance:
    - Records can be created, replaced, found by member and by link ID, verified, expired and listed; `muted` is stored.
    - Failure counts can be added, read and reset.
    - Reading 10,000 pending records is timed and reported.
  - Verify: tests; a raw table dump shows no test user ID or link ID.
  - Files: `app/migrations/0003_members.sql`, `app/src/store/verify.rs`, `app/src/store/attempts.rs`, `app/tests/verify.rs`

- [ ] **T6: Removals, ban list and clean-up** (S; depends: T5)
  - Acceptance:
    - Removals are recorded; clean-up entries can be added, listed when due and deleted.
    - Ban list rows can be stored with encrypted reason, one per member.
  - Verify: tests; dump shows no reason or user ID.
  - Files: `app/src/store/removals.rs`, `app/src/store/blacklist.rs`, `app/src/store/cleanup.rs`, `app/tests/records.rs`

## Checkpoint C
- [ ] Success criteria 1-4, 6 and 7 of the spec met; review

## Phase 4: Robustness and parity

- [ ] **T7: Failures and logging** (M; depends: T5)
  - Acceptance:
    - With the database stopped, operations return errors; they work again when it returns.
    - After forced errors, neither program nor database logs contain a key, a user ID or a query parameter.
    - The database runs with the logging settings in the plan and publishes no port.
  - Verify: test script that stops the database and searches both logs.
  - Files: `tests/rust.sh`, `tests/compose.rust.yaml`, `app/src/store/mod.rs`, `app/tests/failures.rs`

- [ ] **T8: Parity target and `xeb check`** (M; depends: T6, T7)
  - Acceptance:
    - `TARGET=rust` implements every target operation against PostgreSQL.
    - Scenarios needing the bot or pages are listed as pending, never as passed.
    - `xeb check` reports settings, database and keys, and exits non-zero on any failure.
  - Verify: `TARGET=rust ./tests/run.sh`; `./tests/run.sh` still passes.
  - Files: `tests/targets/rust.py`, `tests/harness.py`, `tests/run_tests.py`, `tests/compose.rust.yaml`, `app/src/main.rs`

## Checkpoint: Complete
- [ ] Spec success criteria 1-9 met
- [ ] Human review; commit and PR when asked
