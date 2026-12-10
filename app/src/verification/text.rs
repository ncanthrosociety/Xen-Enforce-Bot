//! Putting a member's name and the link into a message without either being read as
//! formatting or as a placeholder.

use crate::telegram::User;

/// How a member is addressed: `@username`, else their first and last name.
pub fn mention_name(user: &User) -> String {
    match (&user.username, &user.last_name) {
        (Some(username), _) => format!("@{username}"),
        (None, Some(last)) => format!("{} {last}", user.first_name),
        (None, None) => user.first_name.clone(),
    }
}

/// For text, such as a name, that goes into an HTML message but is not markup.
pub fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Fills a group's own welcome message.
pub fn fill_welcome(template: &str, name: &str, url: &str, minutes: &str) -> String {
    // %NAME goes last, so a name holding another placeholder is left as it is.
    template
        .replace("%ACTURL", url)
        .replace("%DURATION", minutes)
        .replace("%NAME", name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(first: &str, last: Option<&str>, username: Option<&str>) -> User {
        serde_json::from_value(serde_json::json!({
            "id": 1, "first_name": first, "last_name": last, "username": username
        }))
        .unwrap()
    }

    #[test]
    fn a_username_comes_before_the_name() {
        assert_eq!(mention_name(&user("Ann", Some("Lee"), Some("al"))), "@al");
        assert_eq!(mention_name(&user("Ann", Some("Lee"), None)), "Ann Lee");
        assert_eq!(mention_name(&user("Ann", None, None)), "Ann");
    }

    #[test]
    fn every_character_with_a_meaning_in_html_is_escaped_once() {
        assert_eq!(
            escape_html(r#"<a b="c">'&amp;'</a>"#),
            "&lt;a b=&quot;c&quot;&gt;&#39;&amp;amp;&#39;&lt;/a&gt;"
        );
    }

    #[test]
    fn placeholders_are_filled_and_a_name_cannot_add_any() {
        assert_eq!(
            fill_welcome("%NAME %DURATION %ACTURL %NAME", "Al", "u", "5"),
            "Al 5 u Al"
        );
        assert_eq!(
            fill_welcome("%NAME: %ACTURL", "%ACTURL %DURATION %NAME", "u", "5"),
            "%ACTURL %DURATION %NAME: u"
        );
    }
}
