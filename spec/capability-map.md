# Capability Map: Rewrite Xen Enforce Bot in Rust

Status: **approved** (modules, order, encrypted columns, one program, renamed
columns, this repository, quirk fixes Q1-Q8). One item open: see the end.
Separate from `SPEC.md` (the Docker stabilisation), which stays as it is.

## Objective

Replace the C#, Lua and PHP code with one Rust codebase that does everything the
bot does today, and move the data from Percona (MySQL) to PostgreSQL, so
maintainers have one language, one build and fewer, supported parts. Users are Telegram group admins, joining members, and whoever deploys it.

## What exists today

| Part | Size | Does |
|------|------|------|
| C# (.NET Core 3.1, out of support) | ~1,590 lines | Telegram calls, polling, settings, database, verification, cleanup, translations |
| Lua (through NLua) | ~660 lines | Event hooks, 9 admin commands, 8 join and message filters |
| PHP 8.5 | ~360 lines | Verification page and CAPTCHA handling |
| Data | 6 tables | Percona XtraDB 5.7 (also past end of life), encrypted tables, mixed text encodings |
| Translations | 6 languages | `.ql` files |
| Services | 4 | nginx, php-fpm, bot, database |

## Feasibility

**Practical, and small as rewrites go:** about 2,600 lines of source. My estimate
is a similar amount of Rust, plus more tests. The work is mostly in matching
behaviour and in moving the data without loss, not in difficulty.

What helps: the 44 integration scenarios drive the bot and pages from outside,
through a fake Telegram, a fake CAPTCHA service and a real database. Most can
judge the Rust version unchanged.

What hurts: **most moderation features have no scenario** (attack mode, most
filters, expiry announcements, cleanup, several commands). "Same functionality"
cannot be shown until they do.

## Target shape

```
Today:   nginx-proxy ── nginx (files + PHP) ── php-fpm ──┐
                                        bot (C# + Lua) ──┴── database

Target:  nginx-proxy ── nginx (reverse proxy only) ── app (Rust: bot + web) ── PostgreSQL
```

- One Rust program in one container replaces the bot and php-fpm: four services
  become three.
- **nginx stays** (decided), as the service exposed to the external
  `nginx-proxy`, which keeps handling TLS. It only forwards requests: no static
  files, no PHP, no mounted frontend directory.
- The app serves the verification page. Its stylesheets and logo are built into
  the app **(assumption 8)**; the unused landing page, `css/` and `public/` are
  deleted.
- Existing link forms (`/?actid=` and `/verify/index.php?actid=`) keep working.
- **PostgreSQL replaces Percona** (decided). All existing data is carried over.
- Same verification links and welcome-message placeholders. Database settings in
  `.env` get new PostgreSQL names; the others keep theirs.
- Commands and filters become Rust modules. Editing behaviour then needs a
  rebuild; it effectively does today, as the scripts are built into the image.

Candidate libraries, to be confirmed in module specs: `tokio`, `axum` (web),
`sqlx` (database and schema migrations), `reqwest` (HTTP), `askama` (HTML). For Telegram I lean to a
small client of our own: the bot uses 8 API methods. `teloxide` and
`frankenstein` are the library alternatives.

## Database move

| Today (MySQL) | In PostgreSQL |
|---------------|---------------|
| Columns named `user`, `group`, `when` (reserved words) | Renamed, for example `user_id`, `group_id` (approved) |
| `tinyint(1)` flags | `boolean` |
| `utf8`, `utf16`, `utf32`, `utf8mb4` columns | UTF-8 throughout |
| Auto-increment IDs | Identity columns, continuing from the old values |
| Whole tables encrypted by Percona | Selected columns encrypted with `pgcrypto` (decided, see below) |
| Schema created once by an init script | Versioned migrations applied by the app |

Data is copied by a one-off command in the Rust program that reads MySQL and
writes PostgreSQL, so conversions are tested like other code. It reports row counts and
compares contents. The old database volume is left untouched.

## Encryption with pgcrypto (approved)

`pgcrypto` encrypts individual values, not whole tables, so the columns have to
be chosen. The key lives in `.env`, outside the database volume.

| Data | Treatment |
|------|--------------------------|
| User IDs (`verify`, `removals`, `blacklist`; failure counts keep only the hash) | Encrypted with `pgp_sym_encrypt`, plus a keyed hash (`hmac`) column for lookups |
| Verification link IDs | Keyed hash only; the app never needs to read them back. Links already sent keep working |
| `blacklist.why` | Encrypted |
| Group IDs, group settings, welcome messages, times, flags, message IDs | Plain: needed for lookups, or visible in the group anyway |

**Protects:** a stolen database volume or dump, as long as the key is not with it.
**Does not protect:** against someone who controls the running server, the app or
the database administrator account, since the key reaches the database in each
query. Group IDs and timings stay readable.

**Consequences:** losing the key loses the encrypted data, so it needs its own
backup, kept apart from database backups. The app and database must keep
statement and parameter logging off. Changing the key later is a separate task.

## Modules

| Module id | Responsibility | Depends on | Size |
|-----------|----------------|------------|------|
| parity-suite | Scenarios for every current behaviour, passing on today's code; no language- or database-specific assumptions | — | M |
| data-store | Rust workspace, configuration, PostgreSQL schema, migrations, `pgcrypto` and database access | parity-suite | M |
| web-verify | Verification pages and CAPTCHA; nginx as reverse proxy | data-store | S |
| bot-core | Telegram client, polling, restart rules, group settings, translations, error handling | data-store | M |
| verification | Challenges, welcome messages, expiry and removal, announcements, cleanup, `/xeverify` | bot-core | M |
| moderation | Remaining commands and all filters | verification | M |
| data-migration | One-off copy from MySQL to PostgreSQL, with verification | data-store | M |
| cutover | Deployment, rehearsal on a copy of production, rollback, backups, delete old code, docs | all | M |

Build order: parity-suite → data-store → web-verify, bot-core → verification →
moderation → data-migration → cutover

**Releases: one switch.** The C# bot cannot
use PostgreSQL, so shipping the Rust pages first would mean writing a temporary
MySQL layer and then discarding it. Instead: rehearse on a copy, then stop the
old stack, copy the data and start the new one in a maintenance window, which
may take as long as needed.

**Rollback:** start the old images on the untouched MySQL volume. Anything
changed after the switch (settings, new verifications) would be lost, so decide
within the first hours.

## Behaviour to keep or fix

Found while reading the code. "Same functionality" needs a decision on each; I
propose keeping behaviour unless marked **fix**.

| # | Current behaviour | Proposal |
|---|-------------------|----------|
| Q1 | If Telegram cannot report a member's profile photos, `kicknoicons` treats it as none and removes them | **fix** (approved): do not remove |
| Q2 | Verification expiry asks for a ban ending "now", which Telegram documents as permanent. Needs confirming on real Telegram | **change** (approved): temporary by default; admins may set a limit (see "Verification attempts") |
| Q3 | `phraseban` has hard-coded phrases, including what appears to be a private person's details, and its reply claims a global blacklist that does not exist | **fix**: phrases from a local file; honest reply; never copy the current list |
| Q4 | `kickblacklisted` and `smartdetect` can be switched on but do nothing | `kickblacklisted` unchanged (ban list in backlog); `smartdetect` **removed** (decided) |
| Q5 | The "doubt" removal path is never called; `verify_doubt` and `blacklist` are effectively unused | still copy the tables' data; the doubt code depends on the open item |
| Q6 | `/xeinvalidate` replies with a developer message | keep |
| Q7 | The number commands accept negative and fractional values | **fix**: reject with the existing "don't understand" reply |
| Q8 | The bot asks Telegram for updates in a tight loop | **fix**: long polling |
| Q9 | `kickunverifiedmedia` treats `.com` as a pattern, so unverified members are removed for words such as "welcome" | **fix** (approved) |
| Q10 | With `kickunverifiedmedia` on, `mediadelay` never applies to verified members | **fix** (approved) |
| Q11 | `@BotName` after a command must match the bot's name in the same letter case | **fix** (approved) |
| Q12 | Member names were inserted into HTML messages unescaped, so a name could add links or formatting to the bot's messages | **fixed** in the current code (PR #14); the rewrite keeps the fix |
| Q13 | Attack mode leaves the join message, though the README says it deletes it | **fix** (approved) |
| Q14 | Switching `verifymute` off leaves already muted members muted for good | **fix** (approved) |

## Verification attempts (new, approved)

Admins may set how many attempts a member gets before a permanent ban. With
nothing set, every failure is temporary: the member can rejoin after 2 minutes.

Details (approved), to be fixed in the `verification` spec:

- Command `/xesetmaxattempts <number>`; `0` removes the limit.
- With a limit of 3, the first and second failures are temporary and the third
  is permanent.
- An attempt fails when the verification time runs out. Other removals do not count.
- Counted per member per group; passing or `/xeverify` resets the count.
- Replaces the unused "doubt" code; needs a new group setting and a failure
  count, with user IDs protected as above.

## Filter names with no effect

`kickblacklisted` can still be switched on and does nothing, as today; the ban
list is in the backlog. `smartdetect` is removed: its column is not copied, and
the name is refused like any unknown filter.

## Assumptions

1. The goal is parity and simplicity. The one new feature is the attempt limit.
2. Every row is carried over, including history in `removals`.
3. The `.ql` translation files are kept in their current format.
4. Nobody relies on adding their own Lua scripts to a deployment.
5. reCAPTCHA is kept for now, offered only when its keys are set, as today. No feature is removed.
6. Nobody else deploys this repository in a way that must keep working.
7. Rust is built inside Docker; it is not installed on this machine.
8. "No static files" means nginx serves none. The verification page keeps its
   current look, with the app providing what it needs.

## Boundaries (inherited by every module)

- Always: a scenario passes on the old code before the Rust version must pass it;
  parameterised queries; keep the verification page protections.
- Ask first: schema changes beyond the tables above, dropping data or a feature,
  new services.
- Never: run two bots on the production token; delete or alter the production
  MySQL volume before you confirm the switch is final; test against live
  community groups; commit secrets, keys or database dumps; log the encryption key.

## Risks

| Risk | Mitigation |
|------|------------|
| Untested behaviour is lost | `parity-suite` comes first |
| Text is damaged in the encoding conversion | Compare every text value after copying; rehearse on a copy of production |
| Production data PostgreSQL rejects (for example NUL characters) | The copy command stops and reports the row; found in rehearsal |
| Encryption key lost or wrong | Startup fails with a clear message; key backed up and restore rehearsed |
| Key appears in database or app logs | Bound parameters only; a scenario searches the logs for it |
| Rehearsal copy exposes member data | Keep it on the server; delete it afterwards |
| One large switch hides several faults | Full scenario suite, rehearsal, test group check, rollback |
| Fake services differ from the real ones | Test group check before each release |
| Fixes keep landing in the old code during the rewrite | Each fix gets a scenario, which the Rust version must also pass |
| The unmerged verification page branch is left behind | Merge it before starting; the rewrite builds on it |

## Out of Scope (Deferred)

- **Backlog: bot-wide ban list (`kickblacklisted`).** Admins managing it from a
  chat, with the acting admin's name recorded. Deferred for its complexity: the
  bot serves communities beyond the maintainers', so who may ban across all of
  them needs its own design. Existing `blacklist` rows are still copied.

- **Backlog: managing blocked phrases** without touching the server or code. A
  file on the server serves until then.
- Webhooks, an admin web interface, and filters or commands beyond this map.

## Open Questions

None for the map. Work starts only after the verification page branch is merged.
Module specs are written before planning.
