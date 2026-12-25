//! Custom: fetches a chat's whole year from the phone, for its "Wrapped".
//!
//! A phone hands out history fifty messages at a time, so a busy group's year
//! takes many minutes. It runs beside everything else, one request at a time
//! over the same path a reader scrolling up uses, and what has come stays
//! whether or not it gets to the end. First it goes back to the first of
//! January; then it asks about the longest silences, because an archive that
//! was linked anew can have a hole that looks like one.
//!
//! After an idea by @shauryajmathur.

use super::*;
use crate::wrapped::YearState;

/// How often the next page is looked for.
pub(super) const PACE: Duration = Duration::from_secs(1);
/// Requests in a row that may go unanswered, each after a longer wait.
const TRIES: u32 = 4;
/// Pages in a row that may bring nothing before the phone has no more.
const EMPTY: u32 = 2;
/// A silence that may be a hole, and how many of the longest are asked about.
const SILENCE: i64 = 12 * 60 * 60;
const SILENCES: usize = 8;

pub(super) struct YearLoad {
    chat: ChatId,
    year: i16,
    /// The year's first second here.
    from: i64,
    /// How many of its messages were here before.
    had: usize,
    /// When the silences left to ask about begin; `None` while it still goes
    /// back.
    silences: Option<VecDeque<i64>>,
    /// The message the last request asked before, until its answer is seen.
    asked: Option<String>,
    answered: bool,
    unanswered: u32,
    empty: u32,
    due: Instant,
    /// Whether it got to the first of January, or to the chat's beginning.
    whole: bool,
}

/// The first second of `year` in `zone`.
pub(super) fn beginning(year: i16, zone: &jiff::tz::TimeZone) -> i64 {
    zone.to_timestamp(jiff::civil::date(year, 1, 1).at(0, 0, 0, 0))
        .map_or(0, |start| start.as_second())
}

impl Worker {
    pub(super) fn load_year(&mut self, chat: &str, year: i16) {
        let chat = self.canonical_str(chat);
        let from = beginning(year, &jiff::tz::TimeZone::system());
        self.year = Some(YearLoad {
            had: self.archive.count_since(&chat, from).unwrap_or(0),
            chat,
            year,
            from,
            silences: None,
            asked: None,
            answered: false,
            unanswered: 0,
            empty: 0,
            due: Instant::now(),
            whole: false,
        });
        self.load_year_page();
    }

    /// An answer for `chat` has been filed.
    pub(super) fn year_answered(&mut self, chat: &str) {
        if let Some(load) = self.year.as_mut().filter(|load| load.chat == chat) {
            load.answered = true;
        }
    }

    /// Looks at what the last request brought, and sends the next one.
    pub(super) fn load_year_page(&mut self) {
        let Some(mut load) = self.year.take() else {
            return;
        };
        if !self.privacy_ready
            || !matches!(self.archive.chat(&load.chat), Ok(Some(chat)) if !chat.locked)
        {
            self.tell_year(&load, YearState::Stopped);
            return;
        }
        if !self.status.is_connected() {
            // It goes on when the link is back.
            load.asked = None;
            self.tell_year_progress(&load, true);
            self.year = Some(load);
            return;
        }
        // One request at a time, whoever made it.
        if !self.pending_older.is_empty()
            || self.poll_history.in_flight()
            || Instant::now() < load.due
        {
            self.year = Some(load);
            return;
        }
        let answered = std::mem::take(&mut load.answered);
        let asked = load.asked.take();
        if asked.is_some() && !answered {
            load.unanswered += 1;
            if load.unanswered >= TRIES {
                self.tell_year(
                    &load,
                    YearState::Silent {
                        added: self.year_added(&load),
                    },
                );
                return;
            }
            load.due = Instant::now() + Duration::from_secs(5 << load.unanswered);
            self.year = Some(load);
            return;
        }
        if answered {
            load.unanswered = 0;
        }
        let Some((id, from_me, at)) = self.next_year_anchor(&mut load, asked.as_deref()) else {
            self.tell_year(
                &load,
                YearState::Done {
                    added: self.year_added(&load),
                    whole: load.whole,
                },
            );
            return;
        };
        self.tell_year_progress(&load, false);
        // Marked as asked whether or not it could be sent: both count as a
        // try, and both are tried again.
        self.request_history(load.chat.clone(), id.clone(), from_me, at, false, true);
        load.asked = Some(id);
        self.year = Some(load);
    }

    /// The message to ask before next, or `None` when there is nothing left
    /// to ask. `asked` is the one the last answer was about.
    fn next_year_anchor(
        &self,
        load: &mut YearLoad,
        asked: Option<&str>,
    ) -> Option<(String, bool, i64)> {
        if load.silences.is_none() {
            let oldest = self.archive.oldest(&load.chat).ok().flatten();
            let there = oldest
                .as_ref()
                .is_some_and(|message| message.timestamp <= load.from);
            let end = self.archive.history_start(&load.chat).unwrap_or(false);
            // Without a single message it asks back from now.
            let anchor = oldest.map_or_else(
                || (String::new(), false, crate::util::now()),
                |message| (message.id, message.from_me, message.timestamp),
            );
            load.empty = if asked == Some(anchor.0.as_str()) {
                load.empty + 1
            } else {
                0
            };
            if !there && !end && load.empty < EMPTY {
                return Some(anchor);
            }
            load.whole = there || end;
            let silences = self
                .archive
                .silences(&load.chat, load.from, SILENCE, SILENCES)
                .unwrap_or_default();
            load.silences = Some(silences.into());
            return self.next_year_anchor(load, None);
        }
        let silences = load.silences.as_mut()?;
        while let Some(since) = silences.front() {
            // What the last answer put into the silence moves its end; if
            // nothing did, the phone knows of nothing in it either.
            let end = self.archive.first_after(&load.chat, *since).ok().flatten();
            if let Some(end) = end.filter(|(id, _, _)| asked != Some(id.as_str())) {
                return Some(end);
            }
            silences.pop_front();
        }
        None
    }

    fn year_added(&self, load: &YearLoad) -> usize {
        self.archive
            .count_since(&load.chat, load.from)
            .unwrap_or(load.had)
            .saturating_sub(load.had)
    }

    fn tell_year_progress(&self, load: &YearLoad, waiting: bool) {
        let oldest = self.archive.oldest(&load.chat).ok().flatten();
        self.tell_year(
            load,
            YearState::Loading {
                reached: oldest.map(|message| message.timestamp.max(load.from)),
                added: self.year_added(load),
                waiting,
            },
        );
    }

    fn tell_year(&self, load: &YearLoad, state: YearState) {
        self.emit(Event::YearLoaded(crate::wrapped::YearLoad {
            chat: load.chat.clone(),
            year: load.year,
            state,
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHAT: &str = "4915700000002@s.whatsapp.net";
    const DAY: i64 = 86_400;

    /// A worker that has `messages` of the chat, and what it says.
    fn worker(messages: &[i64]) -> (Worker, std::sync::mpsc::Receiver<Event>) {
        let (mut worker, events, _, _) = receipt_tests::worker();
        worker.status = LinkStatus::Connected;
        worker.privacy_ready = true;
        worker.apply_history(chat_removal_tests::history(CHAT, messages), false);
        while events.try_recv().is_ok() {}
        (worker, events)
    }

    fn states(events: &std::sync::mpsc::Receiver<Event>) -> Vec<YearState> {
        events
            .try_iter()
            .filter_map(|event| match event {
                Event::YearLoaded(load) => Some(load.state),
                _ => None,
            })
            .collect()
    }

    /// Takes the request that would have gone to the phone, answers it with
    /// `messages`, and lets the loader go on. Returns what it had asked
    /// before.
    fn answer(worker: &mut Worker, messages: &[i64]) -> String {
        let asked = worker.year.as_ref().unwrap().asked.clone().unwrap();
        let filed = worker.apply_history(chat_removal_tests::history(CHAT, messages), false);
        worker.answer_older(filed, None);
        worker.load_year_page();
        asked
    }

    fn time_of(worker: &Worker, id: &str) -> i64 {
        worker.archive.message(CHAT, id).unwrap().unwrap().timestamp
    }

    #[test]
    fn a_year_begins_at_midnight_where_the_reader_is() {
        let zone = jiff::tz::TimeZone::get("Asia/Dubai").unwrap();
        let start = "2025-12-31T20:00:00Z".parse::<jiff::Timestamp>().unwrap();
        assert_eq!(beginning(2026, &zone), start.as_second());
    }

    #[tokio::test]
    async fn it_goes_back_page_by_page_and_then_asks_about_silences() {
        let from = beginning(2026, &jiff::tz::TimeZone::system());
        // Two messages in June, and one after a silence of a month.
        let june = from + 160 * DAY;
        let (mut worker, events) = worker(&[june, june + 60, june + 30 * DAY]);
        worker.load_year(CHAT, 2026);
        assert_eq!(
            states(&events),
            [YearState::Loading {
                reached: Some(june),
                added: 0,
                waiting: false
            }]
        );
        let march = from + 60 * DAY;
        let asked = answer(&mut worker, &[march, march + 5]);
        assert_eq!(time_of(&worker, &asked), june);
        // The next page reaches the year before: what is left are silences,
        // the longest first.
        let asked = answer(&mut worker, &[from - DAY, from + DAY]);
        assert_eq!(time_of(&worker, &asked), march);
        assert!(matches!(
            states(&events).last(),
            Some(YearState::Loading { added: 3, .. })
        ));
        // From March to June nobody wrote, says the phone.
        let asked = answer(&mut worker, &[]);
        assert_eq!(time_of(&worker, &asked), june);
        let asked = answer(&mut worker, &[]);
        assert_eq!(time_of(&worker, &asked), march);
        // The month after June was a hole: it is filled until nothing comes.
        let asked = answer(&mut worker, &[june + 20 * DAY]);
        assert_eq!(time_of(&worker, &asked), june + 30 * DAY);
        let asked = answer(&mut worker, &[june + 10 * DAY]);
        assert_eq!(time_of(&worker, &asked), june + 20 * DAY);
        while worker.year.is_some() {
            answer(&mut worker, &[]);
        }
        assert_eq!(
            states(&events).last(),
            Some(&YearState::Done {
                added: 5,
                whole: true
            })
        );
    }

    #[tokio::test]
    async fn a_quiet_phone_gets_several_chances() {
        let from = beginning(2026, &jiff::tz::TimeZone::system());
        let (mut worker, events) = worker(&[from + 100 * DAY]);
        worker.load_year(CHAT, 2026);
        for _ in 0..TRIES {
            assert!(worker.year.is_some());
            // Nothing came; the wait is over.
            worker.load_year_page();
            if let Some(load) = &mut worker.year {
                load.due = Instant::now();
                worker.load_year_page();
            }
        }
        assert_eq!(
            states(&events).last(),
            Some(&YearState::Silent { added: 0 })
        );
        assert!(worker.year.is_none());

        // An answer in between starts the count over.
        worker.load_year(CHAT, 2026);
        for _ in 0..TRIES * 2 {
            worker.load_year_page();
            worker.year.as_mut().unwrap().due = Instant::now();
            worker.load_year_page();
            let oldest = worker.archive.oldest(CHAT).unwrap().unwrap().timestamp;
            answer(&mut worker, &[oldest - DAY]);
        }
        assert!(worker.year.is_some());
    }

    #[tokio::test]
    async fn it_waits_for_the_link_and_ends_with_the_chat() {
        let from = beginning(2026, &jiff::tz::TimeZone::system());
        let (mut worker, events) = worker(&[from + 100 * DAY]);
        worker.status = LinkStatus::Starting;
        worker.load_year(CHAT, 2026);
        for _ in 0..20 {
            worker.load_year_page();
        }
        assert!(matches!(
            states(&events).last(),
            Some(YearState::Loading { waiting: true, .. })
        ));
        worker.status = LinkStatus::Connected;
        worker.load_year_page();
        assert!(worker.year.as_ref().unwrap().asked.is_some());
        // A phone that has no more says so, or stops bringing anything.
        worker.archive.set_history_start(CHAT).unwrap();
        answer(&mut worker, &[]);
        assert_eq!(
            states(&events).last(),
            Some(&YearState::Done {
                added: 0,
                whole: true
            })
        );
        worker.load_year("4915700000009@s.whatsapp.net", 2026);
        assert_eq!(states(&events).last(), Some(&YearState::Stopped));
    }
}
