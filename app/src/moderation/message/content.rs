//! What a message carries that the media filters care about. Only the *kind* of each thing is
//! looked at: no text, caption or address is read.

use crate::telegram::Message;

/// Something Telegram itself marked as a link, in the text or a caption, or a button that
/// opens an address.
pub(super) fn has_link(message: &Message) -> bool {
    let marked = message
        .entities
        .iter()
        .chain(&message.caption_entities)
        .any(|entity| matches!(entity.kind.as_str(), "url" | "text_link"));
    let button = message.reply_markup.as_ref().is_some_and(|markup| {
        markup.inline_keyboard.iter().flatten().any(|button| {
            button.url.is_some() || button.login_url.is_some() || button.web_app.is_some()
        })
    });
    marked || button
}

/// A picture, recording, file or story. Stickers are not counted.
pub(super) fn has_media(message: &Message) -> bool {
    [
        &message.photo,
        &message.video,
        &message.video_note,
        &message.animation,
        &message.document,
        &message.audio,
        &message.voice,
        &message.story,
    ]
    .iter()
    .any(|part| part.is_some())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn message(mut content: Value) -> Message {
        content["message_id"] = json!(1);
        content["chat"] = json!({"id": 1});
        serde_json::from_value(content).unwrap()
    }

    #[test]
    fn a_link_is_what_telegram_marked_as_one() {
        let marked = |kind: &str| json!([{"type": kind, "offset": 0, "length": 3}]);
        let button = |kind: &str| {
            json!({"inline_keyboard": [[{"text": "go", "callback_data": "x"}],
                                                    [{"text": "go", kind: "x"}]]})
        };
        for content in [
            json!({"text": "a.b", "entities": marked("url")}),
            json!({"text": "here", "entities": marked("text_link")}),
            json!({"caption": "a.b", "caption_entities": marked("url")}),
            json!({"caption": "here", "caption_entities": marked("text_link")}),
            json!({"reply_markup": button("url")}),
            json!({"reply_markup": button("login_url")}),
            json!({"reply_markup": button("web_app")}),
        ] {
            assert!(has_link(&message(content.clone())), "{content}");
        }
        for content in [
            json!({"text": "see http://x.com"}),
            json!({"text": "@someone", "entities": marked("mention")}),
            json!({"text": "a@b.org", "entities": marked("email")}),
            json!({"text": "/start", "entities": marked("bot_command")}),
            json!({"reply_markup": button("switch_inline_query")}),
        ] {
            assert!(!has_link(&message(content.clone())), "{content}");
        }
    }

    #[test]
    fn media_is_pictures_recordings_files_and_stories() {
        for kind in [
            "photo",
            "video",
            "video_note",
            "animation",
            "document",
            "audio",
            "voice",
            "story",
        ] {
            assert!(has_media(&message(json!({kind: {}}))), "{kind}");
        }
        for kind in ["sticker", "poll", "contact", "location", "text_ignored"] {
            assert!(!has_media(&message(json!({kind: {}}))), "{kind}");
        }
        assert!(!has_media(&message(json!({"text": "hello"}))));
    }
}
