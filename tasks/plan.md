# Implementation Plan: Docker Deployment Stabilisation (PR 1 scope)

Source spec: [SPEC.md](../SPEC.md). Finding IDs: [audit](../docs/AUDIT-docker-stabilisation.md).
Task list: [todo.md](todo.md).

## Overview

Finish the stabilisation work left after the hotfix (PR #9): stop errors from
killing the bot, stop restarts from losing work, then fix the admin commands.
Web security work (the second spec PR) is not part of this plan.

## Dependency Graph

```
T1 test harness
 └─ T2 error reporting no longer crashes
     ├─ T3 send failures / bad welcome message
     ├─ T4 database failures
     └─ T5 updates survive a restart        (needs T2 so bad updates cannot loop)
          ── checkpoint A ──
T1 ─┬─ T6 new line after commands ─ T7 welcome message validation (also needs T3)
    ├─ T8 Cyrillic and emoji
    ├─ T9 /xeverify
    └─ T10 anonymous admins
          ── checkpoint B ──
T11 real Telegram mute/removal check   (needs T3; manual, test group)
T12 database health check              (independent)
T13 developer docs URL                 (independent)
          ── checkpoint C ──
```

## Architecture Decisions

Items marked **(confirm)** change behaviour or add something the spec says to ask about.

1. **Test harness before fixes.** Real bot and database in Compose, with a fake
   Telegram API written in standard-library Python. **(approved: Python test image,
   and a new optional `TGAPIBase` setting that defaults to the real API.)**
2. **Harness uses a production-shaped `configs` table** (no default on the text
   columns). A freshly initialised table hid the last production bug.
3. **Errors go to the container log in full; chat gets one short line** with a
   reference tag, using the existing `basic/commands/commandError` string.
4. **If settings cannot be read, skip that update and log it** rather than guess.
5. **At most once processing.** Each update is acknowledged to Telegram before it
   is handled, so an update that kills the bot is not redelivered forever. Cost:
   one extra API call per update, and a crashing update is lost.
6. **After a restart (approved):** process all pending joins, whatever their age,
   and ignore other messages older than 5 minutes. A late challenge starts a new
   timer, so nobody is removed for the bot's downtime.
7. **Welcome message validation (approved):** before saving, send the message to
   the chat as a preview using HTML mode. If Telegram rejects it, nothing is saved.
   This lets Telegram be the judge of valid HTML.
8. **A challenge that cannot be delivered at all creates no `verify` row**, so
   nobody is removed without having received a link.

## Task List

### Phase 1: Stability
- [x] Task 1: Test harness
- [x] Task 2: Errors no longer crash the bot
- [x] Task 3: Unusable welcome messages still challenge members
- [x] Task 4: Database failures are visible and safe
- [x] Task 5: Updates survive a restart

### Checkpoint A: Stability

### Phase 2: Admin commands
- [x] Task 6: Commands work when followed by a new line
- [x] Task 7: `/xesetmessage` rejects unusable messages
- [x] Task 8: Cyrillic and emoji are preserved
- [x] Task 9: `/xeverify` works
- [x] Task 10: Anonymous admins can run commands
- [x] Task 14: Members added by a bot or anonymous admin are challenged (added during Phase 2)

### Checkpoint B: Commands

### Phase 3: Platform and docs
- [x] Task 11: Mute and removal against real Telegram
- [x] Task 12: Database health check
- [x] Task 13: Developer docs URL

### Checkpoint C: Complete

## Delivery

The spec describes one PR. I recommend **one PR per phase** instead: Phase 1 is
the urgent part and can ship without waiting for the rest.

## Success Criteria Coverage

| Spec criterion | Task |
|----------------|------|
| 1 join first from new group | 1 |
| 2 first-message `/xesetmessage` (done) | 1 keeps it covered |
| 3 forced error | 2 |
| 4 exact stored text | 6 |
| 5 invalid message rejected | 7 |
| 6 emoji and Cyrillic | 8 |
| 7 stored bad message | 3 |
| 8 `/xeverify` | 9 |
| 9 anonymous admin | 10 |
| 10 docs URL and real captcha | 13, checkpoint C |
| 11 settings intact | checkpoint C |
| 12 owner and admin get replies | checkpoint B |
| 13 command during restart | 5 |

## Risks and Mitigations

| Risk | Impact | Mitigation |
|------|--------|------------|
| The exact segfault trigger is not isolated | High | Task 2 starts by isolating it; its test fails until the process survives |
| Changing the connection charset affects existing messages | High | Task 8 tests existing accented text before and after; back up the database before deploying |
| Compose health check recreates the database container | High | Back up first; deploy in a quiet period; volume is not changed |
| Fake API differs from real Telegram | Medium | Manual test group smoke test at each checkpoint |
| Processing old updates acts on stale commands | Medium | Age limit in decision 6 |
| New Lua or language files are missed by the build | Low | Add them to `Xen-Enforce-Bot.csproj`, which lists files individually |
| .NET Core 3.1 is out of support | Medium | Accepted for this plan; separate spec |

## Parallelization

Tasks 8, 9, 12 and 13 are independent once Task 1 exists. Tasks 2 to 5, and 6
with 7, touch shared files and should run in order.

## Open Questions

1. Approve decisions 1, 6 and 7?
2. One PR per phase, or a single PR?
3. Should `tasks/`, `SPEC.md` and the audit be committed? The audit and plan
   describe bugs that are still open in a public repository.
