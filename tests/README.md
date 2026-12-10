# Tests

Integration scenarios for the bot, run against a real stack in Docker Compose with
a fake Telegram API and a fake CAPTCHA service. Needs Docker with Compose, `python3`
and `openssl`. All credentials in the test stack are throwaway values.

```
./tests/run.sh                 every scenario
./tests/run.sh <text>          scenarios whose name contains <text>
./tests/run.sh --differences   the intended differences between the current bot and its replacement
TARGET=<name> ./tests/run.sh   run against another target (default: legacy)
TARGET=rust ./tests/run.sh     the new program; scenarios it cannot run yet are reported PENDING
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
| `compose.rust.yaml` | The PostgreSQL used by the `rust` target and by `./tests/rust.sh` (do not run both at once) |
| `web_probe.py`, `bot_probe.py` | For `./tests/rust.sh`: requests through nginx, and driving the fake Telegram for the bot |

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

## Pending scenarios

A scenario about a new feature is marked `@new_only` and reported `PENDING` on the current bot.

A target names the scenarios that wait for a part not built yet (`WAITING`); those are reported
`PENDING`, every other scenario is run, and a name that no longer exists stops the run. An operation a target cannot do yet raises `Pending`. Pending is not a pass: the final
line counts passed, failed and pending separately. `scenarios/data.py` holds storage
behaviour every target must have and runs on both.

## The Rust program's bot

The program serves the pages and runs the bot in one process. The parity target runs it twice, so
the bot can be stopped while the pages are in use: `web` (which cannot reach Telegram) and `bot`
(`compose.rust.control.yaml`). It is built with `test-hooks`. Since the bot holds each request for
updates open, `wait_polls` asks the fake to answer early and waits until the bot has been idle.

`./tests/rust.sh` also takes one member through the running program: a join, a verification on
the page, then another join that runs out of time. The links are read from the sent welcomes, and
they, the member's ID and name must be in no log. Then it switches on `verifymute` and
`phraseban`: a muted joiner's message is deleted, verifying lifts the mute, and a message with the
invented phrase in `phrases.txt` bans for good. Neither the phrase nor the words posted may be
in a log.

## The Rust program's web pages

`TARGET=rust ./tests/run.sh web` runs the web scenarios through real nginx against the Rust
program and a fake CAPTCHA service (`compose.rust.control.yaml` publishes the fake's control
port for the runner only). `./tests/rust.sh` also sends a link and tokens through nginx during
failures, and searches every log, nginx's included, for them.

`./tests/browser-check.sh` starts the same stack with the real hCaptcha keys from `.env`
(only `DOMAIN` and the two hCaptcha values are read; nothing is printed) so a person can try
the page in a real browser; `./tests/browser-check.sh stop` removes it.

Confirmed in a real browser with real hCaptcha keys (2026-12-07): the widget appears, the
Verify button is disabled until the CAPTCHA is solved and clickable after, and a verification
shows "Successfully verified", the record becoming verified. Not yet compared: the old and
new page side by side, and the "already activated" page by eye (both covered by tests).
Waiting for `cutover`: the external `nginx-proxy`'s header and address range, and a visit
with the production domain over HTTPS.
