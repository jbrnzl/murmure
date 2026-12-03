use std::ops::Range;

use matrix_sdk::ruma::UserId;
use matrix_sdk::ruma::events::Mentions;
use matrix_sdk::ruma::events::room::message::{
    FormattedBody, RoomMessageEventContentWithoutRelation,
};

pub struct Mention {
    pub range: Range<usize>,
    pub user_id: String,
}

pub struct Outgoing {
    pub body: String,
    pub mentions: Vec<Mention>,
}

impl Outgoing {
    pub(super) fn into_content(self) -> RoomMessageEventContentWithoutRelation {
        let mut source = String::with_capacity(self.body.len());
        let mut users = Vec::new();
        let mut end = 0;
        for mention in &self.mentions {
            let label = self
                .body
                .get(mention.range.clone())
                .filter(|_| mention.range.start >= end);
            let (Some(label), Ok(user_id)) = (label, UserId::parse(&mention.user_id)) else {
                continue;
            };
            source.push_str(&self.body[end..mention.range.start]);
            source.push('[');
            for c in label.chars() {
                if c.is_ascii_punctuation() {
                    source.push('\\');
                }
                source.push(c);
            }
            source.push_str(&format!("](<{}>)", user_id.matrix_to_uri()));
            end = mention.range.end;
            users.push(user_id);
        }
        if users.is_empty() {
            return RoomMessageEventContentWithoutRelation::text_markdown(self.body);
        }
        source.push_str(&self.body[end..]);

        let content = match FormattedBody::markdown(&source) {
            Some(formatted) => {
                RoomMessageEventContentWithoutRelation::text_html(self.body, formatted.body)
            }
            None => RoomMessageEventContentWithoutRelation::text_plain(self.body),
        };
        content.add_mentions(Mentions::with_user_ids(users))
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::events::room::message::MessageType;

    use super::*;

    fn html(content: &RoomMessageEventContentWithoutRelation) -> Option<&str> {
        match &content.msgtype {
            MessageType::Text(text) => text.formatted.as_ref().map(|body| body.body.as_str()),
            _ => None,
        }
    }

    #[test]
    fn mention_becomes_a_user_link() {
        let content = Outgoing {
            body: "hi @Bob [x], *look*".to_owned(),
            mentions: vec![Mention {
                range: 3..11,
                user_id: "@bob:localhost".to_owned(),
            }],
        }
        .into_content();

        assert_eq!(content.msgtype.body(), "hi @Bob [x], *look*");
        assert_eq!(
            html(&content),
            Some("hi <a href=\"https://matrix.to/#/@bob:localhost\">@Bob [x]</a>, <em>look</em>")
        );
        let mentions = content.mentions.expect("mentions are set");
        assert_eq!(mentions.user_ids.len(), 1);
        assert!(!mentions.room);
    }

    #[test]
    fn plain_text_has_no_mentions() {
        let content = Outgoing {
            body: "hello @Bob".to_owned(),
            mentions: Vec::new(),
        }
        .into_content();

        assert_eq!(html(&content), None);
        assert!(content.mentions.is_none());
    }
}
