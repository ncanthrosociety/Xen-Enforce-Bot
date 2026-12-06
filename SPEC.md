# Spec: Docker Deployment Stabilisation — V1

Status: approved. Hotfix shipped (PR #9, 2026-12-05). Phase 1 of tasks/plan.md
shipped in PR #10 and is deployed; its test group checks passed. Phase 2 is
merged and deployed; its test group checks passed. Phase 3 is
merged (PR #12); muting and removal were confirmed
working in the test group with no code change.
Findings referenced by ID: [docs/AUDIT-docker-stabilisation.md](docs/AUDIT-docker-stabilisation.md)

## Objective

Make the containerised bot reliable for Telegram group administrators: they can
configure it from chat, trust its replies, and new members are always
challenged.

- As an admin, I can set a welcome message and see it used on the next join.
- As an admin, if my message cannot be used, I am told why and the old one stays.
- As an admin, one bad command or message never takes the bot down.

## Assumptions (correct any that are wrong)

1. Docker Compose behind the external `nginx-proxy` stays the deployment model.
2. The Docker database holds live settings, including custom welcome messages,
   for existing groups. All of it must survive.
3. Command names and `%NAME`, `%ACTURL`, `%DURATION` stay as they are.
4. Welcome messages may keep using Telegram HTML formatting.
5. hCaptcha is the primary captcha.
6. Platform upgrades (.NET, database) are a separate, later piece of work.

## Shipped: Hotfix (PR #9)

- New groups get a settings row and load it on the first update; a failed insert
  is logged (part of A1).
- `/xesetmessage@BotName` no longer saves the bot name (A4).
- No database schema change.
- Tested locally against a fake Telegram API, then reported working in the test
  group ("seems to work"). A full CAPTCHA pass has not been confirmed.
- Groups whose saved message starts with the bot name need to set it again.

## Tech Stack

C# on .NET Core 3.1 with NLua 1.4.32, MySql.Data 8.0.20, Newtonsoft.Json 12.0.3;
PHP 8.5.12 FPM; nginx 1.23; Percona XtraDB Cluster 5.7; Docker Compose.

## Commands

```
Start:   docker compose up -d --build
Status:  docker compose ps
Logs:    docker compose logs -f xen-enforce-bot
Build:   docker build ./xen-enforce-bot
Lint:    jb cleanupcode Xen-Enforce-Bot.sln
Test:    none exists yet (see Testing Strategy)
```

## Project Structure

```
xen-enforce-bot/src/        C# bot
xen-enforce-bot/src/xen/    Lua commands and filters
frontend/src/               PHP verification pages
infrastructure/             nginx config, database init scripts
docs/                       Developer docs and audit
tests/                      Proposed: test harness
```

## Code Style

Follow `.editorconfig` and the surrounding code. Check failures and report them
in the log:

```csharp
var resp = apiGetRequest("sendMessage", b);
if (!resp.ok) {
    Helpers.warn($"sendMessage failed for chat {chat.id}: {lastError}");
    return null;
}

return serializer.Deserialize<TGMessage>(resp.result.CreateReader());
```

## Scope

| Priority | Work | Findings |
|----------|------|----------|
| 1 | If a settings row still cannot be created or read, the bot does not continue with empty settings | A1 |
| 1 | Updates waiting during a restart are processed rather than discarded, and an update that crashes the bot cannot cause a restart loop | A2 |
| 1 | Filter and command errors are logged, give a short chat reply with no stack trace, and never kill the process | A2, A9 |
| 1 | Telegram send failures are handled; an unusable custom message falls back so members are still challenged | A3 |
| 2 | `/xesetmessage` requires `%ACTURL`, rejects too-short or invalid HTML messages with a reason, and preserves Cyrillic and emoji (may need a charset change: ask first) | A5, A8 |
| 2 | Commands followed directly by a new line are recognised | A11 |
| 2 | `/xeverify` actually verifies the user and reports failure honestly | A6 |
| 2 | Anonymous admins can run commands, without opening commands to other bots | A7 |
| 2 | Members added by a bot or an anonymous admin are challenged | A12 |
| 2 | Check mute and removal against the real Bot API; fix if broken | A10 |
| 3 | Fix the verification URL in the developer docs | B1 |
| 3 | Database health check in Compose | C3 |

## Delivery

1. **Hotfix:** shipped in PR #9.
2. **PR 1:** everything in the table above, starting with the crash during error
   reporting.
3. **PR 2:** web security and web page fixes, specified separately and kept out
   of git until it ships, because the repository is public.

## Testing Strategy

- A repeatable Compose-based harness in `tests/`: the real bot and database
  against a fake Telegram API. This needs the API base URL to be configurable,
  defaulting to the real one.
- Each Priority 1 and 2 fix gets a scenario that fails before and passes after.
- An HTTP check for the verification URL.
- A manual smoke test in a private Telegram group before release.

## Boundaries

- **Always:** reproduce a bug before fixing it; escape all user input; keep
  secrets out of git and logs.
- **Ask first:** schema or charset changes; new dependencies; changing volumes,
  images or versions; changing command behaviour beyond this spec.
- **Never:** delete or recreate the production database volume; commit `.env` or
  certificates; test against live community groups.

## Success Criteria

Checked items are met in local tests.

- [x] 1. A join as the first update from a new group produces the welcome message
      and a `verify` row.
- [x] 2. `/xesetmessage` as the first update from a new group saves and confirms.
- [x] 3. A forced error in a filter or command leaves the bot running and logs the
      exception.
- [x] 4. `/xesetmessage`, with or without `@BotName`, stores exactly the text typed
      after the command, including when a new line follows it.
- [x] 5. Invalid HTML or a missing `%ACTURL` is rejected with a reason; the previous
      message is unchanged.
- [x] 6. A message with emoji and Cyrillic text round-trips unchanged.
- [x] 7. An already-stored bad message still results in each new member receiving a
      challenge.
- [x] 8. After `/xeverify`, the user's row is verified and they are not removed at
      expiry.
- [x] 9. An anonymous admin can set the welcome message.
- [x] 10. The URL in the docs reaches the captcha page, and a real captcha completes
      verification.
- [x] 11. Existing group settings are intact after upgrading.
- [x] 12. In the test group, the owner and an admin each send the reported command
      and get a reply.
- [x] 13. A command sent while the bot restarts is processed once it is back.

- [x] 14. A person added by an anonymous admin or another bot is challenged.

## Out of Scope (Deferred)

- .NET, Percona/MySQL and nginx upgrades (C1): large enough for their own spec.
- Further hardening: tracked with the second PR.
- Schema migration tooling (C4): not needed unless V1 changes the schema.
- CI pipeline (C7): after the test harness exists.

## Root Cause of the Reported Failure (fixed)

Production's `configs.verifyask` has no default, and the database runs in strict
mode. The insert for a new group omitted it and failed with error 1364. The bot
ignored the failure, continued with empty settings, then crashed while reporting
the resulting exception. The hotfix removes the failing insert; the crash during
error reporting (A2) remains.

## Open Questions

1. A join that arrives while the database is down is acknowledged and then
   skipped, so that member is never challenged. Should such joins be retried?
