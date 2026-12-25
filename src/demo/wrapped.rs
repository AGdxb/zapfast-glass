//! Custom: a made-up group's year for "Wrapped", the same every time.

use std::sync::Arc;

use crate::app::App;
use crate::ui::wrapped::View;
use crate::wrapped::{Entry, Kind, ME, wrap};

const ADA: &str = "393331234567@s.whatsapp.net";
const GRACE: &str = "441632960123@s.whatsapp.net";
const KATHERINE: &str = "4915112345678@s.whatsapp.net";
const MARGARET: &str = "14155550199@s.whatsapp.net";
const JONAS: &str = "491701111111@s.whatsapp.net";

/// How often each of them writes, and what they cannot stop saying.
const PEOPLE: [(&str, u32, &str); 6] = [
    (ADA, 30, "engine"),
    (ME, 26, "bruh"),
    (GRACE, 20, "nanosecond"),
    (KATHERINE, 14, "trajectory"),
    (MARGARET, 9, "priority"),
    (JONAS, 1, "hm"),
];

const LINES: [&str; 22] = [
    "bro what",
    "are you coming or not?",
    "no way 😭😭",
    "that is the funniest thing I have seen all week",
    "homework",
    "wait who finished the physics homework",
    "lunch?",
    "pizza pizza pizza",
    "I'm outside",
    "haha",
    "lmaooo",
    "send the photo",
    "sorry, fell asleep",
    "NO WAY",
    "game tonight? 🎮",
    "💀",
    "ok but hear me out, we rent a boat and just go for it this summer",
    "exam tomorrow and I know nothing 😭",
    "good morning ☀️",
    "https://www.youtube.com/watch?v=x",
    "bro that boat was a mistake 😂",
    "pizza later",
];

/// A generator that gives the same numbers every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % sides
    }
}

pub fn entries(now: i64) -> Vec<Entry> {
    let mut dice = Dice(42);
    let mut all: Vec<Entry> = Vec::new();
    let days = 110;
    let today = now - now.rem_euclid(86_400);
    for day in 0..days {
        // A quiet stretch in October, and more talk towards the end.
        if (28..32).contains(&day) {
            continue;
        }
        let talks = 2 + dice.roll(4) + day / 28;
        for _ in 0..talks {
            let hour =
                [8, 12, 13, 16, 17, 18, 19, 20, 20, 21, 21, 21, 22, 23, 1][dice.roll(15) as usize];
            let mut at =
                today - (days - day) as i64 * 86_400 + hour * 3_600 + dice.roll(3_000) as i64;
            let length = if day == 65 { 160 } else { 8 + dice.roll(40) };
            let mut who = 0;
            for _ in 0..length {
                if dice.roll(100) < 62 {
                    let mut pick = dice.roll(100) as u32;
                    who = PEOPLE
                        .iter()
                        .position(|(_, share, _)| {
                            let here = pick < *share;
                            pick = pick.saturating_sub(*share);
                            here
                        })
                        .unwrap_or(0);
                }
                at += 1 + dice.roll(if day == 65 { 4 } else { 40 }) as i64;
                let (id, _, word) = PEOPLE[who];
                let kind = match dice.roll(100) {
                    0..=4 => Kind::Sticker,
                    5..=7 => Kind::Photo,
                    8 if who == 2 => Kind::Voice {
                        seconds: 20 + dice.roll(120) as u32,
                    },
                    9 => Kind::Deleted,
                    10 => Kind::Gif,
                    _ => Kind::Text,
                };
                let text = match (kind, dice.roll(12)) {
                    (Kind::Text, 0) => word.to_owned(),
                    (Kind::Text, _) => LINES[dice.roll(LINES.len() as u64) as usize].to_owned(),
                    _ => String::new(),
                };
                let mut reactions = Vec::new();
                for (id, _, _) in PEOPLE {
                    if dice.roll(40) == 0 {
                        let emoji = ["😂", "❤️", "💀", "👍"][dice.roll(4) as usize];
                        reactions.push((id.to_owned(), emoji.to_owned()));
                    }
                }
                all.push(Entry {
                    at,
                    who: id.to_owned(),
                    kind,
                    text,
                    answers: None,
                    mentions: Vec::new(),
                    reactions,
                });
            }
        }
        if day % 9 == 0 {
            all.push(Entry {
                at: today - (days - day) as i64 * 86_400 + 75_000,
                who: ADA.to_owned(),
                kind: Kind::Call {
                    seconds: 1_500 + dice.roll(4_000),
                },
                text: String::new(),
                answers: None,
                mentions: Vec::new(),
                reactions: Vec::new(),
            });
        }
    }
    all.sort_by_key(|entry| entry.at);
    all
}

/// Opens the show over the sample group, at a scene: `wrapped`, `wrapped-3`,
/// `wrapped-3-open` for what a click there opens, `wrapped-direct` for a chat
/// of two.
pub fn open(app: &mut App, flag: &str) {
    let mut parts = flag.split('-').skip(1);
    let now = crate::util::now();
    let mut entries = entries(now);
    let mut next = parts.next();
    let chat = if next == Some("direct") {
        next = parts.next();
        entries.retain(|entry| entry.who == ADA || entry.who == ME);
        ADA
    } else {
        "120363012345678901@g.us"
    };
    let mut view = View::new(chat.to_owned(), 1);
    if next == Some("few") {
        entries.truncate(20);
    }
    let mut wrapped = wrap(&entries, &jiff::tz::TimeZone::system(), now);
    let mut year = 0;
    if let Some(wrapped) = &mut wrapped {
        // The sample group began to be kept here in September.
        wrapped.complete = false;
        year = wrapped.year.year.unwrap_or_default();
    }
    view.counted(1, Ok(wrapped.map(Arc::new)));
    if next == Some("loading") {
        app.year_load = Some(crate::wrapped::YearLoad {
            chat: chat.to_owned(),
            year,
            state: crate::wrapped::YearState::Loading {
                reached: Some(now - 150 * 86_400),
                added: 4_250,
                waiting: false,
            },
        });
    }
    if next == Some("video") {
        view.preview_video();
    }
    if let Some(slide) = next.and_then(|slide| slide.parse().ok()) {
        view.jump(slide, true);
        if parts.next().is_some() {
            view.open_first();
        }
    }
    app.wrapped = Some(view);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2, pos2, vec2};

    /// Plays the show in a window of its own time: `at` is the frame clock.
    struct Seat {
        app: App,
        ctx: egui::Context,
        size: Vec2,
        at: f64,
    }

    impl Seat {
        fn new(flag: &str, size: Vec2) -> Self {
            let mut app = crate::demo::tests::app();
            crate::demo::apply_flags(&mut app, Some(&format!("messages,{flag}")));
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            app.attach(&ctx);
            Self {
                app,
                ctx,
                size,
                at: 0.0,
            }
        }

        /// One frame, `later` seconds after the last. Returns what a screen
        /// reader finds in it.
        fn frame(&mut self, later: f64, events: Vec<Event>) -> Vec<(String, Pos2)> {
            self.at += later;
            let mut output = self.ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                    time: Some(self.at),
                    focused: true,
                    events,
                    ..Default::default()
                },
                |ui| {
                    let ctx = ui.ctx().clone();
                    self.app.background_frame(&ctx);
                    self.app.frame_ui(ui);
                },
            );
            output.textures_delta.clear();
            let scale = f64::from(self.ctx.pixels_per_point());
            output
                .platform_output
                .accesskit_update
                .map(|tree| {
                    tree.nodes
                        .iter()
                        .filter_map(|(_, node)| {
                            let bounds = node.bounds()?;
                            let middle = pos2(
                                ((bounds.x0 + bounds.x1) / 2.0 / scale) as f32,
                                ((bounds.y0 + bounds.y1) / 2.0 / scale) as f32,
                            );
                            Some((node.label()?.to_owned(), middle))
                        })
                        .collect()
                })
                .unwrap_or_default()
        }

        fn click(&mut self, at: Pos2) {
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(0.02, vec![Event::PointerMoved(at)]);
            self.frame(0.02, vec![button(true)]);
            self.frame(0.02, vec![button(false)]);
            self.frame(0.02, Vec::new());
        }

        fn key(&mut self, key: Key) {
            let event = |pressed| Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            self.frame(0.02, vec![event(true)]);
            self.frame(0.02, vec![event(false)]);
        }

        fn slide(&self) -> Option<usize> {
            self.app.wrapped.as_ref().map(View::slide)
        }
    }

    #[test]
    fn every_scene_plays_from_its_first_frame_to_its_last_in_any_window() {
        for flag in ["wrapped", "wrapped-direct"] {
            for size in [
                vec2(1180.0, 780.0),
                vec2(420.0, 640.0),
                vec2(2200.0, 1100.0),
            ] {
                let mut seat = Seat::new(flag, size);
                seat.frame(0.0, Vec::new());
                seat.frame(1.2, Vec::new());
                let mut last = 0;
                for scene in 0..16 {
                    for later in [0.0, 0.2, 0.3, 0.5, 1.0, 3.0] {
                        seat.frame(later, Vec::new());
                    }
                    let slide = seat.slide().expect("still on");
                    assert!(slide >= last, "{flag} {size}: back from {last} to {slide}");
                    last = slide;
                    let _ = scene;
                    seat.key(Key::ArrowRight);
                }
                assert!(last >= 11, "{flag} {size}: only {last} scenes");
                assert!(seat.app.wrapped.is_some(), "the last scene stays");
            }
        }
    }

    #[test]
    fn a_click_goes_on_or_back_and_escape_leaves() {
        let mut seat = Seat::new("wrapped", vec2(1180.0, 780.0));
        seat.frame(0.0, Vec::new());
        // Nothing to skip while the messages are read.
        seat.click(pos2(900.0, 600.0));
        assert_eq!(seat.slide(), Some(0));
        seat.frame(1.2, Vec::new());
        seat.frame(3.0, Vec::new());
        let nodes = seat.frame(0.1, Vec::new());
        let start = nodes
            .iter()
            .find(|(label, _)| label == "Let’s go")
            .expect("a start button")
            .1;
        seat.click(start);
        assert_eq!(seat.slide(), Some(1));
        seat.click(pos2(900.0, 500.0));
        assert_eq!(seat.slide(), Some(2));
        seat.click(pos2(80.0, 500.0));
        assert_eq!(seat.slide(), Some(1));
        seat.key(Key::ArrowRight);
        seat.key(Key::ArrowLeft);
        assert_eq!(seat.slide(), Some(1));
        seat.key(Key::Escape);
        assert_eq!(seat.slide(), None);
    }

    #[test]
    fn scenes_come_on_by_themselves_unless_held() {
        let mut seat = Seat::new("wrapped", vec2(1180.0, 780.0));
        seat.frame(0.0, Vec::new());
        seat.frame(1.2, Vec::new());
        seat.key(Key::ArrowRight);
        assert_eq!(seat.slide(), Some(1));
        for _ in 0..70 {
            seat.frame(0.1, Vec::new());
        }
        assert_eq!(seat.slide(), Some(1), "it lasts eight seconds");
        for _ in 0..20 {
            seat.frame(0.1, Vec::new());
        }
        assert_eq!(seat.slide(), Some(2));
        seat.key(Key::Space);
        for _ in 0..150 {
            seat.frame(0.1, Vec::new());
        }
        assert_eq!(seat.slide(), Some(2), "held");
    }

    #[test]
    fn a_persons_file_opens_and_closes_without_moving_on() {
        let mut seat = Seat::new("wrapped-7", vec2(1180.0, 780.0));
        seat.frame(0.0, Vec::new());
        seat.frame(1.2, Vec::new());
        seat.frame(3.0, Vec::new());
        let nodes = seat.frame(0.1, Vec::new());
        let grace = nodes
            .iter()
            .find(|(label, _)| label == "Grace")
            .expect("Grace's card")
            .1;
        seat.click(grace);
        assert!(seat.app.wrapped.as_ref().unwrap().is_open());
        seat.frame(1.0, Vec::new());
        seat.key(Key::Escape);
        assert!(!seat.app.wrapped.as_ref().unwrap().is_open());
        seat.click(grace);
        seat.frame(1.0, Vec::new());
        seat.click(pos2(20.0, 700.0));
        assert!(!seat.app.wrapped.as_ref().unwrap().is_open());
        assert_eq!(seat.slide(), Some(7), "closing a file is no step back");
    }

    /// Whether something named `label` is drawn inside the window.
    fn sees(nodes: &[(String, Pos2)], size: egui::Vec2, label: &str) -> bool {
        nodes
            .iter()
            .any(|(text, at)| text == label && Rect::from_min_size(Pos2::ZERO, size).contains(*at))
    }

    /// After @shauryajmathur.
    #[test]
    fn a_video_goes_into_its_own_chats_message_box() {
        for size in [vec2(1180.0, 780.0), vec2(410.0, 820.0)] {
            let mut seat = Seat::new("wrapped", size);
            for time in [0.0, 1.2, 3.0] {
                seat.frame(time, Vec::new());
            }
            let nodes = seat.frame(0.1, Vec::new());
            assert!(sees(&nodes, size, "Load entire year"));
            assert!(sees(&nodes, size, "Make a video"));
            let chat = seat.app.wrapped.as_ref().unwrap().chat.clone();
            let path = std::path::PathBuf::from("Wrapped.mp4");
            seat.app
                .actions
                .push(crate::model::Action::StageWrappedVideo {
                    chat: chat.clone(),
                    path: path.clone(),
                });
            seat.frame(0.1, Vec::new());
            assert!(seat.app.wrapped.is_none());
            assert_eq!(seat.app.open_chat.as_ref(), Some(&chat));
            assert!(matches!(
                seat.app.pending.as_slice(),
                [crate::app::Staged { item: crate::app::Pending::File(file), .. }] if *file == path
            ));
        }
    }

    /// The year can be fetched from the chat itself too, where a line under
    /// the header says how far it is.
    #[test]
    fn a_year_loads_from_the_chats_menu() {
        let size = vec2(1180.0, 780.0);
        let mut seat = Seat::new("chat", size);
        let nodes = seat.frame(0.0, Vec::new());
        assert!(!sees(&nodes, size, "Stop loading"));
        let chat = seat.app.open_chat.clone().unwrap();
        let year = crate::wrapped::latest_year();
        let ask = crate::model::Action::LoadYear(chat.clone(), year);
        seat.app.actions.push(ask);
        seat.frame(0.1, Vec::new());
        let nodes = seat.frame(0.1, Vec::new());
        let at = nodes
            .iter()
            .find(|(text, _)| text == "Stop loading")
            .unwrap()
            .1;

        // Another chat's takes its place, and says so.
        let other = seat
            .app
            .chats
            .iter()
            .find(|known| known.id != chat && !known.locked)
            .unwrap()
            .id
            .clone();
        let ask = crate::model::Action::LoadYear(other.clone(), year);
        seat.app.actions.push(ask);
        seat.frame(0.1, Vec::new());
        assert_eq!(seat.app.year_load.as_ref().unwrap().chat, other);
        let said = &seat.app.toasts.last().unwrap().message;
        assert!(said.starts_with("Stopped loading "), "{said}");
        let nodes = seat.frame(0.1, Vec::new());
        assert!(!sees(&nodes, size, "Stop loading"), "it is not this chat's");

        seat.app
            .actions
            .push(crate::model::Action::LoadYear(chat, year));
        seat.frame(0.1, Vec::new());
        seat.frame(0.1, Vec::new());
        seat.click(at);
        assert!(seat.app.year_load.is_none());
    }

    /// Escape and the button both end the making of a video, and the show is
    /// where it was.
    #[test]
    fn a_video_can_be_called_off() {
        let size = vec2(1180.0, 780.0);
        for escape in [true, false] {
            let mut seat = Seat::new("wrapped-video", size);
            for time in [0.0, 1.2, 0.1, 0.1] {
                seat.frame(time, Vec::new());
            }
            let nodes = seat.frame(0.1, Vec::new());
            assert!(sees(&nodes, size, "Cancel"));
            if escape {
                seat.key(Key::Escape);
            } else {
                let at = nodes.iter().find(|(text, _)| text == "Cancel").unwrap().1;
                seat.click(at);
            }
            let nodes = seat.frame(3.0, Vec::new());
            assert!(sees(&nodes, size, "Make a video"));
            assert!(seat.app.toasts.is_empty(), "nobody has to be told");
        }
    }

    /// The year is fetched while the show, or anything else, goes on; the
    /// cover says how far it is, and can stop it.
    #[test]
    fn a_year_loads_beside_the_show() {
        use crate::wrapped::{YearLoad, YearState};
        let size = vec2(1180.0, 780.0);
        let mut seat = Seat::new("wrapped", size);
        for time in [0.0, 1.2, 3.0] {
            seat.frame(time, Vec::new());
        }
        let nodes = seat.frame(0.1, Vec::new());
        let at = nodes
            .iter()
            .find(|(text, _)| text == "Load entire year")
            .unwrap()
            .1;
        seat.click(at);
        let load = seat.app.year_load.clone().expect("it is asked for");
        let chat = seat.app.wrapped.as_ref().unwrap().chat.clone();
        assert_eq!(load.chat, chat);
        let nodes = seat.frame(0.1, Vec::new());
        assert!(sees(&nodes, size, "Stop loading"));
        assert!(!sees(&nodes, size, "Load entire year"));

        // News of a year nobody asked for, or of one that was stopped.
        let told = |chat: &str, state| YearLoad {
            chat: chat.to_owned(),
            year: load.year,
            state,
        };
        let done = YearState::Done {
            added: 1_200,
            whole: true,
        };
        seat.app.year_loaded(told("somebody@s.whatsapp.net", done));
        assert!(seat.app.year_load.is_some());

        // On the cover, the end counts the chat again.
        seat.app.year_loaded(told(&chat, done));
        assert!(seat.app.year_load.is_none());
        let said = &seat.app.toasts.last().unwrap().message;
        assert!(said.ends_with("is here, 1,200 more messages"), "{said}");
        assert!(seat.app.wrapped.as_ref().unwrap().slide() == 0);

        // In the middle of the show it does not start over.
        let mut seat = Seat::new("wrapped-6", size);
        seat.frame(0.0, Vec::new());
        seat.frame(1.2, Vec::new());
        seat.app.year_load = Some(load.clone());
        seat.app
            .year_loaded(told(&chat, YearState::Silent { added: 90 }));
        assert_eq!(seat.app.wrapped.as_ref().unwrap().slide(), 6);
        assert!(
            seat.app
                .toasts
                .last()
                .unwrap()
                .message
                .contains("stopped answering")
        );
    }

    #[test]
    fn the_card_lands_in_the_chats_message_box() {
        let mut seat = Seat::new("wrapped", vec2(1180.0, 780.0));
        let chat = "120363012345678901@g.us".to_owned();
        let image = egui::ColorImage::filled([9, 16], egui::Color32::RED);
        seat.app.actions.push(crate::model::Action::StageWrapped {
            chat: chat.clone(),
            image: Arc::new(image),
        });
        seat.frame(0.1, Vec::new());
        assert!(seat.app.wrapped.is_none());
        assert_eq!(seat.app.open_chat.as_ref(), Some(&chat));
        assert!(matches!(
            seat.app.pending.as_slice(),
            [crate::app::Staged {
                item: crate::app::Pending::Picture {
                    width: 9,
                    height: 16,
                    ..
                },
                ..
            }]
        ));
    }
}
