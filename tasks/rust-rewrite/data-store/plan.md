# Implementation Plan: data-store

Source spec: [spec/SPEC-data-store.md](../../../spec/SPEC-data-store.md).
Task list: [todo.md](todo.md). Status: approved.

## Overview

Create the Rust program `xeb` in `app/`, its PostgreSQL schema with `pgcrypto`,
typed access to every table, and the parity suite's PostgreSQL target. Nothing in
production changes.

## Preconditions for implementation

PR #14 is merged and `parity-suite` is complete. Branch `rewrite/data-store`.

## Facts checked while planning (5 December 2026)

| Item | Finding | Source |
|------|---------|--------|
| PostgreSQL 18 | Latest minor 18.7; 19.0 released 19 November 2026 | postgresql.org versioning page |
| Docker image | Tag `18.7-alpine`. From 18, mount the volume at `/var/lib/postgresql`, **not** `.../data` | official image documentation |
| Init scripts | Run only on an empty data directory; the temporary server does not listen on TCP | same |
| `sqlx` | 0.9.1; needs Rust 1.94 or later; queries must be fixed strings | `sqlx` changelog |
| `pgcrypto` | `s2k-mode` 1 is "salted, fixed iterations". Keys reach the server in clear unless the connection is local or uses TLS, and the database administrator must be trusted | PostgreSQL 18 documentation |
| Rust | Latest appears to be 1.100.1 (seen only as the target of the release page's redirect) | blog.rust-lang.org |

**To confirm in T1:** the Rust version and image tag, and the exact `sqlx`
feature names for the runtime, PostgreSQL and TLS.

## Dependency Graph

```
T1 program skeleton and test command
 └─ T2 settings and secrets
     └─ T3 connection, migrations, group settings table
         └─ T4 pgcrypto and key check          (riskiest idea, early)
             ├─ T5 verification records and attempts
             ├─ T6 removals, ban list, clean-up
             └─ T7 failures and logging        (after T5)
                  └─ T8 parity target and `xeb check`
```

## Decisions

1. **Schema in three migrations:** `0001_configs`, `0002_crypto` (extension and
   key check), `0003_members` (all tables holding user data and `cleanup`).
   Frozen once merged.
2. **Key check:** `xeb migrate` writes it only into a database holding no user
   data. If it is missing while user data exists, startup refuses.
3. **Database logging** is set on the server's command line: `log_statement=none`,
   `log_min_duration_statement=-1`, `log_parameter_max_length_on_error=0`,
   `log_error_verbosity=terse`.
4. **Two database accounts (approved):** an init script creates an ordinary
   account for the program (`XEB_DB_USER`, `XEB_DB_PASSWORD`), so it cannot
   change those logging settings.
5. **Network:** the database is reachable only on the private Compose network,
   without TLS, as the spec allows. Anyone able to read that network already
   controls the host.
6. **Readiness check:** `pg_isready` over TCP, so first-time setup does not count
   as ready.
7. **Tests** run in a Rust container against a real PostgreSQL, each in its own
   database. Test keys are fixed, obviously fake values.

## Phases

1. **Skeleton** (T1-T2)
2. **Schema and encryption** (T3-T4)
3. **Access** (T5-T6)
4. **Robustness and parity** (T7-T8)

## Risks and Mitigations

| Risk | Impact | Mitigation |
|------|--------|------------|
| Encryption is too slow when many records are read | Medium | T5 times reading 10,000 records; lookups use the hash index |
| A key or user ID appears in a log through an error message | High | T7 searches program and database logs after forced errors |
| Encrypted columns make the parity target awkward | Medium | The target decrypts with the test keys, through `psql` |
| Library versions or feature names differ from expectations | Low | Confirm and lock in T1 |
| Builds need to download crates | Low | Docker caches dependencies in their own layer |

## Open Questions

None.
