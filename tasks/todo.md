# Todo: Docker Deployment Stabilisation

See [plan.md](plan.md). Paths are relative to the repository root; `src/` means
`xen-enforce-bot/src/`.

Every task: write the failing scenario first, then fix. Build with
`docker build ./xen-enforce-bot`. `./tests/run.sh` is created by Task 1.

## Phase 1: Stability

- [x] **Task 1: Test harness** (M, depends: none)
  - Acceptance:
    - One command runs the real bot and database against a fake Telegram API and exits non-zero on failure.
    - `TGAPIBase` is optional and defaults to the real API.
    - Scenarios pass for a join, and for `/xesetmessage`, each as the first update from a new group, on a production-shaped table.
  - Verify: `./tests/run.sh` passes; reverting the PR #9 insert fix makes it fail.
  - Files: `tests/run.sh`, `tests/compose.yaml`, `tests/fake_telegram.py`, `src/Telegram.cs`, `src/root.cs`

- [x] **Task 2: Errors no longer crash the bot** (M, depends: 1)
  - Acceptance:
    - The crashing call in the error-report path is identified and removed.
    - A forced error in a filter and in a command leaves the process running.
    - The log shows the full exception; chat shows one short line with no stack trace.
  - Verify: forced-error scenarios; restart count stays 0.
  - Files: `src/xen/commands.lua`, `src/xen/filtersystem.lua`, `src/botRoot.cs`, `tests/`

- [x] **Task 3: Unusable welcome messages still challenge members** (S, depends: 2)
  - Acceptance:
    - A rejected send returns null and logs the reason, without throwing.
    - A stored bad message falls back to plain text, then to the default welcome; a `verify` row is created.
    - If nothing can be delivered, no `verify` row is created and the log says so.
  - Verify: scenarios with the fake API rejecting HTML, and rejecting all sends.
  - Files: `src/Telegram.cs`, `src/Verify.cs`, `tests/`

- [x] **Task 4: Database failures are visible and safe** (M, depends: 2)
  - Acceptance:
    - A failed query logs the database error to the container log.
    - An update whose settings cannot be read or created is skipped, not processed with empty settings.
    - With the database stopped and restarted, the bot stays up and recovers.
  - Verify: scenarios for a failing insert and a database outage.
  - Files: `src/SQL.cs`, `src/GroupConfiguration.cs`, `src/Verify.cs`, `src/botRoot.cs`, `tests/`

- [x] **Task 5: Updates survive a restart** (S, depends: 2; confirm plan decision 6)
  - Acceptance:
    - Pending joins are processed after a restart; other messages only if under 5 minutes old.
    - Each update is acknowledged before handling, so a crashing update is not redelivered.
  - Verify: scenarios queue a join, a fresh command and an old command while the bot is stopped; kill the bot mid-update and check there is no loop.
  - Files: `src/botRoot.cs`, `src/Telegram.cs`, `tests/`

### Checkpoint A: Stability
- [x] `./tests/run.sh` passes and the image builds
- [x] Test group: join, set message, restart during a command
- [x] Review with a human; open PR against `ncanthrosociety:master` (PR #10, deployed)

## Phase 2: Admin commands

- [x] **Task 6: Commands work when followed by a new line** (XS, depends: 1)
  - Acceptance:
    - A command followed by a new line runs, with and without `@BotName`.
    - The stored welcome message equals the typed text, including line breaks.
    - Other commands still parse their arguments.
  - Verify: scenarios for each command form.
  - Files: `src/xen/commands.lua`, `src/xen/commands/setmessage.lua`, `tests/`

- [x] **Task 7: `/xesetmessage` rejects unusable messages** (M, depends: 3, 6; confirm plan decision 7)
  - Acceptance:
    - Missing `%ACTURL`, too short, or rejected HTML each get a specific reason.
    - In every rejected case the previous message is unchanged.
    - Success is confirmed only after the database update succeeds.
  - Verify: one scenario per rejection and one success.
  - Files: `src/xen/commands/setmessage.lua`, `src/GroupConfiguration.cs`, `src/languages/ql/en-us.ql`, `README.md`, `tests/`

- [x] **Task 8: Cyrillic and emoji are preserved** (S, depends: 1; ask before any schema change)
  - Acceptance:
    - A message with Cyrillic and emoji is stored and sent unchanged.
    - Existing accented messages read the same before and after.
  - Verify: round-trip scenario on a production-shaped table, with pre-seeded rows.
  - Files: `src/SQL.cs`, `tests/`

- [x] **Task 9: `/xeverify` works** (S, depends: 1)
  - Acceptance:
    - Replying to a member's message or join message marks that member verified and trusted; they are not removed at expiry.
    - With nothing to verify, or on a database error, the reply says so.
  - Verify: scenarios including a join added by another user, and expiry after verification.
  - Files: `src/Verify.cs`, `src/xen/commands/verify.lua`, `src/languages/ql/en-us.ql`, `README.md`, `tests/`

- [x] **Task 10: Anonymous admins can run commands** (S, depends: 1)
  - Acceptance:
    - A command sent as the group itself (`sender_chat` equals the chat) runs as admin.
    - Other bots, linked channels and other senders are still refused or ignored.
    - Verification filters are not applied to anonymous admin messages.
  - Verify: scenarios for anonymous admin, another bot and a channel sender.
  - Files: `src/tgtypes.cs`, `src/botRoot.cs`, `tests/`

- [x] **Task 14: Members added by a bot or anonymous admin are challenged** (S, depends: 10)
  - Acceptance:
    - A person added by an anonymous admin or another bot gets the welcome and a `verify` row.
    - Added bots are not challenged; other messages from bots are still ignored.
    - The bot introduces itself when added anonymously.
  - Verify: one scenario for each.
  - Files: `src/botRoot.cs`, `tests/`

### Checkpoint B: Commands
- [x] `./tests/run.sh` passes and the image builds
- [x] Test group: owner, admin and anonymous admin each set a message and get a reply
- [x] Test group: a spare account added by an anonymous admin is challenged
- [x] Review with a human; open PR (PR merged and deployed)

## Phase 3: Platform and docs

- [x] **Task 11: Mute and removal against real Telegram** (S, depends: 3; needs the test group)
  - Acceptance:
    - `verifymute` mutes on join and unmutes after verification.
    - An unverified member is removed at expiry and can rejoin as intended.
    - Any failing call is updated to match the current Bot API documentation.
  - Verify: manual test in the test group with a spare account; log shows API errors.
  - Files: `src/Telegram.cs`, `src/xen/filters/verifymute.lua`, `tests/`

- [x] **Task 12: Database health check** (XS, depends: none)
  - Acceptance:
    - The bot and PHP start only after the database accepts connections.
    - Existing data is unchanged after `docker compose up -d`.
  - Verify: cold start with no bot restarts; row counts match before and after.
  - Files: `docker-compose.yaml`

- [x] **Task 13: Developer docs URL** (XS, depends: none)
  - Acceptance:
    - `docs/DEVELOPMENT.md` gives `https://${DOMAIN}/?actid=%s`, matching `.env.example`.
  - Verify: request that path through the local nginx and PHP; expect the captcha page.
  - Files: `docs/DEVELOPMENT.md`

### Checkpoint C: Complete
- [ ] Database backed up before deploying
- [x] A real captcha completes verification in the test group
- [x] Existing group settings intact after upgrade
- [x] All spec success criteria checked; `SPEC.md` updated
- [x] Review with a human (Phase 3 merged as PR #12; maintainer approved)
