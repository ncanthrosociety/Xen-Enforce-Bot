# Spec: data-migration - V1

Module `data-migration` of [capability-map.md](capability-map.md). Depends on
`data-store`. Status: approved.

## Objective

Copy every existing record from MySQL into PostgreSQL, once, with proof that
nothing was lost or changed beyond what is listed here.

## Tech Stack

A subcommand of the Rust program, using `sqlx` with its MySQL driver (added for
this command only, and removed after the switch).

## Commands

```
xeb migrate-from-mysql --dry-run    read, convert and report; write nothing
xeb migrate-from-mysql              copy, then verify
```

## Project Structure

```
app/src/import/                     one file per table, plus verification
app/tests/import.rs
tests/fixtures/mysql_edge_rows.sql  invented rows covering the awkward cases
```

## Behaviour

- Reads MySQL only. Source settings: the existing `MySQLHost`, `MySQLUser`,
  `MySQLPassword` and `MySQLDatabase`.
- Requires an empty, migrated target and both keys; otherwise refuses.
- Writes in a single transaction: it either completes or leaves nothing.
- Text is read as `utf8mb4`, whatever the column's encoding. Text already stored
  damaged (such as `??????`) is copied as it is.

### Conversions

| Source | Result |
|--------|--------|
| `configs` | `smartdetect` and `verifymode` dropped; empty flags become today's defaults; `max_attempts` empty |
| `verify` | User ID encrypted and hashed; link ID hashed, so issued links keep working; `muted` set for unverified members of groups with `verifymute` on |
| `verify`, still unverified | **Fresh timer:** expires one verify period after the copy |
| `verify_doubt` | One failure per member and group in `verify_attempts` |
| `removals`, `cleanup` | All rows; user IDs encrypted and hashed |
| `blacklist` | One row per user; reasons of duplicates joined |
| Record IDs | Kept; counters continue after the highest |

### Awkward data

- Text PostgreSQL cannot hold (a NUL character): stop and name the table and row
  number.
- `verify` rows with no user or group: they can never be acted on. Skip them,
  and list each in the report.

### Verification

After writing, and before committing: row counts per table, and every value read
back, decrypted and compared with the source. Any unexplained difference aborts.

### Report

Counts and row numbers only: no user IDs, text or keys.

## Code Style

```rust
/// What happened to one table. The totals must account for every source row.
pub struct TableReport {
    pub read: u64,
    pub written: u64,
    pub merged: u64,
    pub skipped: Vec<RowNumber>,
}
```

## Testing Strategy

- Source seeded from the repository's MySQL schema plus invented edge rows:
  Cyrillic, emoji, accents in each encoding, empty and missing values, duplicates,
  doubt and blacklist rows, an expired pending member.
- A link issued by the current bot verifies after the copy.
- A rehearsal on a copy of production data, on the server (see `cutover`).

## Boundaries

- Always: dry run first; account for every source row.
- Ask first: skipping or altering any data not listed above.
- Never: write to MySQL; copy production data off the server; commit dumps.

## Success Criteria

1. On the test data, `read = written + merged + skipped` for every table.
2. Every text value reads back identical.
3. A forced failure part way leaves the target empty.
4. A second run refuses.
5. A dry run changes nothing and reports the same counts.
6. Pending members are not removed by the first expiry check after the switch.

## Out of Scope (Deferred)

- Copying back from PostgreSQL to MySQL.
- Repairing text already damaged.
- Copying while the old bot runs.

## Open Questions

None.
