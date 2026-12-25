//! Custom: counts a chat for its "Wrapped" on a blocking task, over a
//! read-only archive connection of its own, as an export reads one.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// The count that is running. A newer one, or the worker's end, stops it.
#[derive(Default)]
pub(super) struct State(Arc<AtomicBool>);

impl Drop for State {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Worker {
    pub(super) fn wrap_chat(&mut self, request: u64, chat: ChatId) {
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
            let zone = jiff::tz::TimeZone::system();
            let counted = Archive::export_reader(&archive).and_then(|reader| {
                let Some(entries) = reader.wrapped_entries(&chat, &me, &cancelled)? else {
                    return Ok(None);
                };
                let mut wrapped = crate::wrapped::wrap(&entries, &zone, crate::util::now());
                if let Some(wrapped) = &mut wrapped {
                    let from = year::beginning(wrapped.year.year.unwrap_or_default(), &zone);
                    wrapped.complete = reader.history_start(&chat)?
                        || reader
                            .oldest(&chat)?
                            .is_some_and(|oldest| oldest.timestamp <= from);
                }
                Ok(Some(wrapped.map(Arc::new)))
            });
            let result = match counted {
                Ok(None) => return,
                Ok(Some(wrapped)) => Ok(wrapped),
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
