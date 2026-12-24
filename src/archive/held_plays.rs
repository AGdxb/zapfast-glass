//! Custom: played receipts held back while an account defers its read
//! receipts.
//!
//! A voice message heard in a chat that is still unread is filed as played at
//! once, so its receipt cannot be worked out again later: which ones the
//! sender has not been told of is kept here, across restarts, until the chat
//! is acknowledged. Rows are found through their message, so a chat that
//! moves from a privacy id to a phone number takes them along.

use super::{Archive, Result, params};

pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS held_plays (
    id TEXT PRIMARY KEY
);
";

impl Archive {
    /// Remembers that the sender of `message` has yet to hear it was played.
    pub fn hold_play(&self, message: &str) -> Result<()> {
        self.connection.execute(
            "INSERT OR IGNORE INTO held_plays (id) VALUES (?1)",
            params![message],
        )?;
        Ok(())
    }

    /// Takes a chat's held plays off the list: each message and its sender,
    /// oldest first.
    pub fn take_held_plays(&self, chat: &str) -> Result<Vec<(String, String)>> {
        let held: Vec<(String, String)> = self
            .connection
            .prepare(
                "SELECT messages.id, messages.sender FROM held_plays
                 JOIN messages ON messages.chat = ?1 AND messages.id = held_plays.id
                 WHERE messages.from_me = 0
                 ORDER BY messages.timestamp, messages.rowid",
            )?
            .query_map(params![chat], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<_>>()?;
        for (id, _) in &held {
            self.connection
                .execute("DELETE FROM held_plays WHERE id = ?1", params![id])?;
        }
        Ok(held)
    }
}
