# Spec: moderation - V1

Module `moderation` of [capability-map.md](capability-map.md). Depends on
`verification`. Status: approved.

## Objective

The remaining filters and admin commands behave as today, with the approved quirk
fixes.

## Tech Stack

As earlier modules. No new libraries.

## Commands

As earlier modules. Chat commands in this module: `/xeattackenable`,
`/xeattackdisable`, `/xenablefilter`, `/xdisablefilter`, `/xesetmediatime`,
`/xesetlang`, `/xeinvalidate`.

## Project Structure

```
app/src/moderation/join/       join filters, run in a fixed order
app/src/moderation/message/    message filters
app/src/bot/commands/          the seven commands above
```

## Behaviour

Every filter is off until a group enables it. A failing filter is reported and
the others still run.

### When someone joins (in order)

| # | Filter | Effect | Then |
|---|--------|--------|------|
| 1 | `attackmode` | Reply, record `ATTACKMODEON`, delete the reply later, ban 6 minutes | stop |
| 2 | `kicknohandle` | No @username: reply, record `KICKNOHANDLE`, delete reply and join message later, ban 2 minutes | stop |
| 3 | `kicknoicons` | No profile photo: as above with `KICKNOICONS`. **If Telegram cannot say, do not remove (Q1)** | stop |
| 4 | `verifymute` | Mute until verified | continue |
| 5 | challenge | From `verification` | |

**Attack mode also deletes the join message (Q13).** The README says it
does; today only the bot's reply is deleted.

### When a message arrives

Applied in this order; a removal stops the rest.

| Filter | Applies to | Effect |
|--------|------------|--------|
| `phraseban` | Text containing a listed phrase, ignoring letter case, as plain text | Reply, record `KICKSPAMPHRASE`, permanent ban, delete |
| `verifymute` | Text from a member not yet verified | Delete |
| `kickunverifiedmedia` | Unverified member posting a photo, or text containing `http://`, `https://` or `.com` literally (Q9) | Reply, record `KICKURLUNACTIVATED`, delete, ban 500 seconds |
| `mediadelay` | Unverified member: any message. Verified, untrusted, within the delay: photo, video, video note or file | Warn or explain, delete |

Verified members continue past `kickunverifiedmedia` to `mediadelay` (Q10).
Members with no verification record, which includes those who joined before the
bot, are untouched except by `phraseban`.

### Phrases (Q3)

- Read at startup from a file named by `XEB_PHRASES_FILE`, one phrase per line,
  kept on the server and never committed. No file: the filter does nothing and
  the log says so.
- The reply says the member was banned for a blocked phrase, with their ID, and
  asks admins to report mistakes. It claims no global list. New text, English.
- The current built-in list is not carried over.

### Mutes

- Verification lifts the mute.
- A member the bot muted is unmuted on verification even if `verifymute` was
  switched off meanwhile (Q14). Today they stay muted for good. The verification
  record carries a `muted` flag.

### Commands

| Command | Behaviour |
|---------|-----------|
| `/xenablefilter <name>`, `/xdisablefilter <name>` | Names: `attackmode`, `phraseban`, `kicknohandle`, `kicknoicons`, `kickblacklisted`, `kickunverifiedmedia`, `verifyannounce`, `verifymute`, `mediadelay`, `dontdeletejoinmessage`; any letter case. `smartdetect` is refused |
| `/xeattackenable`, `/xeattackdisable` | Switch attack mode |
| `/xesetmediatime <hours>` | Whole numbers of 0 or more (Q7) |
| `/xesetlang <code>` | One of the loaded languages; replies in the new one |
| `/xeinvalidate` | Re-reads the group's settings |

Missing arguments, unknown names and unreadable numbers get today's replies. A
change is confirmed only after it is saved (today most commands confirm even if
saving failed).

## Code Style

```rust
pub enum Verdict {
    Continue,
    Removed,
}

#[async_trait]
pub trait JoinFilter {
    fn name(&self) -> &'static str;
    async fn on_join(&self, join: &Join<'_>) -> Result<Verdict, FilterError>;
}
```

The order is a single visible list. Each filter is one file.

## Testing Strategy

- Parity scenarios for every filter and command pass with `TARGET=rust`.
- Quirk scenarios assert the new behaviour: Q1, Q3, Q7, Q9, Q10, Q13, Q14 and the
  refusal of `smartdetect`.
- Phrase tests use invented phrases.

## Boundaries

- Always: record the cause of every removal; check a group has enabled a filter.
- Ask first: new filters, other ban lengths, exempting admins from filters.
- Never: remove a member because a lookup failed; commit or log phrase lists.

## Success Criteria

1. The applicable parity scenarios pass with `TARGET=rust`.
2. Join filters run in the order above, and a removed member gets no challenge.
3. "welcome" from an unverified member removes nobody; a link does.
4. With both media filters on, a verified member is still delayed.
5. A failed photo lookup removes nobody.
6. Without a phrase file, no message triggers `phraseban`.

## Out of Scope (Deferred)

- Bot-wide ban list: `kickblacklisted` can be switched on and does nothing.
- **Backlog:** letting admins manage phrases without touching the server or code,
  from chat or per group. Like the ban list, it needs a design for who may change
  what, since the bot serves many communities.
- Covering videos and files in `kickunverifiedmedia`.
- Consistent command names (`/xdisablefilter`).
- Removing the current phrase list from the public repository before `cutover`.

## Open Questions

None.
