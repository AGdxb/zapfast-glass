//! Custom: counts a chat for its "Wrapped" on a blocking task, over a
//! read-only archive connection of its own, as an export reads one.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// The count that is running. A newer one, or the worker's end, stops it.
#[derive(Default)]
pub(super) struct State(Arc<AtomicBool>, Option<YearLoad>);

struct YearLoad {
    request: u64,
    chat: ChatId,
    year: i16,
    watching: std::sync::Weak<()>,
    before: Option<(i64, String)>,
}

impl State {
    pub(super) fn loading(&self) -> bool {
        self.1.is_some()
    }
}

#[cfg(test)]
#[test]
fn wrapped_year_uses_local_midnight() {
    let zone = jiff::tz::TimeZone::get("Asia/Dubai").unwrap();
    let start = "2025-12-31T20:00:00Z"
        .parse::<jiff::Timestamp>()
        .unwrap()
        .as_second();
    assert!(reached_year_start(start - 1, 2026, &zone));
    assert!(reached_year_start(start, 2026, &zone));
    assert!(!reached_year_start(start + 1, 2026, &zone));
}

// The phone supplies timestamps in seconds. Use the same local calendar as the report.
fn reached_year_start(at: i64, year: i16, zone: &jiff::tz::TimeZone) -> bool {
    jiff::Timestamp::from_second(at)
        .is_ok_and(|ts| zone.to_datetime(ts) <= jiff::civil::date(year, 1, 1).at(0, 0, 0, 0))
}

impl Drop for State {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Worker {
    pub(super) fn load_wrapped_year(
        &mut self,
        request: u64,
        chat: ChatId,
        year: i16,
        watching: std::sync::Weak<()>,
    ) {
        self.wrapping = State::default();
        self.wrapping.1 = Some(YearLoad {
            request,
            chat: self.canonical_str(&chat),
            year,
            watching,
            before: None,
        });
        self.load_year_page();
    }

    // Reuse the normal phone request, timeout and deduplication path. Only one
    // page can be outstanding. Dropping the view prevents further requests.
    pub(super) fn load_year_page(&mut self) {
        let Some(mut load) = self.wrapping.1.take() else {
            return;
        };
        if load.watching.upgrade().is_none() {
            return;
        }
        let YearLoad {
            request,
            ref chat,
            year,
            ..
        } = load;
        if !self.privacy_ready || !matches!(self.archive.chat(chat), Ok(Some(c)) if !c.locked) {
            self.emit(Event::Wrapped {
                request,
                result: Err("This chat is unavailable.".into()),
            });
            return;
        }
        if self.pending_older.contains_key(chat) {
            self.wrapping.1 = Some(load);
            return;
        }
        let zone = jiff::tz::TimeZone::system();
        let oldest = self
            .archive
            .oldest(chat)
            .ok()
            .flatten()
            .map(|m| (m.timestamp, m.id));
        let message = if oldest
            .as_ref()
            .is_some_and(|(at, _)| reached_year_start(*at, year, &zone))
        {
            format!("Loaded back to January 1, {year}")
        } else if self.archive.history_start(chat).unwrap_or(false) {
            "No earlier messages available from your phone".to_owned()
        } else if !self.status.is_connected() {
            "Offline · using available messages only".to_owned()
        } else if load.before.is_some() && (oldest.is_none() || load.before == oldest) {
            "Phone returned no older history · results may be partial".to_owned()
        } else if !self.pending_older.is_empty() || self.poll_history.in_flight() {
            self.wrapping.1 = Some(load);
            return;
        } else if self.fetch_older(chat.clone(), false, true) {
            let date = oldest
                .as_ref()
                .and_then(|(at, _)| jiff::Timestamp::from_second(*at).ok())
                .map(|ts| zone.to_datetime(ts).strftime("%-d %b %Y").to_string())
                .unwrap_or_else(|| "latest messages".into());
            self.emit(Event::WrappedProgress {
                request,
                message: format!("Loading {year} from your phone · reached {date}"),
            });
            load.before = Some(oldest.unwrap_or_default());
            self.wrapping.1 = Some(load);
            return;
        } else {
            "Couldn’t fetch older messages · results may be partial".to_owned()
        };
        self.emit(Event::WrappedProgress { request, message });
        self.wrap_chat(request, load.chat, Some(year));
    }

    pub(super) fn wrap_chat(&mut self, request: u64, chat: ChatId, selected: Option<i16>) {
        self.wrapping = State::default();
        let cancelled = Arc::clone(&self.wrapping.0);
        let chat = self.canonical_str(&chat);
        let locale = self.locale;
        let unavailable = move || {
            crate::i18n::gettext(locale, "This chat could not be read. Try again.").into_owned()
        };
        // As for an export: a locked chat stays behind its lock.
        let open = self.privacy_ready
            && matches!(self.archive.chat(&chat), Ok(Some(chat)) if !chat.locked);
        if !open {
            self.emit(Event::Wrapped {
                request,
                result: Err(unavailable()),
            });
            return;
        }
        let me: Vec<String> = [self.me_pn.clone(), self.me_lid.clone()]
            .into_iter()
            .flatten()
            .collect();
        let archive = self.dirs.archive_db();
        let events = self.events.clone();
        let waker = self.waker.clone();
        tokio::task::spawn_blocking(move || {
            let entries = Archive::export_reader(&archive)
                .and_then(|reader| reader.wrapped_entries(&chat, &me, &cancelled));
            let result = match entries {
                Ok(None) => return,
                Ok(Some(entries)) => Ok(crate::wrapped::wrap_year(
                    &entries,
                    &jiff::tz::TimeZone::system(),
                    crate::util::now(),
                    selected,
                )
                .map(Arc::new)),
                Err(error) => {
                    log::warn!("could not count a chat: {error}");
                    Err(unavailable())
                }
            };
            if !cancelled.load(Ordering::Relaxed) {
                let _ = events.send(Event::Wrapped { request, result });
                waker.wake();
            }
        });
    }

    /// Asks where the card goes and writes it there as a PNG.
    pub(super) fn save_wrapped(&self, picture: Arc<egui::ColorImage>, name: String) {
        let events = self.events.clone();
        let waker = self.waker.clone();
        let locale = self.locale;
        let save_dir = shared_save_dir();
        tokio::task::spawn_blocking(move || {
            // A chat's name may hold what a file's may not.
            let name: String = name
                .chars()
                .map(|c| {
                    if c.is_control() || "<>:\"/\\|?*".contains(c) {
                        '-'
                    } else {
                        c
                    }
                })
                .collect();
            let mut dialog = rfd::FileDialog::new()
                .set_file_name(&name)
                .add_filter("PNG", &["png"]);
            if let Some(start) = save_dialog_dir(remembered_save_dir(&save_dir)) {
                dialog = dialog.set_directory(start);
            }
            let Some(target) = dialog.save_file() else {
                return;
            };
            if let Some(parent) = target.parent() {
                note_save_dir(&save_dir, parent);
            }
            let [width, height] = picture.resolution().map(|side| side as u32);
            let pixels = picture
                .pixels()
                .iter()
                .flat_map(|pixel| pixel.to_srgba_unmultiplied())
                .collect();
            let saved = image::RgbaImage::from_raw(width, height, pixels).is_some_and(|picture| {
                picture
                    .save_with_format(&target, image::ImageFormat::Png)
                    .is_ok()
            });
            let _ = events.send(if saved {
                let name = target.file_name().unwrap_or_default().to_string_lossy();
                Event::Info(crate::i18n::gettext(locale, "Saved {}").replacen("{}", &name, 1))
            } else {
                Event::Error(
                    crate::i18n::gettext(locale, "The picture could not be saved").into_owned(),
                )
            });
            waker.wake();
        });
    }
}
