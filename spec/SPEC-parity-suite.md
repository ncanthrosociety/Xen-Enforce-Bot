# Spec: parity-suite - V1

Module `parity-suite` of [capability-map.md](capability-map.md). Status: approved. Work starts after the verification page branch is merged.

## Objective

A test suite that states what the bot does today, passes on today's C#, Lua and
PHP, and can later judge the Rust and PostgreSQL version without being rewritten.
No product code changes in this module.
All work starts from a `master` that includes that merge.

## Tech Stack

The existing harness: Python standard library, `openssl`, Docker Compose, a fake Telegram
and CAPTCHA service, the real bot, web pages and database. No new dependencies.

## Commands

```
All:        ./tests/run.sh
Filtered:   ./tests/run.sh <name part>
Keep stack: KEEP=1 ./tests/run.sh
Target:     TARGET=legacy ./tests/run.sh   (default; "rust" arrives with data-store)
```

## Project Structure

```
tests/run_tests.py        runner and shared helpers
tests/scenarios/          one file per area: commands, join filters, message
                          filters, verification, web
tests/targets/legacy.py   everything specific to today's stack: MySQL queries,
                          how to force an error, log wording
tests/fake_telegram.py    fake Telegram and CAPTCHA services
```

## Code Style

Scenarios speak about behaviour. Database details stay behind the target.

```python
def test_attack_mode_removes_new_member():
    prepare(settings={"attackmode": True})
    push(join())
    expect_sent("Alice")
    kick = expect_call("kickChatMember", user_id=ALICE["id"])
    assert lasts_about(kick, seconds=360)
    assert store.removal_causes(ALICE) == ["ATTACKMODEON"]
```

## Testing Strategy

Each scenario is added while passing on today's code. To show it can fail, it is
run once against a deliberately broken copy or a reversed setting.

**Fixed quirks** (Q1-Q4, Q7-Q11, Q13, Q14, and changed behaviour listed in the plan) are written as
pairs: what legacy does, and what the new version must do. Each is labelled with
its number, so every intended difference is listed in one place.

### Coverage to add

| Area | Behaviour to pin down |
|------|-----------------------|
| Commands | Enable and disable filter: no argument, unknown name, any letter case; attack mode on and off; verify time and media time: missing, not a number, accepted; language: unknown, changed and replied in the new language; `/xeinvalidate`; `/xesetmessage` and `/xeverify` without what they need; non-admins refused; unknown commands ignored |
| Join filters | Order and stopping: attack mode, no handle, no profile photo, mute then challenge; each removal's reply, recorded cause, ban length and clean-up |
| Message filters | Muted members' messages deleted; early media and links; media delay before verification, during the delay, after it, and for trusted members; phrase ban |
| Verification | Expiry removes, records, deletes both messages, announces only if enabled; success deletes messages, keeps the join message if asked, unmutes, uses a custom success message with `%NAME`; clean-up of temporary replies; rejoining replaces the old record |
| Settings | New group defaults; each placeholder in a custom welcome |
| Translations | Each of the 6 languages loads; missing text falls back to English |

The fake Telegram needs: members who are not admins, members with no photo or a
failing photo lookup, and a way to inspect restrictions and bans. Tests move
expiry times in the database instead of waiting minutes.

### Existing scenarios to make neutral

- Forced-error scenarios depend on an extra Lua file and a .NET message.
- The certificate check reads PHP source. Replace it with a behaviour scenario
  that both versions must pass: the fake CAPTCHA service also listens over HTTPS
  with an untrusted certificate, a submission pointed at it must not verify the
  member, and the service must see the connection but no request. Covers both
  CAPTCHA providers. The certificate is generated at run time with `openssl`
  and never committed.
- Direct SQL moves behind the target, including looking a member up once user
  IDs are encrypted.

## Boundaries

- Always: scenarios pass on unchanged product code; compare behaviour, not wording
  of logs; no real Telegram or CAPTCHA calls.
- Ask first: any product code change, new test dependencies.
- Never: copy the current banned phrase list into tests or fixtures (the legacy
  target reads one phrase from the existing file at run time); use production
  data.

## Success Criteria

1. Every row under "Coverage to add" has at least one scenario passing on legacy.
2. All 44 existing scenarios, or their neutral replacements, pass on legacy.
3. No scenario file contains SQL, Lua, PHP or .NET specifics.
4. Every intended difference is listed with its quirk number.
5. `git diff` shows changes under `tests/` only.
6. The full run finishes in under 15 minutes.

## Out of Scope (Deferred)

- The PostgreSQL target: built in `data-store`, when there is a schema.
- Running tests in CI.
- Unit tests of the current C#.

## Open Questions

None.
