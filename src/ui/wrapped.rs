//! Custom: "Wrapped", a chat's year as a show in the whole window.
//!
//! A row of scenes, each with its own colours, played like a story: they come
//! on by themselves, a click or an arrow key goes on or back, Space holds
//! one still, Escape leaves. The numbers are [`crate::wrapped`]'s; here they
//! only move.

mod card;
mod copy;
mod gl;
mod scenes;
mod stage;
mod video;

use std::sync::{Arc, Mutex};

use egui::{Color32, Key, Modifiers, Pos2, Rect, Sense, vec2};

use crate::app::App;
use crate::model::{Action, ChatId, ChatKind};
use crate::theme::{self, Icon};
use crate::wrapped::{ME, Report, Wrapped};
use gl::{Bubble, Ground, Tail, Tones};
use scenes::{Ask, Hand, Slide, Subject};
use stage::{COLORS, Cast, Member, Stage, ease};

/// How long the messages are at least counted: less would only flicker.
const COUNTING: f64 = 1.1;
/// How long one scene takes to flow over the last.
const FLOW: f32 = 0.85;

enum Phase {
    Counting,
    Ready(Arc<Wrapped>),
    /// Why there is nothing to show.
    Nothing(String),
}

/// A show that is on.
pub struct View {
    pub chat: ChatId,
    request: u64,
    phase: Phase,
    watching: Arc<()>,
    message: Option<String>,
    movie: Option<video::Movie>,
    cast: Cast,
    /// Show everything instead of the year.
    whole: bool,
    slide: usize,
    /// When it opened and when the scene came on, by the frame clock.
    opened: Option<f64>,
    since: f64,
    /// When the last frame was drawn.
    last: Option<f64>,
    /// The scene before, and where the new one spreads from.
    before: Tones,
    from: Option<Pos2>,
    /// How long the scene has played, while nobody held it.
    played: f32,
    held: bool,
    hand: Hand,
    /// What the photographed card is for, and the photograph.
    pose: Option<(Ask, u8)>,
    photo: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
}

/// The ground everything opens on.
const DUSK: Tones = [
    Color32::from_rgb(0x24, 0x13, 0x3f),
    Color32::from_rgb(0x36, 0x1f, 0x5e),
    Color32::from_rgb(0x18, 0x0b, 0x2c),
];

impl View {
    pub fn new(chat: ChatId, request: u64) -> Self {
        Self {
            chat,
            request,
            phase: Phase::Counting,
            watching: Arc::new(()),
            message: None,
            movie: None,
            cast: Cast::new(),
            whole: false,
            slide: 0,
            opened: None,
            since: 0.0,
            last: None,
            before: DUSK,
            from: None,
            played: 0.0,
            held: false,
            hand: Hand::default(),
            pose: None,
            photo: Arc::default(),
        }
    }

    pub(crate) fn watching(&self) -> std::sync::Weak<()> {
        Arc::downgrade(&self.watching)
    }
    pub(crate) fn progress(&mut self, request: u64, message: String) {
        if self.request == request {
            self.message = Some(message);
        }
    }

    /// Takes the worker's answer, if it is to this show's question.
    pub fn counted(&mut self, request: u64, result: Result<Option<Arc<Wrapped>>, String>) {
        if request == self.request {
            self.phase = match result {
                Ok(Some(wrapped)) => Phase::Ready(wrapped),
                Ok(None) => {
                    Phase::Nothing("Wrapped needs at least 50 messages in one year.".into())
                }
                Err(error) => Phase::Nothing(error),
            };
        }
    }

    #[cfg(feature = "demo")]
    pub(crate) fn preview_video(&mut self) {
        self.hand.ask = Some(Ask::Video);
    }

    /// Goes straight to a scene, for screenshots and tests.
    #[cfg(any(test, feature = "demo"))]
    pub fn jump(&mut self, slide: usize, held: bool) {
        self.slide = slide;
        self.held = held;
    }

    #[cfg(test)]
    pub fn slide(&self) -> usize {
        self.slide
    }

    #[cfg(test)]
    pub fn is_open(&self) -> bool {
        self.hand.open.is_some()
    }

    #[cfg(any(test, feature = "demo"))]
    pub fn open_first(&mut self) {
        self.hand.open = Some((0, 1.2));
    }
}

/// Everybody's name, colour and picture. Names are first names where that
/// says who is meant; the show is made to be passed round, so this account
/// goes by its own name in it too.
fn cast(app: &mut App, report: &Report) -> Cast {
    let me = app.me.clone().unwrap_or_default();
    let mine = app.me_name.clone();
    let full: Vec<(String, String, String)> = report
        .people
        .iter()
        .map(|person| {
            if person.who == ME {
                let name = mine.clone().unwrap_or_else(|| "You".to_owned());
                (ME.to_owned(), me.clone(), name)
            } else {
                (
                    person.who.clone(),
                    person.who.clone(),
                    app.display_name(&person.who),
                )
            }
        })
        .collect();
    let first = |name: &str| -> String {
        let name = name.trim().trim_start_matches('~');
        // A number is no name to shorten.
        if name.starts_with('+') || name.starts_with(|c: char| c.is_ascii_digit()) {
            return name.to_owned();
        }
        let word = name.split_whitespace().next().unwrap_or(name);
        let mut letters = word.chars();
        letters.next().map_or_else(String::new, |initial| {
            initial.to_uppercase().chain(letters).collect()
        })
    };
    full.iter()
        .enumerate()
        .map(|(rank, (who, id, name))| {
            let short = first(name);
            let shared = full
                .iter()
                .filter(|(_, _, other)| first(other) == short)
                .count();
            (
                who.clone(),
                Member {
                    id: id.clone(),
                    name: if shared > 1 {
                        name.trim_start_matches('~').to_owned()
                    } else {
                        short
                    },
                    color: COLORS[rank % COLORS.len()],
                    picture: app.avatar(id),
                },
            )
        })
        .collect()
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let Some(mut view) = app.wrapped.take() else {
        return;
    };
    if play(&mut view, app, ui) && app.wrapped.is_none() {
        app.wrapped = Some(view);
    }
}

/// Plays one frame. Returns whether the show goes on.
fn play(view: &mut View, app: &mut App, ui: &mut egui::Ui) -> bool {
    let ctx = ui.ctx().clone();
    let screen = ctx.content_rect();
    let now = ctx.input(|input| input.time);
    // A window that was hidden for a while has not been watched.
    let dt = (now - view.last.replace(now).unwrap_or(now)).clamp(0.0, 0.1) as f32;
    let opened = *view.opened.get_or_insert_with(|| {
        view.since = now;
        now
    });
    let still = !crate::motion::plays(&ctx);
    if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
        if view.movie.take().is_some() {
            return true;
        }
        // Escape closes what is open first.
        if view.hand.open.take().is_none() {
            return false;
        }
    }
    // Under everything: a click that nothing else wants goes on, or back.
    let behind = ui.interact(screen, egui::Id::unique("wrapped-behind"), Sense::click());
    let unit = (screen.height() / 700.0).min(screen.width() / 620.0);
    let Some(chat) = app.chat(&view.chat).cloned() else {
        return false;
    };
    if chat.locked {
        return false;
    }
    let ready = match &view.phase {
        Phase::Ready(wrapped) if now - opened >= COUNTING || still => Some(Arc::clone(wrapped)),
        _ => None,
    };
    let palette = app.palette;
    let clock = (now - opened) as f32;
    let Some(wrapped) = ready else {
        waiting(view, ui, screen, unit, clock);
        if matches!(view.phase, Phase::Nothing(_)) {
            let today = jiff::tz::TimeZone::system().to_datetime(jiff::Timestamp::now());
            let year = today.year() - i16::from(today.month() == 1);
            let rect = Rect::from_center_size(
                screen.center() + vec2(0.0, 130.0 * unit),
                vec2(254.0, 46.0) * unit,
            );
            let response = ui
                .interact(rect, egui::Id::unique("wrapped-load-empty"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.painter().rect_filled(
                rect,
                23.0 * unit,
                Color32::from_white_alpha(if response.hovered() { 70 } else { 40 }),
            );
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Load entire year",
                theme::semibold(19.0 * unit),
                Color32::WHITE,
            );
            if response.clicked() {
                app.actions
                    .push(Action::LoadWrappedYear(view.chat.clone(), year));
            }
        }
        crate::motion::request_frame(&ctx);
        return !close(ui, screen, unit, 1.0);
    };
    let report = match &wrapped.all {
        Some(all) if view.whole => all,
        _ => &wrapped.year,
    };
    if view.cast.is_empty() {
        view.cast = cast(app, report);
        view.since = now;
        view.from = None;
    }
    // Pictures arrive while the show is on.
    for member in view
        .cast
        .values_mut()
        .filter(|member| member.picture.is_none())
    {
        member.picture = app.avatar(&member.id);
    }
    let programme = Slide::programme(report, chat.kind == ChatKind::Group);
    view.slide = view.slide.min(programme.len() - 1);
    let slide = programme[view.slide];
    let scene = slide.scene();

    // Seconds since the scene came on; without motion, long enough ago for
    // everything to have landed.
    let t = if still {
        60.0
    } else {
        (now - view.since) as f32
    };
    let spread = ease(t / FLOW).max(if still { 1.0 } else { 0.0 });
    let from = view.from.unwrap_or(screen.center_bottom());
    let picture = app.avatar(&view.chat);
    let title = app.chat_title(&chat);
    let about = Subject {
        report,
        title: &title,
        chat: &view.chat,
        picture: picture.as_deref(),
        group: chat.kind == ChatKind::Group,
        both: wrapped.all.is_some(),
    };
    if let Some(movie) = &mut view.movie {
        match movie.draw(ui, app, &about, &view.cast) {
            Ok(true) => {}
            Ok(false) => view.movie = None,
            Err(why) => {
                app.toast_error(why);
                view.movie = None;
            }
        }
        return true;
    }
    ui.painter().add(gl::ground(
        screen,
        Ground {
            tones: scene.tones,
            before: view.before,
            spread,
            from,
            time: clock,
            opacity: 1.0,
        },
    ));
    if !gl_available() {
        ui.painter().rect_filled(screen, 0.0, scene.tones[0]);
    }
    // The click that closes a file or an award is spent on that.
    let was_open;
    {
        let mut stage = Stage {
            ui,
            palette: &palette,
            cast: &view.cast,
            scene,
            screen,
            unit,
            w: screen.width() / unit,
            h: screen.height() / unit,
            // The scene plays once its colour has reached the middle.
            t: t - 0.18,
            clock,
        };
        view.hand.posing = view.pose.is_some();
        was_open = view.hand.open.is_some();
        slide.play(&mut stage, &about, &mut view.hand);
        if slide == Slide::Cover
            && !view.whole
            && let Some(message) = view.message.as_deref()
        {
            stage.say(
                message,
                (stage.w / 2.0, stage.h - 26.0),
                egui::Align2::CENTER_CENTER,
                stage.small(16.0),
                stage.w * 0.94,
                Color32::WHITE,
                0.2,
            );
        }
    }
    if view.pose.is_some() {
        photograph(view, app, &ctx, &title);
        ctx.request_repaint();
        return true;
    }

    // How far along the show is.
    let pressed = behind.is_pointer_button_down_on() && now - view.since > 0.4;
    let watching =
        ctx.input(|input| input.focused) && !pressed && !view.held && view.hand.open.is_none();
    let length = slide.length();
    if watching && !still && length.is_some() {
        view.played += dt;
    }
    let along = length.map_or_else(|| ease(t / 0.4), |length| view.played / length);
    let ink = scene.ink;
    progress(ui, screen, unit, ink, &programme, view.slide, along);
    if view.hand.open.is_none() && close(ui, screen, unit, 1.0) {
        return false;
    }

    let last = programme.len() - 1;
    let (mut forward, mut back) = ctx.input_mut(|input| {
        (
            input.consume_key(Modifiers::NONE, Key::ArrowRight)
                || input.consume_key(Modifiers::NONE, Key::ArrowDown)
                || input.consume_key(Modifiers::NONE, Key::Enter),
            input.consume_key(Modifiers::NONE, Key::ArrowLeft)
                || input.consume_key(Modifiers::NONE, Key::ArrowUp),
        )
    });
    if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Space)) {
        view.held = !view.held;
    }
    if was_open || view.hand.open.is_some() {
        if forward || back {
            view.hand.open = None;
        }
        (forward, back) = (false, false);
    } else if behind.clicked()
        && let Some(at) = behind.interact_pointer_pos()
    {
        if at.x < screen.left() + screen.width() * 0.28 {
            back = true;
        } else {
            forward = true;
        }
        view.from = Some(at);
    } else if forward {
        view.from = Some(screen.right_center());
    } else if back {
        view.from = Some(screen.left_center());
    }
    if length.is_some_and(|length| view.played >= length) && view.slide < last {
        forward = true;
        view.from = Some(screen.center_bottom());
    }
    let mut to = None;
    match view.hand.ask.take() {
        Some(Ask::Video) => {
            view.movie = Some(video::Movie::new(
                &ctx,
                &about,
                app.account().dirs.cache.join("wrapped-exports"),
                view.hand.rivals,
            ));
            ctx.request_repaint();
        }
        Some(Ask::Year) => {
            if let Some(year) = report.year {
                app.actions
                    .push(Action::LoadWrappedYear(view.chat.clone(), year));
            }
        }
        Some(Ask::Next) => {
            forward = true;
            view.from = ctx.input(|input| input.pointer.latest_pos());
        }
        Some(Ask::Replay) => to = Some(0),
        Some(Ask::Whole(whole)) => {
            view.whole = whole;
            view.cast.clear();
            view.hand = Hand::default();
            to = Some(0);
        }
        Some(ask @ (Ask::Copy | Ask::Save | Ask::Send)) => view.pose = Some((ask, 0)),
        None => {}
    }
    if forward && view.slide < last {
        to = Some(view.slide + 1);
    } else if back {
        to = Some(view.slide.saturating_sub(1));
    }
    if let Some(to) = to {
        view.slide = to;
        view.since = now;
        view.played = 0.0;
        view.before = scene.tones;
        view.held = false;
        view.hand.open = None;
        view.hand.card = None;
    }
    if !still || view.pose.is_some() {
        crate::motion::request_frame(&ctx);
    }
    true
}

/// Whether the grounds and bubbles can be drawn. Tests have no window.
fn gl_available() -> bool {
    !cfg!(test)
}

/// Three bubbles typing while the messages are counted, or what there is to
/// say instead of a show.
fn waiting(view: &View, ui: &mut egui::Ui, screen: Rect, unit: f32, clock: f32) {
    ui.painter().rect_filled(screen, 0.0, DUSK[0]);
    ui.painter().add(gl::ground(
        screen,
        Ground {
            tones: DUSK,
            before: DUSK,
            spread: 1.0,
            from: screen.center(),
            time: clock,
            opacity: ease(clock / 0.35),
        },
    ));
    let cream = Color32::from_rgb(255, 246, 230);
    let text = |text: &str, y: f32, font| {
        let galley = ui.painter().layout(
            text.to_owned(),
            font,
            cream,
            (screen.width() * 0.8).min(560.0 * unit),
        );
        let at = screen.center() + vec2(-galley.size().x / 2.0, y * unit);
        ui.painter().galley(at, galley, cream);
    };
    if let Phase::Nothing(why) = &view.phase {
        text("Nothing to unwrap", -60.0, theme::wrapped(44.0 * unit));
        text(why, 10.0, theme::semibold(20.0 * unit));
        if let Some(message) = &view.message {
            text(message, 70.0, theme::semibold(16.0 * unit));
        }
        return;
    }
    let shown = stage::spring(clock / 0.7);
    let middle = screen.center() - vec2(0.0, 40.0 * unit);
    ui.painter().add(gl::bubbles(
        screen,
        vec![
            Bubble::new(
                middle,
                vec2(220.0, 128.0) * unit * shown.max(0.01),
                COLORS[0],
            )
            .radius(56.0 * unit)
            .tail(Tail::Left),
        ],
    ));
    let dots = (0..3)
        .map(|dot| {
            let up = (clock * 6.5 - dot as f32 * 0.8).sin().max(0.0) * 16.0;
            Bubble::new(
                middle + vec2((dot as f32 - 1.0) * 46.0, -up) * unit,
                vec2(30.0, 30.0) * unit * shown.max(0.01),
                cream,
            )
            .shadow(0.2)
        })
        .collect();
    ui.painter().add(gl::bubbles(screen, dots));
    if let Some(message) = &view.message {
        text(message, 62.0, theme::semibold(23.0 * unit));
        text(
            "Keep your phone online. Esc to cancel.",
            110.0,
            theme::semibold(16.0 * unit),
        );
    } else {
        text("Reading the receipts…", 62.0, theme::wrapped(30.0 * unit));
    }
}

/// The row of dashes along the top.
fn progress(
    ui: &egui::Ui,
    screen: Rect,
    unit: f32,
    ink: Color32,
    programme: &[Slide],
    current: usize,
    along: f32,
) {
    let inset = theme::titlebar_inset(ui.ctx()).max(14.0);
    let (left, right) = (screen.left() + 24.0 * unit, screen.right() - 70.0 * unit);
    let gap = 5.0 * unit;
    let count = programme.len() as f32;
    let wide = (right - left - gap * (count - 1.0)) / count;
    for index in 0..programme.len() {
        let x = left + (wide + gap) * index as f32;
        let rect = Rect::from_min_size(
            egui::pos2(x, screen.top() + inset + 8.0 * unit),
            vec2(wide, 4.0 * unit),
        );
        ui.painter()
            .rect_filled(rect, rect.height(), ink.gamma_multiply(0.24));
        let filled = match index.cmp(&current) {
            std::cmp::Ordering::Less => 1.0,
            std::cmp::Ordering::Equal => along.clamp(0.0, 1.0),
            std::cmp::Ordering::Greater => 0.0,
        };
        if filled > 0.0 {
            let rect = rect.with_max_x(rect.left() + rect.width() * filled);
            ui.painter()
                .rect_filled(rect, rect.height(), ink.gamma_multiply(0.92));
        }
    }
}

/// The way out, in the corner. Returns whether it was taken.
fn close(ui: &mut egui::Ui, screen: Rect, unit: f32, opacity: f32) -> bool {
    let inset = theme::titlebar_inset(ui.ctx()).max(14.0);
    let rect = Rect::from_center_size(
        egui::pos2(
            screen.right() - 36.0 * unit,
            screen.top() + inset + 10.0 * unit,
        ),
        vec2(38.0, 38.0) * unit,
    );
    let response = ui
        .interact(rect, egui::Id::unique("wrapped-close"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Close"));
    let hover = ui
        .ctx()
        .animate_bool_with_time(response.id, response.hovered(), 0.12);
    ui.painter().circle_filled(
        rect.center(),
        rect.width() / 2.0,
        Color32::from_black_alpha(((46.0 + 50.0 * hover) * opacity) as u8),
    );
    theme::paint_icon(ui, Icon::X, rect, 19.0 * unit, Color32::WHITE);
    response.clicked()
}

/// Takes the card's picture out of the window: the frame after the buttons
/// have stepped aside is photographed and cut to the card.
fn photograph(view: &mut View, app: &mut App, ctx: &egui::Context, title: &str) {
    let Some((ask, step)) = view.pose else {
        return;
    };
    if step == 1 {
        let photo = Arc::clone(&view.photo);
        ctx.request_screenshot(move |image| {
            *photo.lock().unwrap_or_else(|p| p.into_inner()) = Some(image);
        });
    }
    view.pose = Some((ask, step.saturating_add(1)));
    let taken = view.photo.lock().unwrap_or_else(|p| p.into_inner()).take();
    let Some(image) = taken else {
        // A window that never answers does not hold the show up for good.
        if step == u8::MAX {
            view.pose = None;
        }
        return;
    };
    view.pose = None;
    let Some(card) = view.hand.card else {
        return;
    };
    let image = cut(&image, card, ctx.pixels_per_point());
    match ask {
        Ask::Copy => {
            ctx.copy_image(image);
            app.toast("Picture copied");
        }
        Ask::Save => app.actions.push(Action::SaveWrapped {
            image: Arc::new(image),
            name: format!("{title} wrapped.png"),
        }),
        Ask::Send => {
            app.actions.push(Action::StageWrapped {
                chat: view.chat.clone(),
                image: Arc::new(image),
            });
        }
        Ask::Next | Ask::Replay | Ask::Whole(_) | Ask::Video | Ask::Year => {}
    }
}

/// The part of `image` under `rect`, given in points.
fn cut(image: &egui::ColorImage, rect: Rect, scale: f32) -> egui::ColorImage {
    let [wide, high] = image.resolution();
    let edge = |value: f32, most: usize| ((value * scale).round().max(0.0) as usize).min(most);
    let (left, right) = (edge(rect.left(), wide), edge(rect.right(), wide));
    let (top, bottom) = (edge(rect.top(), high), edge(rect.bottom(), high));
    let pixels: Vec<Color32> = (top..bottom)
        .flat_map(|y| {
            image.pixels()[y * wide + left..y * wide + right]
                .iter()
                .copied()
        })
        .collect();
    egui::ColorImage::new([right - left, bottom - top], pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_photograph_is_cut_to_the_card() {
        let pixels = (0..12).map(|n| Color32::from_gray(n * 10)).collect();
        let image = egui::ColorImage::new([4, 3], pixels);
        let card = Rect::from_min_max(egui::pos2(0.5, 0.5), egui::pos2(1.5, 1.5));
        let cut = cut(&image, card, 2.0);
        assert_eq!(cut.resolution(), [2, 2]);
        let grays: Vec<u8> = cut.pixels().iter().map(|pixel| pixel.r()).collect();
        assert_eq!(grays, [50, 60, 90, 100]);
    }
}
