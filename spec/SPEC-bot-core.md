# Spec: bot-core - V1

Module `bot-core` of [capability-map.md](capability-map.md). Depends on
`data-store`. Status: approved.

## Objective

The Rust program talks to Telegram and handles every update the way the bot does
today: it receives, filters, routes and survives errors. What happens to members
and what commands do arrives with `verification` and `moderation`.

## Tech Stack

As `data-store` and `web-verify`. Telegram is reached through a small client of
our own on `reqwest` and `serde`, covering only the methods the bot uses. No bot
framework.

## Commands

As earlier modules. `xeb serve` runs the bot and the web server together.

## Project Structure

```
app/src/telegram/     client and the types it reads
app/src/bot/          polling, routing, commands, error reporting
app/src/settings/     group settings and their cache
app/src/i18n.rs       translations
app/languages/        the six .ql files, built into the program
```

## Behaviour

### Startup and shutdown

- Web pages are served even while Telegram cannot be reached; the bot keeps
  retrying with growing pauses (today the process exits).
- A rejected bot token stops the program with a clear message.
- On shutdown the update in hand is finished first.

### Receiving

- Long polling (Q8). Timed tasks run on their own clocks.
- Updates are handled one at a time, in order.
- Each is confirmed to Telegram **before** handling, so one that brings the
  program down is not delivered again. If confirming fails, it waits.
- **A join is not confirmed while the database cannot be reached** (new). The bot
  waits and retries, so the member is challenged once it returns. Later updates
  wait behind it. Telegram keeps updates for about a day; longer outages still
  lose joins.
- Edited messages are treated as messages; other update types are ignored.
- After a restart, joins are handled whatever their age; anything else older than
  5 minutes is ignored.

### Routing

| Sender | Handled |
|--------|---------|
| A person | New members, then commands and message filters, then raw filters |
| Anonymous admin (posting as the group) | Their joins; their commands |
| Any other bot or channel | Only the members it adds |

- Added bots are not challenged. When the bot itself is added it introduces
  itself, in English, with the contact address as today.
- Commands run before message filters (today the order is
  undefined).

### Commands

- The first word, split on any whitespace including new lines, names the command.
  `@BotName` after it is accepted in any letter case (Q11; today the case must
  match).
- All commands require an admin: creator, administrator or anonymous admin.
  Others get the "no permission" reply. If Telegram cannot say, nothing runs and
  the reason is logged.
- Unknown commands are ignored.

### Group settings

- Created with defaults the first time a group is seen.
- Cached until a command changes them or `/xeinvalidate`.
- If they cannot be read or created, the update is skipped, never handled with
  guessed values.

### Translations

- The `.ql` format is unchanged, including `{0}` placeholders and `\n`.
- A missing key or unknown language falls back to English; a key missing there
  too produces today's "not found" text.

### Telegram client

- Methods: `getMe`, `getUpdates`, `sendMessage`, `deleteMessage`,
  `getChatMember`, `getUserProfilePhotos`, and for muting and removal the
  current `restrictChatMember` and `banChatMember` forms (today uses older forms).
- A removal is explicitly permanent or timed; a timed one is never under 35
  seconds, which Telegram would treat as permanent.
- A refused request returns Telegram's reason to the caller and logs it.
- When Telegram asks the bot to slow down, it waits as told and retries once, if
  the wait is under 30 seconds (new).

### Errors

- No error or panic while handling one update stops the program.
- The log gets the full error with a short tag; the chat gets one short line with
  that tag. A failing join gets one such line; failing message filters are only
  logged.

### Logging

Method names, error reasons and group IDs. **Never** the token, message text,
user IDs in clear or verification links (today message text, including
links, is logged).

## Settings

`TGAPIKey`, `TGAPIBase` (tests) and `APIEndpoint` keep their names.

## Code Style

```rust
/// How long a removed member stays out.
pub enum Ban {
    Permanent,
    For(Duration),
}

pub async fn ban(&self, group: GroupId, member: UserId, ban: Ban) -> Result<(), TelegramError>;
```

Telegram answers are read leniently: unknown fields are ignored.

## Testing Strategy

- Parity scenarios for polling, restarts, errors, routing, permissions, settings
  and translations run with `TARGET=rust`. Those needing behaviour from later
  modules are reported as pending.
- The Rust target provides its own way to force an error and a panic, present
  only in test builds.
- Unit tests for command splitting, translations and ban lengths.

## Boundaries

- Always: handle every Telegram answer, including refusals; keep the token out of
  addresses that get logged.
- Ask first: handling more update types, new Telegram methods, new libraries.
- Never: use the production token outside `cutover`; test against live groups.

## Success Criteria

1. The applicable parity scenarios pass with `TARGET=rust`.
2. A forced error and a forced panic leave the program running, with the tag in
   both log and chat.
3. An update that kills the program is not delivered again.
4. With the database stopped and restarted, the program recovers by itself, and
   a member who joined meanwhile is then challenged.
5. An idle bot makes no more than a few Telegram requests per minute.
6. With Telegram unreachable, verification pages still load.
7. A full test run leaves no token, message text, user ID or link in the logs.

## Out of Scope (Deferred)

- Webhooks.
- Handling groups in parallel.

## Open Questions

None.
