# Tests

Integration scenarios for the bot, run against a real stack in Docker Compose with
a fake Telegram API and a fake CAPTCHA service. Needs Docker with Compose, `python3`
and `openssl`. All credentials in the test stack are throwaway values.

```
./tests/run.sh                 every scenario
./tests/run.sh <text>          scenarios whose name contains <text>
./tests/run.sh --differences   the intended differences between the current bot and its replacement
TARGET=<name> ./tests/run.sh   run against another target (default: legacy)
KEEP=1 ./tests/run.sh          leave the stack running afterwards
```

## Layout

| Path | Purpose |
|------|---------|
| `run_tests.py` | Finds and runs the scenarios |
| `harness.py` | Helpers shared by scenarios: sending updates, waiting, checking replies, bans and deletions |
| `support.py` | The fake API client and waiting |
| `fake_telegram.py` | Fake Telegram API, CAPTCHA services (plain and untrusted TLS) |
| `targets/` | One file per system under test. Everything that knows how the system works (database, containers, log wording, page names) lives here |
| `scenarios/` | Behaviour only: no SQL, Lua, PHP or .NET specifics |
| `compose.yaml` | The test stack for the `legacy` target |

## Writing a scenario

- Describe behaviour: what a member does, what the bot sends, bans, records or deletes.
  Anything that touches storage or stack details goes through a target function.
- Wait for conditions, not fixed times. Judge that something did *not* happen only
  after the bot has handled a later event (`expect_kept`).
- Move times in the database (`expire_all`, `mark_all_verified(seconds_ago=...)`,
  `age_cleanup`) instead of waiting minutes.
- A scenario for behaviour that changes in the new program is marked
  `@differs("Q1", legacy=..., rust=...)` and checks `TARGET_NAME`.
- Show that a new scenario can fail: reverse one setting or expectation once, and
  say how in the commit message.
- Never print or copy the bot's blocked-phrase list. `phrase()` reads one at run
  time; no assertion message may contain it.
