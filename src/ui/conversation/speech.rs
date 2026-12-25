//! Custom: a voice message's text, in its bubble.
//!
//! One word beside the clip's length asks for it, takes it back or copies it;
//! the text, and the question about the model the first time, go under the
//! player.

use egui::{Align, Layout, Rect, pos2, vec2};

use super::{View, rich_body};
use crate::model::{Action, Message};
use crate::theme;
use crate::transcription::{Failure, SpeechModel, State};

/// The room between the clip's length and the word beside it.
const GAP: f32 = 10.0;

/// The word that belongs to a state, and what a click on it does.
fn word(
    state: Option<&State>,
    downloading: bool,
    audio: &std::path::Path,
) -> Option<(&'static str, Option<Action>)> {
    let ask = |download| {
        Some(Action::Transcribe {
            audio: audio.to_owned(),
            download,
        })
    };
    match state {
        None => Some(("Transcribe", ask(false))),
        Some(State::Offer) => None,
        Some(State::Waiting) if downloading => {
            Some(("Cancel", Some(Action::DismissTranscript(audio.to_owned()))))
        }
        Some(State::Waiting) => Some(("Transcribing…", None)),
        Some(State::Ready(text)) => Some(("Copy text", Some(Action::CopyText(text.to_string())))),
        // They agreed to the download that failed.
        Some(State::Failed(failure)) => Some((
            "Try again",
            ask(matches!(failure, Failure::Download | Failure::Disk)),
        )),
    }
}

/// Draws all of it for one playable clip. `length` is where the clip's length
/// stands and `right` where the time and ticks on that line begin. Returns
/// `None` when they can stay there, or else the place for them in the text's
/// last line, if it has one.
#[allow(clippy::too_many_arguments)]
pub(super) fn show(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    audio: &std::path::Path,
    model: SpeechModel,
    length: Option<Rect>,
    right: f32,
    width: f32,
    reserve: f32,
    controls: &mut Rect,
    actions: &mut Vec<Action>,
) -> Option<Option<Rect>> {
    let palette = view.palette;
    let translate = |text: &'static str| crate::i18n::gettext(view.locale, text);
    let state = view.speech.state(audio, model);
    let percent = view.speech.downloading(model);
    let mut own_line = false;
    if let Some((label, action)) = word(state.as_ref(), percent.is_some(), audio) {
        // Whoever asks sees where it goes.
        let label = translate(match label {
            "Transcribe" if view.speech.online => "Transcribe with Groq",
            _ => label,
        });
        let font = theme::medium(11.5);
        let size = ui
            .painter()
            .layout_no_wrap(label.to_string(), font.clone(), palette.accent)
            .size()
            .ceil();
        let draw = |ui: &mut egui::Ui| {
            let Some(action) = action else {
                theme::text(ui, label.as_ref(), font, palette.secondary);
                return;
            };
            let response = theme::link(ui, label.as_ref(), font, palette.accent);
            *controls = controls.union(response.rect);
            if response.clicked() {
                actions.push(action);
            }
        };
        let place = length
            .map(|length| {
                Rect::from_min_size(
                    pos2(length.right() + GAP, length.center().y - size.y / 2.0),
                    size + vec2(1.0, 0.0),
                )
            })
            .filter(|place| place.right() + 8.0 <= right);
        match place {
            Some(place) => {
                // The line is laid out already: this draws into it.
                let mut line = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("speech")
                        .max_rect(place)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                draw(&mut line);
            }
            None => {
                own_line = true;
                under(ui, width, draw);
            }
        }
    }
    match state {
        Some(State::Ready(text)) => {
            ui.add_space(4.0);
            Some(rich_body(
                ui,
                view,
                message,
                &text,
                width,
                Some(reserve),
                Some(width),
                actions,
            ))
        }
        Some(State::Offer) => {
            ui.add_space(4.0);
            under(ui, width, |ui| {
                let question = translate(
                    "Turning voice messages into text needs the {model} speech model, a one-time download of {size}. It then works offline, and nothing you hear leaves this computer.",
                )
                .replace("{model}", model.name())
                .replace("{size}", &crate::util::bytes(model.download_bytes()));
                theme::paragraph(ui, question, theme::regular(13.0), palette.text);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let download = theme::soft_button(
                        ui,
                        &palette,
                        Some(theme::Icon::Download),
                        &translate("Download"),
                        false,
                    );
                    let later =
                        theme::soft_button(ui, &palette, None, &translate("Not now"), false);
                    *controls = controls.union(download.rect).union(later.rect);
                    if download.clicked() {
                        actions.push(Action::Transcribe {
                            audio: audio.to_owned(),
                            download: true,
                        });
                    }
                    if later.clicked() {
                        actions.push(Action::DismissTranscript(audio.to_owned()));
                    }
                });
            });
            Some(None)
        }
        Some(State::Waiting) if percent.is_some() => {
            let percent = percent.unwrap_or_default();
            ui.add_space(4.0);
            under(ui, width, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    theme::progress(ui, 14.0, Some(f32::from(percent) / 100.0), palette.accent);
                    let text = translate("Downloading {model}: {percent}% of {size}")
                        .replace("{model}", model.name())
                        .replace("{percent}", &percent.to_string())
                        .replace("{size}", &crate::util::bytes(model.download_bytes()));
                    theme::text(ui, text, theme::regular(12.5), palette.secondary);
                });
            });
            Some(None)
        }
        Some(State::Failed(failure)) => {
            ui.add_space(4.0);
            under(ui, width, |ui| {
                theme::paragraph(
                    ui,
                    translate(failure.text()),
                    theme::regular(12.5),
                    palette.secondary,
                );
            });
            Some(None)
        }
        None | Some(State::Waiting) => own_line.then_some(None),
    }
}

/// Lays something out under the player from its left edge, also in our own
/// bubbles, which fill from the right.
fn under(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
        ui.set_width(width);
        add(ui);
    });
}
