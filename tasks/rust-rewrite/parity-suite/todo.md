# Todo: parity-suite

See [plan.md](plan.md). Paths are relative to the repository root. Only `tests/`
changes. Every task ends with `./tests/run.sh` passing.

## Phase 1: Reorganise

- [x] **T1: Split runner, helpers and scenarios** (L, mechanical; depends: PR #14 merged)
  - Acceptance:
    - `harness.py` holds shared helpers; scenarios live in `scenarios/` by area; the runner finds them all.
    - The same 50 scenario names run and pass; the name filter still works.
  - Verify: compare sorted scenario names before and after; full run.
  - Files: `tests/run_tests.py`, `tests/harness.py`, `tests/scenarios/*.py`

- [ ] **T2: Target abstraction** (M; depends: T1)
  - Acceptance:
    - `TARGET` selects the stack, default `legacy`; an unknown value is refused.
    - No file in `scenarios/` contains SQL, Lua, PHP or .NET specifics, including forced errors and log wording.
  - Verify: search `scenarios/` for SQL keywords and file extensions; full run.
  - Files: `tests/targets/legacy.py`, `tests/harness.py`, `tests/scenarios/*.py`, `tests/forced_error.lua`

### Checkpoint A
- [ ] 50 pass; run time noted; review

## Phase 2: Foundations

- [ ] **T3: Fake Telegram extensions and difference register** (M; depends: T2)
  - Acceptance:
    - The fake can answer: non-admin members, no profile photo, failing photo lookup; tests can inspect restrictions, bans and their lengths.
    - `@differs` records legacy and new expectations, and `./tests/run.sh --differences` lists them.
    - Q8 (requests while idle) and N1 (join during an outage) are recorded.
  - Verify: one scenario using each new fake answer; list output.
  - Files: `tests/fake_telegram.py`, `tests/harness.py`, `tests/run_tests.py`, `tests/scenarios/polling.py`

- [ ] **T4: Untrusted certificate scenario** (M; depends: T2)
  - Acceptance:
    - A certificate is generated at run time with `openssl` into a temporary folder; nothing is committed.
    - For both CAPTCHA providers: the member stays unverified, the fake sees the connection and no request.
    - The source-reading certificate check is removed.
  - Verify: shown to fail against a throwaway copy with certificate checking off.
  - Files: `tests/fake_telegram.py`, `tests/compose.yaml`, `tests/harness.py`, `tests/scenarios/web.py`

### Checkpoint B
- [ ] Full run passes; review

## Phase 3: Coverage

- [ ] **T5: Filter and attack commands** (S; depends: T3)
  - Acceptance:
    - Enable and disable: no argument, unknown name, any letter case, saved value.
    - Attack mode on and off. Q4 and N2 recorded.
  - Verify: `./tests/run.sh command`.
  - Files: `tests/scenarios/commands.py`, `tests/targets/legacy.py`

- [ ] **T6: Value commands, language and permissions** (M; depends: T3)
  - Acceptance:
    - Verify time and media time: missing, not a number, accepted. Language: unknown, changed, reply in the new language.
    - `/xeinvalidate` re-reads settings; `/xesetmessage` without text; non-admin refused; unknown command ignored. Q7 and Q11 recorded.
  - Verify: `./tests/run.sh command`.
  - Files: `tests/scenarios/commands.py`

- [ ] **T7: Join filters** (M; depends: T3)
  - Acceptance:
    - Attack mode, no handle, no photo: reply, cause, ban length, clean-up, no challenge afterwards.
    - Order when several are on; mute is followed by a challenge. Q1 and Q13 recorded.
  - Verify: `./tests/run.sh join`.
  - Files: `tests/scenarios/join_filters.py`, `tests/targets/legacy.py`

- [ ] **T8: Mute and phrase filters** (M; depends: T3)
  - Acceptance:
    - Unverified members' messages are deleted; verified members' and strangers' are not; verification lifts the mute.
    - The phrase ban replies, records, bans permanently and deletes, using a phrase read at run time and never printed. Q3 and Q14 recorded.
  - Verify: `./tests/run.sh message`; search the output and `tests/` for the phrase.
  - Files: `tests/scenarios/message_filters.py`, `tests/targets/legacy.py`

- [ ] **T9: Media filters** (M; depends: T3)
  - Acceptance:
    - Early media: photo and each link form before verification.
    - Media delay: before verification, within the delay for each media type, after it, and trusted members. Q9 and Q10 recorded.
  - Verify: `./tests/run.sh media`.
  - Files: `tests/scenarios/media_filters.py`, `tests/targets/legacy.py`

### Checkpoint C
- [ ] Full run passes; run time noted; any spec corrections reviewed

- [ ] **T10: Verification success and expiry** (M; depends: T3)
  - Acceptance:
    - Expiry: ban, record, both messages deleted, announcement only when enabled.
    - Success: messages deleted, join message kept when asked, unmute, custom success message. Q2 and N3 recorded.
  - Verify: `./tests/run.sh verification`.
  - Files: `tests/scenarios/verification.py`, `tests/targets/legacy.py`

- [ ] **T11: Clean-up, rejoin, settings and translations** (M; depends: T3)
  - Acceptance:
    - Temporary replies are deleted after their lifetime; rejoining replaces the earlier record.
    - New group defaults; each welcome placeholder.
    - Each of `en`, `de`, `fr`, `ru`, `uk`, `fu` replies in its language; a missing text falls back to English.
  - Verify: `./tests/run.sh settings`.
  - Files: `tests/scenarios/settings.py`, `tests/scenarios/verification.py`, `tests/targets/legacy.py`

## Phase 4: Close

- [ ] **T12: Completeness and run time** (S; depends: T4-T11)
  - Acceptance:
    - Every row of the spec's coverage table and difference register has a scenario.
    - Full run under 15 minutes, passing twice in a row.
    - `git diff master --stat` shows `tests/` only.
  - Verify: checklist against the spec; two timed runs.
  - Files: `tests/README.md`

### Checkpoint: Complete
- [ ] Spec success criteria 1-6 met
- [ ] Human review; commit and PR when asked
