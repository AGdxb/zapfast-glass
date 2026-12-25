//! Custom: reads a chat for its "Wrapped" (see [`crate::wrapped`]).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::{OptionalExtension, params};
use serde::Deserialize;

use super::Archive;
use crate::model::{Content, MentionRef, Reaction};
use crate::wrapped::{Entry, Kind, ME, Who};

/// Whom the archive's ids are.
struct People {
    /// Privacy ids and the phone numbers they stand for.
    phones: HashMap<String, String>,
    me: Vec<String>,
}

impl People {
    fn who(&self, id: &str) -> Who {
        let id = self.phones.get(id).map_or(id, String::as_str);
        if self.me.iter().any(|me| me == id) {
            ME.to_owned()
        } else {
            id.to_owned()
        }
    }
}

/// The part of a stored quote that says whom it answers.
#[derive(Deserialize)]
struct Answered {
    #[serde(default)]
    chat: Option<String>,
    sender: String,
}

impl Archive {
    /// How many messages `chat` has from `from` on.
    pub(crate) fn count_since(&self, chat: &str, from: i64) -> anyhow::Result<usize> {
        let count: i64 = self.connection.query_row(
            "SELECT COUNT(*) FROM messages WHERE chat = ?1 AND timestamp >= ?2",
            params![chat, from],
            |row| row.get(0),
        )?;
        Ok(count.try_into()?)
    }

    /// When the longest silences of `chat` that ended after `from` began,
    /// longest first: at most `most`, none shorter than `least` seconds.
    pub(crate) fn silences(
        &self,
        chat: &str,
        from: i64,
        least: i64,
        most: usize,
    ) -> anyhow::Result<Vec<i64>> {
        let mut query = self.connection.prepare(
            "SELECT began FROM (
                 SELECT timestamp, LAG(timestamp) OVER (ORDER BY timestamp) AS began
                 FROM messages WHERE chat = ?1 AND id NOT LIKE 'zapfast-%')
             WHERE timestamp >= ?2 AND timestamp - began >= ?3
             ORDER BY timestamp - began DESC LIMIT ?4",
        )?;
        let rows = query.query_map(params![chat, from, least, most as i64], |row| row.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The first message of `chat` later than `at`: its id, whether it is
    /// this account's, and its time.
    pub(crate) fn first_after(
        &self,
        chat: &str,
        at: i64,
    ) -> anyhow::Result<Option<(String, bool, i64)>> {
        Ok(self
            .connection
            .query_row(
                "SELECT id, from_me, timestamp FROM messages
                 WHERE chat = ?1 AND timestamp > ?2 AND id NOT LIKE 'zapfast-%'
                 ORDER BY timestamp, COALESCE(history_order, 9223372036854775807), rowid LIMIT 1",
                params![chat, at],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?)
    }

    /// Every message of `chat`, oldest first, reduced to what is counted.
    /// `me` lists this account's own ids. `None` when `cancelled`.
    pub(crate) fn wrapped_entries(
        &self,
        chat: &str,
        me: &[String],
        cancelled: &AtomicBool,
    ) -> anyhow::Result<Option<Vec<Entry>>> {
        let phones = self
            .lids()?
            .into_iter()
            .map(|(lid, phone)| {
                let whole = |user: String, server: &str| {
                    if user.contains('@') {
                        user
                    } else {
                        format!("{user}@{server}")
                    }
                };
                (whole(lid, "lid"), whole(phone, "s.whatsapp.net"))
            })
            .collect();
        let mut people = People {
            phones,
            me: Vec::new(),
        };
        people.me = me.iter().map(|id| people.who(id)).collect();
        let mut query = self.connection.prepare(
            "SELECT timestamp, sender, from_me, content, quoted, reactions, mentions, forwarded
             FROM messages WHERE chat = ?1 AND id NOT LIKE 'zapfast-timer-%'
             ORDER BY timestamp, COALESCE(history_order, 9223372036854775807), rowid",
        )?;
        let mut rows = query.query(params![chat])?;
        let mut entries = Vec::new();
        while let Some(row) = rows.next()? {
            if cancelled.load(Ordering::Relaxed) {
                return Ok(None);
            }
            // One message nobody can read any more spoils nothing.
            let Ok(content) = serde_json::from_str::<Content>(&row.get::<_, String>(3)?) else {
                continue;
            };
            let Some((kind, text)) = counted(content) else {
                continue;
            };
            let who = if row.get(2)? {
                ME.to_owned()
            } else {
                people.who(&row.get::<_, String>(1)?)
            };
            let quoted: Option<String> = row.get(4)?;
            let answers = quoted
                .and_then(|quoted| serde_json::from_str::<Answered>(&quoted).ok())
                .filter(|quoted| quoted.chat.is_none())
                .map(|quoted| people.who(&quoted.sender));
            let reactions: Vec<Reaction> =
                serde_json::from_str(&row.get::<_, String>(5)?).unwrap_or_default();
            let mentions: Vec<MentionRef> =
                serde_json::from_str(&row.get::<_, String>(6)?).unwrap_or_default();
            let mut text = if row.get(7)? { String::new() } else { text };
            for mention in &mentions {
                text = text.replace(&format!("@{}", mention.user), " ");
            }
            entries.push(Entry {
                at: row.get(0)?,
                who,
                kind,
                text,
                answers,
                mentions: mentions
                    .iter()
                    .map(|mention| people.who(&mention.id))
                    .collect(),
                reactions: reactions
                    .into_iter()
                    .filter(|reaction| !reaction.emoji.is_empty())
                    .map(|reaction| {
                        let who = if reaction.from_me {
                            ME.to_owned()
                        } else {
                            people.who(&reaction.sender)
                        };
                        (who, reaction.emoji)
                    })
                    .collect(),
            });
        }
        Ok(Some(entries))
    }
}

/// What a message counts as and the words its sender wrote; `None` for rows
/// that are no message, such as a changed timer.
fn counted(content: Content) -> Option<(Kind, String)> {
    let plain = |kind| Some((kind, String::new()));
    match content {
        Content::Text { text, .. } => Some((Kind::Text, text)),
        Content::Image { caption, .. } => Some((Kind::Photo, caption.unwrap_or_default())),
        Content::Video { caption, gif, .. } => Some((
            if gif { Kind::Gif } else { Kind::Video },
            caption.unwrap_or_default(),
        )),
        Content::Audio {
            seconds,
            voice_note: true,
            ..
        } => plain(Kind::Voice {
            seconds: seconds.unwrap_or(0),
        }),
        Content::Audio { .. } => plain(Kind::File),
        Content::Document { caption, .. } => Some((Kind::File, caption.unwrap_or_default())),
        Content::Sticker { .. } => plain(Kind::Sticker),
        Content::Poll { .. } => plain(Kind::Poll),
        Content::Revoked => plain(Kind::Deleted),
        Content::Call { duration, .. } => plain(Kind::Call { seconds: duration }),
        Content::Interactive { .. }
        | Content::StickerPack { .. }
        | Content::Location { .. }
        | Content::LiveLocation { .. }
        | Content::Contact { .. }
        | Content::PhoneOnly { .. } => plain(Kind::Other),
        Content::DisappearingTimer { .. } | Content::Unsupported { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Delivery, Media, Message, Quoted};

    const CHAT: &str = "1@g.us";

    fn message(id: &str, sender: &str, at: i64, content: Content) -> Message {
        Message {
            id: id.into(),
            chat: CHAT.into(),
            sender: sender.into(),
            sender_name: None,
            from_me: false,
            timestamp: at,
            history_order: None,
            content,
            status: Delivery::None,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
        }
    }

    #[test]
    fn the_archive_tells_who_wrote_what_whatever_id_it_filed_them_under() {
        let archive = Archive::in_memory().unwrap();
        archive.ensure_chat(CHAT, "Group").unwrap();
        archive.put_lid("77", "491").unwrap();
        archive.put_lid("88", "492").unwrap();
        let ada = "491@s.whatsapp.net";
        let mut text = message("a", "77@lid", 100, Content::text("@88 look at this"));
        text.mentions = vec![MentionRef {
            user: "88".into(),
            id: "88@lid".into(),
        }];
        text.reactions = vec![
            Reaction {
                sender: "x".into(),
                from_me: true,
                emoji: "👍".into(),
            },
            Reaction {
                sender: "77@lid".into(),
                from_me: false,
                emoji: "😂".into(),
            },
        ];
        let mut reply = message("b", "492@s.whatsapp.net", 200, Content::text("no"));
        reply.quoted = Some(Quoted {
            chat: None,
            id: "a".into(),
            sender: ada.into(),
            sender_name: None,
            summary: "look".into(),
            labelled: None,
            mentions: Vec::new(),
        });
        let mut own = message("c", "whatever", 300, Content::text("mine"));
        own.from_me = true;
        let mut passed_on = message("d", ada, 400, Content::text("someone else's essay"));
        passed_on.forwarded = true;
        let voice = Content::Audio {
            media: Media {
                mime: "audio/ogg".into(),
                size: 1,
                width: None,
                height: None,
                album: None,
                path: None,
                state: Default::default(),
            },
            seconds: Some(42),
            voice_note: true,
            waveform: Vec::new(),
        };
        for message in [
            text,
            reply,
            own,
            passed_on,
            message("e", ada, 500, voice),
            message("f", ada, 600, Content::DisappearingTimer { seconds: 60 }),
            message("g", ada, 700, Content::Revoked),
        ] {
            archive.insert_message(&message, None).unwrap();
        }
        let read = |me: &[&str]| {
            let me: Vec<String> = me.iter().map(|id| (*id).to_owned()).collect();
            archive
                .wrapped_entries(CHAT, &me, &AtomicBool::new(false))
                .unwrap()
                .unwrap()
        };
        let entries = read(&["492@s.whatsapp.net"]);
        let who: Vec<&str> = entries.iter().map(|entry| entry.who.as_str()).collect();
        assert_eq!(who, [ada, ME, ME, ada, ada, ada], "the timer is no message");
        assert_eq!(entries[0].text.trim(), "look at this");
        assert_eq!(entries[0].mentions, [ME]);
        assert_eq!(
            entries[0].reactions,
            [(ME.into(), "👍".into()), (ada.into(), "😂".into())]
        );
        assert_eq!(entries[1].answers.as_deref(), Some(ada));
        assert_eq!(entries[3].text, "", "not their own words");
        assert_eq!(entries[4].kind, Kind::Voice { seconds: 42 });
        assert_eq!(entries[5].kind, Kind::Deleted);
        // Known by the privacy id alone, it is still this account.
        assert_eq!(read(&["88@lid"])[1].who, ME);
        let stopped = archive
            .wrapped_entries(CHAT, &[], &AtomicBool::new(true))
            .unwrap();
        assert!(stopped.is_none());
    }
}
