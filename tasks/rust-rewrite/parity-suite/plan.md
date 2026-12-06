# Implementation Plan: parity-suite

Source spec: [spec/SPEC-parity-suite.md](../../../spec/SPEC-parity-suite.md).
Task list: [todo.md](todo.md). Status: approved.

## Overview

Reorganise the test harness so that database and stack details sit behind a
"target", then add scenarios until every current behaviour is pinned down. Only
files under `tests/` change.

Measured today: 50 scenarios in about 5 minutes. Limit in the spec: 15 minutes.

## Precondition for implementation

PR #14 is merged. The work branches from that `master` (branch
`rewrite/parity-suite`). Planning does not wait for it.

## Dependency Graph

```
T1 split runner and scenarios
 └─ T2 target abstraction (database, errors, logs)
     ├─ T3 fake Telegram extensions, shared helpers, difference register
     │    ├─ T5 filter and attack commands
     │    ├─ T6 value commands, language, permissions
     │    ├─ T7 join filters
     │    ├─ T8 mute and phrase filters
     │    ├─ T9 media filters
     │    ├─ T10 verification success and expiry
     │    └─ T11 clean-up, rejoin, settings, translations
     └─ T4 untrusted certificate scenario
          └─ T12 completeness and run time
```

## Decisions

1. **Layout.** `tests/run_tests.py` (runner), `tests/harness.py` (Compose, fake
   services, helpers), `tests/targets/legacy.py`, `tests/scenarios/*.py`. The
   runner adds `tests/` to the import path itself, because `python3 -I` does not.
2. **Target interface.** Scenarios ask in behaviour terms: `add_group(settings)`,
   `setting(group, name)`, `verifications(group)`, `expire(member)`,
   `mark_verified(member)`, `removal_causes(member)`, `age_cleanup()`,
   `break_settings()`, `refuse_saves()`, `force_error()`, `phrase()`,
   `start()/stop_database()`. No scenario writes SQL.
3. **Intended differences** are declared beside the scenario:
   `@differs("Q9", legacy=..., rust=...)`. The runner can list them all. The
   `rust` side cannot run until that target exists, and is reported as pending.
4. **No long waits where the database can be moved instead:** expiry times,
   verification times and clean-up ages are edited; only the bot's 15 and 30
   second check intervals remain.
5. **Proving a scenario can fail:** reverse the setting or break a throwaway copy
   once, and note how in the commit message.

## Difference register

The spec lists Q1-Q4 and Q7-Q10. Later specs added more; all are included here.

| ID | Difference | Task |
|----|------------|------|
| Q1 | Failed photo lookup no longer removes | T7 |
| Q2 | Expiry removal temporary instead of permanent | T10 |
| Q3 | Phrases from a file; new reply | T8 |
| Q4 | `smartdetect` refused | T5 |
| Q7 | Negative and fractional numbers refused | T6 |
| Q8 | Few requests while idle | T3 |
| Q9 | "welcome" no longer removes | T9 |
| Q10 | Media delay applies with early media filter on | T9 |
| Q11 | `@BotName` in any letter case | T6 |
| Q13 | Attack mode deletes the join message | T7 |
| Q14 | Mute lifted although the filter was switched off | T8 |
| N1 | Joins held during a database outage | T3 |
| N2 | Settings changes confirmed only after saving | T5 |
| N3 | Resubmitting does not reset the verified time | T10 |

Behaviour that exists only in the new version (attempt limit, pages with Telegram
unreachable, retry when told to slow down, quieter logs) is specified and tested
in its own module.

## Phases

1. **Reorganise** (T1-T2): same 50 scenarios, same results.
2. **Foundations** (T3-T4).
3. **Coverage** (T5-T11).
4. **Close** (T12).

## Risks and Mitigations

| Risk | Impact | Mitigation |
|------|--------|------------|
| Reorganising silently drops a scenario | High | T1 compares the list of scenario names before and after |
| Run time passes 15 minutes | Medium | Edit times instead of waiting; measure at each checkpoint |
| A scenario asserts what the fake does, not what Telegram does | Medium | Check each new fake answer against the Bot API documentation |
| Timing-based scenarios flake | Medium | Wait for conditions; assert absence only after an observed later event |
| Writing a test reveals behaviour the specs got wrong | Medium | Stop, report, and correct the spec before going on |
| The phrase scenario spreads the private phrase list | High | Read one phrase from the existing file at run time; never print it |

## Parallelization

T5 to T11 touch separate scenario files and could run in parallel after T3. They
share one test stack, so run them one at a time unless asked otherwise.

## Open Questions

None.
