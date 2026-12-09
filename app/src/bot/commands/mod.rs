//! The chat commands, and reading one out of a message.

pub mod set_message;
pub mod verify;

/// A message that looks like a command: its first word, and what follows.
#[derive(Debug, PartialEq, Eq)]
pub struct Invocation<'a> {
    /// The first word without an `@BotName` addressed to this bot.
    pub name: &'a str,
    /// The words after it, split on any whitespace.
    pub words: Vec<&'a str>,
    /// Everything after the first word and the whitespace following it, as written.
    pub rest: &'a str,
}

/// Splits `text`. `@bot_username` ending the first word is dropped in any letter case;
/// a word addressed to anyone else keeps its `@name`, so it matches no command.
pub fn read<'a>(text: &'a str, bot_username: &str) -> Option<Invocation<'a>> {
    let text = text.trim_start();
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    let (first, after) = text.split_at(end);
    if first.is_empty() {
        return None;
    }
    let name = match first.rsplit_once('@') {
        Some((name, addressee))
            if !bot_username.is_empty() && addressee.eq_ignore_ascii_case(bot_username) =>
        {
            name
        }
        _ => first,
    };
    let rest = after.trim_start();
    Some(Invocation {
        name,
        words: rest.split_whitespace().collect(),
        rest,
    })
}
