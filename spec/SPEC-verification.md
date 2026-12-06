# Spec: verification - V1

Module `verification` of [capability-map.md](capability-map.md). Depends on
`bot-core`. Status: approved.

## Objective

New members are challenged, verified or removed as today, with two approved
changes: a removal is temporary unless a group sets an attempt limit, and the
quirks in the map are fixed.

## Tech Stack

As earlier modules. No new libraries.

## Commands

As earlier modules. Chat commands in this module: `/xesetmessage`,
`/xesetverifytime`, `/xeverify` and the new `/xesetmaxattempts`.

## Project Structure

```
app/src/verification/   challenge, expiry, success, attempts
app/src/cleanup.rs      deleting temporary bot messages
app/src/bot/commands/   the four commands above
app/languages/          new reply texts
```

## Behaviour

### Challenge

- Sent for each new human member that no earlier join filter removed.
- A custom welcome longer than 10 characters is used, with `%NAME`, `%ACTURL`
  and `%DURATION` replaced; otherwise the built-in one.
- Sent as HTML, then as plain text if Telegram refuses it; a refused custom
  message falls back to the built-in one.
- The member's name is escaped in HTML messages, and `%NAME` is filled last, so
  a name is never read as formatting or as another placeholder (Q12, fixed in the
  current code on PR #14).
- If nothing can be delivered, no record is made, and the log says so.
- The record replaces any earlier one for that member and group, holds both
  message IDs, expires after the group's verify time, and uses a random link ID.

### Success

Checked every 15 seconds for verified, unannounced records:

1. Mark announced.
2. Delete the welcome message, and the join message unless
   `dontdeletejoinmessage`.
3. Signal "verified", on which `moderation` lifts a mute.
4. Reset the member's failure count.
5. If `verifyannounce`, post the group's success message (when longer than 2
   characters, with `%NAME`) or the standard one; remove it after 30 seconds.

The record is kept: media delay needs its time and trust.

### Expiry

Checked every 15 seconds for unverified records past their time:

1. Record the removal (`VERIFYEXPIRE`) and delete the record.
2. Delete the welcome and join messages.
3. Remove the member: **temporarily (2 minutes)**, or permanently if the limit
   is reached.
4. If `verifyannounce`, say so ("can rejoin in two minutes" for temporary
   removals); remove it after 30 seconds.

One failing record never holds up the others. A refused removal is logged.

### Attempt limit (new)

- `/xesetmaxattempts <number>`: a whole number from 1 to 100; `0` removes the
  limit.
- With a limit of 3, the first and second expiry are temporary; the third is
  permanent.
- Only expiry counts. Counted per member per group, only while a limit is set.
- Success and `/xeverify` reset the count. So does the permanent ban, so a member
  an admin unbans starts afresh.
- Lowering the limit below a count makes the next failure permanent.

### Commands

| Command | Behaviour |
|---------|-----------|
| `/xesetmessage <text>` | As today: needs `%ACTURL` and more than 10 characters; a preview must be accepted by Telegram before saving; specific replies for each refusal and for a failed save |
| `/xesetverifytime <minutes>` | As today, but only whole numbers of at least 1 (Q7) |
| `/xeverify` (as a reply) | Marks the author, or the members a join message announces, verified and trusted; success then follows as above |
| `/xesetmaxattempts` | As above |

New reply texts are English; other languages fall back to it.

### Temporary messages

Checked every 30 seconds: messages older than their lifetime (30 seconds) are
deleted and forgotten, whether or not Telegram accepts the deletion.

### Time spent switched off

Records that expired while the bot was down are handled at the next check, as
today. For the one-off switch, `data-migration` gives every pending member a
fresh timer, so the maintenance window removes nobody.

## Code Style

```rust
/// What happens to a member whose time ran out.
pub fn removal_for(failures_including_this: u32, limit: Option<NonZeroU32>) -> Ban {
    match limit {
        Some(limit) if failures_including_this >= limit.get() => Ban::Permanent,
        _ => Ban::For(REJOIN_DELAY),
    }
}
```

Time comes from an injected clock, so tests do not wait.

## Testing Strategy

- Parity scenarios for challenges, success, expiry, `/xeverify`, `/xesetmessage`
  and clean-up pass with `TARGET=rust`.
- New scenarios, written first: temporary removal, the limit at each step, each
  reset, command input, and names containing HTML.
- Unit tests for the removal rule and placeholder filling.

## Boundaries

- Always: delete or verify by member and group, never by message content; log a
  refused removal.
- Ask first: other ban lengths, other conditions counting as an attempt.
- Never: ban a member when their record or the group's settings cannot be read.

## Success Criteria

1. The applicable parity scenarios pass with `TARGET=rust`.
2. With no limit, an expired member is removed for 2 minutes and challenged again
   on rejoining.
3. With a limit of 3, only the third expiry is permanent.
4. Passing, or `/xeverify`, resets the count.
5. A name containing HTML appears literally in every bot message.
6. A verified member is never removed.
7. With Telegram refusing deletions or removals, other records are still handled.

## Out of Scope (Deferred)

- Bot-wide ban list (backlog).
- Failure counts that expire with time.
- Translating the new replies.
- Retrying a refused removal.

## Open Questions

None.
