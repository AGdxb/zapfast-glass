//! The scenes of a show, one function each.

use std::f32::consts::{PI, TAU};

use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Shape, Stroke, pos2, vec2};
use jiff::civil::Date;

use super::copy;
use super::gl::{Bubble, Tail};
use super::stage::{Scene, Stage, ease, noise, on, spring, thousands};
use crate::theme::Icon;
use crate::wrapped::{Person, Report, Who, YearState};

/// What a show is about.
pub struct Subject<'a> {
    pub report: &'a Report,
    pub title: &'a str,
    pub chat: &'a str,
    pub picture: Option<&'a std::path::Path>,
    pub group: bool,
    /// Whether there is more than the year to look at.
    pub both: bool,
    /// Whether the year is all here; `None` over all the years.
    pub load: Option<Year>,
}

/// What clicks have chosen, and what a scene asks of the show.
#[derive(Default)]
pub struct Hand {
    /// The person or award that is open, and since when on the scene's clock.
    pub open: Option<(usize, f32)>,
    pub rivals: Option<[usize; 2]>,
    pub ask: Option<Ask>,
    /// The card alone is being photographed.
    pub posing: bool,
    pub filming: bool,
    /// Where the card lies, in points.
    pub card: Option<Rect>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The rest of this year, from the phone.
    LoadYear(i16),
    StopYear,
    Video,
    Next,
    Whole(bool),
    Replay,
    Copy,
    Save,
    Send,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slide {
    Cover,
    Volume,
    Months,
    Clock,
    Streak,
    Records,
    Ranking,
    People,
    Duos,
    Words,
    Catchphrases,
    Emoji,
    Media,
    Awards,
    Versus,
    Finale,
}

const CREAM: Color32 = Color32::from_rgb(255, 246, 230);

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const fn scene(base: u32, light: u32, deep: u32, ink: Color32, pop: u32) -> Scene {
    Scene {
        tones: [rgb(base), rgb(light), rgb(deep)],
        ink,
        pop: rgb(pop),
    }
}

impl Slide {
    /// The scenes this report has something to say in.
    pub fn programme(report: &Report, group: bool) -> Vec<Self> {
        let several = report.people.len() > 1;
        let signatures = report
            .people
            .iter()
            .filter(|person| !person.signature.is_empty())
            .count();
        [
            (Self::Cover, true),
            (Self::Volume, true),
            (Self::Months, copy::columns(report).len() >= 3),
            (Self::Clock, true),
            (Self::Streak, report.streak.days >= 3),
            (Self::Records, report.silence.is_some()),
            (Self::Ranking, several),
            (Self::People, several),
            (
                Self::Duos,
                group && report.people.len() > 2 && !report.duos.is_empty(),
            ),
            (Self::Words, report.top_words.len() >= 6),
            (Self::Catchphrases, signatures >= 2),
            (Self::Emoji, !report.top_emoji.is_empty()),
            (Self::Media, copy::media(report).len() >= 3),
            (Self::Awards, report.awards.len() >= 4 && group),
            (Self::Versus, several),
            (Self::Finale, true),
        ]
        .into_iter()
        .filter_map(|(slide, told)| told.then_some(slide))
        .collect()
    }

    pub fn scene(self) -> Scene {
        match self {
            Self::Cover | Self::Finale => scene(0x3d2bff, 0x6450ff, 0x2413c9, CREAM, 0xffd23f),
            Self::Volume => scene(0xff5a36, 0xff7f50, 0xe23a17, CREAM, 0xffe066),
            Self::Months => scene(0x00806f, 0x14a18a, 0x005f55, CREAM, 0xffc93c),
            Self::Clock => scene(0x1b1650, 0x2c2478, 0x3d339c, rgb(0xefeaff), 0xffb84d),
            Self::Streak => scene(0xf5317f, 0xff66a3, 0xcf1363, CREAM, 0xffe14d),
            Self::Records => scene(0x4a1259, 0x6d1f7f, 0x340a40, rgb(0xffeafb), 0xff8ad1),
            Self::Ranking => scene(0xffc523, 0xffd95e, 0xf5a800, rgb(0x3a1500), 0xe8322b),
            Self::People => scene(0xffeeda, 0xfff6ea, 0xffd9b0, rgb(0x331136), 0xf5317f),
            Self::Duos => scene(0x1787f5, 0x47a6ff, 0x0b67cf, CREAM, 0xffe14d),
            Self::Words => scene(0x10924f, 0x25b368, 0x08713a, CREAM, 0xffe066),
            Self::Catchphrases => scene(0xf2e9ff, 0xfaf6ff, 0xd9c5ff, rgb(0x2a1152), 0x7a2cf0),
            Self::Emoji => scene(0x8730e8, 0xa257f7, 0x6a18c4, CREAM, 0xffe14d),
            Self::Media => scene(0x0f4c81, 0x1f6dae, 0x0a355c, CREAM, 0xff8552),
            Self::Awards => scene(0x9c1636, 0xbd2a4d, 0x760b25, CREAM, 0xffce4f),
            Self::Versus => scene(0x201038, 0x33205a, 0x120720, CREAM, 0xffe14d),
        }
    }

    /// How long it plays before the next one comes on by itself; scenes with
    /// something to click wait.
    pub fn length(self) -> Option<f32> {
        match self {
            Self::Cover | Self::People | Self::Awards | Self::Versus | Self::Finale => None,
            Self::Volume | Self::Clock | Self::Streak => Some(8.0),
            Self::Records | Self::Ranking | Self::Catchphrases => Some(10.0),
            _ => Some(9.0),
        }
    }

    pub fn play(self, s: &mut Stage<'_>, about: &Subject<'_>, hand: &mut Hand) {
        match self {
            Self::Cover => cover(s, about, hand),
            Self::Volume => volume(s, about),
            Self::Months => months(s, about),
            Self::Clock => clock(s, about),
            Self::Streak => streak(s, about),
            Self::Records => records(s, about),
            Self::Ranking => ranking(s, about),
            Self::People => people(s, about, hand),
            Self::Duos => duos(s, about),
            Self::Words => words(s, about),
            Self::Catchphrases => catchphrases(s, about),
            Self::Emoji => emoji(s, about),
            Self::Media => media(s, about),
            Self::Awards => awards(s, about, hand),
            Self::Versus => versus(s, about, hand),
            Self::Finale => super::card::finale(s, about, hand),
        }
    }
}

pub fn mix(a: Color32, b: Color32, share: f32) -> Color32 {
    a.lerp_to_gamma(b, share)
}

/// Lands, bounces twice and lies still.
fn bounce(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let (n, d) = (7.5625, 2.75);
    if x < 1.0 / d {
        n * x * x
    } else if x < 2.0 / d {
        let x = x - 1.5 / d;
        n * x * x + 0.75
    } else if x < 2.5 / d {
        let x = x - 2.25 / d;
        n * x * x + 0.9375
    } else {
        let x = x - 2.625 / d;
        n * x * x + 0.984_375
    }
}

fn counted(target: u32, shown: f32) -> u32 {
    (f64::from(target) * f64::from(ease(shown))).round() as u32
}

/// The two lines most scenes open with.
fn heading(s: &Stage<'_>, title: &str, line: &str, y: f32) {
    let ink = s.scene.ink;
    let size = s.fit(title, 62.0, s.w * 0.88);
    s.title(
        title,
        (s.w / 2.0, y),
        Align2::CENTER_CENTER,
        size,
        s.w * 0.94,
        ink,
        0.15,
    );
    if !line.is_empty() {
        s.say(
            line,
            (s.w / 2.0, y + size * 0.5 + 14.0),
            Align2::CENTER_TOP,
            s.small(21.0),
            s.w * 0.8,
            s.scene.dim(),
            0.55,
        );
    }
}

fn cover(s: &mut Stage<'_>, about: &Subject<'_>, hand: &mut Hand) {
    let (cx, h) = (s.w / 2.0, s.h);
    let colors: Vec<Color32> = about
        .report
        .people
        .iter()
        .take(8)
        .map(|p| s.color(&p.who))
        .collect();
    let report = about.report;
    for i in 0..17_u32 {
        let around = i as f32 / 17.0 * TAU + noise(i) * 0.12;
        let x = cx + around.cos() * s.w * (0.45 + 0.05 * noise(i + 40));
        let y = h * 0.5 + around.sin() * h * (0.42 + 0.06 * noise(i + 80));
        let high = 58.0 + 44.0 * noise(i + 120);
        let landed = spring(s.go(0.05 + 0.05 * i as f32, 1.2));
        let bob = (s.clock * 0.8 + i as f32 * 1.7).sin() * 8.0;
        let color = colors[i as usize % colors.len().max(1)];
        let center = s.at(x, y + bob + (1.0 - landed) * h * 0.9);
        // What this chat says all the time, between somebody typing.
        let nth = i as usize / 3;
        let emoji = report.top_emoji.get(nth).filter(|_| i % 3 == 0);
        let word = report.top_words.get(nth).filter(|_| i % 3 == 1);
        let galley = word.map(|(word, _)| {
            let font = s.face(high * 0.42);
            s.ui.painter().layout_no_wrap(word.clone(), font, on(color))
        });
        // Letters are sharpest level; the others may lean.
        let turn = if galley.is_some() {
            0.0
        } else {
            (s.clock * 0.5 + i as f32).sin() * 0.03 + (noise(i + 200) - 0.5) * 0.22
        };
        let wide = match &galley {
            Some(galley) => galley.size().x / s.unit + high * 0.8,
            None if emoji.is_some() => high * 1.25,
            None => high * 1.55,
        };
        s.bubbles(vec![
            Bubble::new(center, vec2(wide, high) * s.unit, color)
                .radius(high * 0.42 * s.unit)
                .tail(if x < cx { Tail::Left } else { Tail::Right })
                .turn(turn),
        ]);
        if let Some(galley) = galley {
            let origin = center - galley.size() / 2.0;
            s.ui.painter().galley(origin, galley, on(color));
        } else if let Some((cluster, _)) = emoji {
            s.emoji(cluster, center, (high * 0.56 / 4.0).round() * 4.0);
        } else {
            for dot in 0..3 {
                let up = (s.clock * 5.0 - dot as f32 * 0.8 + i as f32).sin().max(0.0) * high * 0.07;
                let away = vec2((dot as f32 - 1.0) * high * 0.27, 0.0);
                let at = center + egui::emath::Rot2::from_angle(turn) * away * s.unit;
                s.ui.painter().circle_filled(
                    at - vec2(0.0, up * s.unit),
                    high * 0.085 * s.unit,
                    on(color).gamma_multiply(0.9),
                );
            }
        }
    }

    let face = spring(s.go(0.25, 0.9));
    s.picture(
        about.chat,
        about.title,
        about.picture,
        s.at(cx, h * 0.235 + (1.0 - face) * 60.0),
        112.0,
        s.go(0.25, 0.3),
    );
    let size = s.fit(about.title, 104.0, s.w * 0.80).max(56.0);
    let name = s.title(
        about.title,
        (cx, h * 0.435),
        Align2::CENTER_CENTER,
        size,
        s.w * 0.86,
        s.scene.ink,
        0.45,
    );
    let below = (name.bottom() - s.screen.top()) / s.unit;
    let when = match about.report.year {
        Some(year) => format!("{year}, wrapped"),
        None => "the whole story, wrapped".to_owned(),
    };
    let line = s.title(
        &when,
        (cx, below + 34.0),
        Align2::CENTER_CENTER,
        46.0,
        s.w * 0.8,
        s.scene.pop,
        0.95,
    );
    let below = (line.bottom() - s.screen.top()) / s.unit;
    s.say(
        &copy::range(about.report),
        (cx, below + 14.0),
        Align2::CENTER_TOP,
        s.small(20.0),
        s.w * 0.7,
        s.scene.dim(),
        1.3,
    );
    if hand.posing {
        return;
    }
    let y = (below + 90.0).min(s.h - 176.0);
    if pill(s, "start", "Let’s go", (cx, y), 1.5, true) {
        hand.ask = Some(Ask::Next);
    }
    // Beside each other below it, whichever there are.
    let load = about.load.filter(|load| *load != Year::Whole);
    let count = 1 + usize::from(load.is_some()) + usize::from(about.both);
    let mut x = cx - (count - 1) as f32 / 2.0 * 204.0;
    if let Some(load) = &load {
        if let Some(ask) = year(s, load, (x, y + 68.0), 1.65) {
            hand.ask = Some(ask);
        }
        x += 204.0;
    }
    if pill(s, "video", "Make a video", (x, y + 68.0), 1.7, false) {
        hand.ask = Some(Ask::Video);
    }
    x += 204.0;
    if about.both {
        let whole = about.report.year.is_none();
        let label = if whole {
            "Just the last year"
        } else {
            "Or all of it, ever"
        };
        if pill(s, "whole", label, (x, y + 68.0), 1.75, false) {
            hand.ask = Some(Ask::Whole(!whole));
        }
    }
}

/// How much of the year is here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Year {
    Whole,
    /// The phone may have more of it.
    Partial(i16),
    Loading(i16, YearState),
}

/// The button that fetches the rest of a year, or stops that, and how it is
/// going. Returns what a click on it asks for.
pub fn year(s: &mut Stage<'_>, load: &Year, (x, y): (f32, f32), delay: f32) -> Option<Ask> {
    match *load {
        Year::Whole => None,
        Year::Partial(year) => {
            pill(s, "year", "Load entire year", (x, y), delay, false).then_some(Ask::LoadYear(year))
        }
        Year::Loading(year, state) => {
            // On a plate: things float about behind it.
            let lines = copy::loading(year, state);
            let font = s.small(16.0);
            let wide = lines
                .iter()
                .map(|line| {
                    let galley =
                        s.ui.painter()
                            .layout_no_wrap(line.clone(), font.clone(), s.scene.ink);
                    galley.size().x / s.unit
                })
                .fold(0.0, f32::max);
            let shown = ease(s.go(delay, 0.6));
            let plate = s.rect(
                (s.w / 2.0, s.h - 50.0),
                ((wide + 56.0).min(s.w - 20.0), 68.0),
            );
            s.ui.painter().rect_filled(
                plate,
                CornerRadius::same((22.0 * s.unit).min(255.0) as u8),
                s.scene.tones[2].gamma_multiply(shown),
            );
            for (line, (y, ink)) in lines
                .iter()
                .zip([(-62.0, s.scene.ink), (-38.0, s.scene.dim())])
            {
                s.say(
                    line,
                    (s.w / 2.0, s.h + y),
                    Align2::CENTER_CENTER,
                    font.clone(),
                    s.w,
                    ink,
                    delay,
                );
            }
            pill(s, "year", "Stop loading", (x, y), delay, false).then_some(Ask::StopYear)
        }
    }
}

/// A button to press, solid when it is the one that matters. Returns whether it was.
pub fn pill(
    s: &mut Stage<'_>,
    name: &str,
    label: &str,
    (x, y): (f32, f32),
    delay: f32,
    main: bool,
) -> bool {
    let font = s.face(if main { 25.0 } else { 18.0 });
    let wide =
        s.ui.painter()
            .layout_no_wrap(label.to_owned(), font.clone(), CREAM)
            .size()
            .x
            / s.unit;
    let size = if main {
        (wide + 64.0, 58.0)
    } else {
        (wide + 44.0, 42.0)
    };
    let shown = s.go(delay, 0.7);
    if shown <= 0.0 {
        return false;
    }
    let rect = s.rect((x, y), size);
    let response = s.button(rect, name, label);
    let hover = s.hover(&response);
    let press = if response.is_pointer_button_down_on() {
        0.95
    } else {
        1.0
    };
    let scale = spring(shown) * (1.0 + 0.05 * hover) * press;
    if main {
        let glow = 1.0 + 0.02 * (s.clock * 3.0).sin();
        s.bubbles(vec![Bubble::new(
            rect.center(),
            rect.size() * scale * glow,
            s.scene.pop,
        )]);
        s.put(
            label,
            rect.center(),
            Align2::CENTER_CENTER,
            font,
            on(s.scene.pop),
        );
    } else {
        s.ui.painter().rect(
            Rect::from_center_size(rect.center(), rect.size() * scale),
            CornerRadius::same((rect.height() / 2.0).min(255.0) as u8),
            s.scene.ink.gamma_multiply(0.10 + 0.12 * hover),
            Stroke::new(1.5, s.scene.ink.gamma_multiply(0.45)),
            egui::StrokeKind::Inside,
        );
        s.put(
            label,
            rect.center(),
            Align2::CENTER_CENTER,
            font,
            s.scene.ink,
        );
    }
    response.clicked()
}

fn volume(s: &mut Stage<'_>, about: &Subject<'_>) {
    let report = about.report;
    let (cx, h) = (s.w / 2.0, s.h);
    // Every bubble in the heap stands for as many messages, in the colour
    // of whoever sent them.
    let across = (s.w / 64.0).ceil() as usize;
    let rows = 4;
    let total = across * rows;
    let mut owners: Vec<&Who> = Vec::with_capacity(total);
    let mut sent = 0.0;
    for person in &report.people {
        sent += person.messages as f32 / report.messages.max(1) as f32 * total as f32;
        while owners.len() < (sent.round() as usize).min(total) {
            owners.push(&person.who);
        }
    }
    let mut order: Vec<usize> = (0..owners.len()).collect();
    order.sort_by(|a, b| noise(*a as u32 + 9).total_cmp(&noise(*b as u32 + 9)));
    let heap = order
        .iter()
        .enumerate()
        .map(|(place, owner)| {
            let (row, column) = (place / across, place % across);
            let seed = place as u32;
            let x = (column as f32 + 0.5 + if row % 2 == 0 { 0.0 } else { 0.5 }) * s.w
                / across as f32
                + (noise(seed) - 0.5) * 16.0;
            let y = h - 16.0 - row as f32 * 38.0 + (noise(seed + 500) - 0.5) * 12.0;
            let fallen = bounce(s.go(0.2 + row as f32 * 0.32 + noise(seed + 900) * 0.5, 1.1));
            let width = 72.0 + 24.0 * noise(seed + 300);
            Bubble::new(
                s.at(x, y - (1.0 - fallen) * (h + 80.0)),
                vec2(width, 48.0) * s.unit,
                s.color(owners[*owner]),
            )
            .radius(21.0 * s.unit)
            .tail(if noise(seed + 77) > 0.5 {
                Tail::Left
            } else {
                Tail::Right
            })
            .turn((noise(seed + 600) - 0.5) * 0.5)
        })
        .collect();
    s.bubbles(heap);
    s.say(
        if about.group {
            "This group sent"
        } else {
            "You two sent"
        },
        (cx, h * 0.135),
        Align2::CENTER_CENTER,
        s.face(32.0),
        s.w,
        s.scene.ink,
        0.1,
    );
    let number = thousands(counted(report.messages, s.go(0.2, 1.9)));
    let size = s.fit(&thousands(report.messages), 220.0, s.w * 0.86);
    s.title(
        &number,
        (cx, h * 0.305),
        Align2::CENTER_CENTER,
        size,
        s.w,
        s.scene.ink,
        0.2,
    );
    s.title(
        "messages",
        (cx, h * 0.305 + size * 0.5 + 26.0),
        Align2::CENTER_CENTER,
        52.0,
        s.w,
        s.scene.pop,
        0.9,
    );
    s.say(
        &copy::volume(report),
        (cx, h * 0.305 + size * 0.5 + 72.0),
        Align2::CENTER_TOP,
        s.small(22.0),
        s.w * 0.72,
        s.scene.ink,
        1.7,
    );
}

fn months(s: &mut Stage<'_>, about: &Subject<'_>) {
    let columns = copy::columns(about.report);
    let Some((best, peak)) = columns
        .iter()
        .enumerate()
        .max_by_key(|(index, column)| (column.messages, std::cmp::Reverse(*index)))
    else {
        return;
    };
    heading(
        s,
        &format!("{} went off.", peak.name),
        &format!(
            "{} messages, and {} wrote {} of them.",
            thousands(peak.messages),
            s.name(&peak.top.0),
            thousands(peak.top.1)
        ),
        112.0,
    );
    let floor = s.h - 78.0;
    let tallest = floor - 262.0;
    let span = (s.w * 0.86).min(columns.len() as f32 * 150.0);
    let slot = span / columns.len() as f32;
    let width = (slot * 0.74).min(104.0);
    let left = (s.w - span) / 2.0;
    let mut bars = Vec::new();
    let mut tops = Vec::new();
    for (index, column) in columns.iter().enumerate() {
        let full =
            (tallest * column.messages as f32 / peak.messages.max(1) as f32).max(width * 0.62);
        let height = full * spring(s.go(0.35 + 0.07 * index as f32, 1.0));
        let x = left + slot * (index as f32 + 0.5);
        let color = if index == best {
            s.scene.pop
        } else {
            mix(s.scene.tones[1], CREAM, 0.22)
        };
        bars.push(
            Bubble::new(
                s.at(x, floor - height / 2.0),
                vec2(width, height) * s.unit,
                color,
            )
            .radius(width * 0.36 * s.unit),
        );
        tops.push((x, floor - height));
    }
    s.bubbles(bars);
    for (index, (column, (x, top))) in columns.iter().zip(tops).enumerate() {
        let shown = ease(s.go(0.7 + 0.07 * index as f32, 0.5));
        s.put(
            &column.label,
            s.at(x, floor + 24.0),
            Align2::CENTER_CENTER,
            s.small(if slot < 44.0 { 12.0 } else { 17.0 }),
            s.scene.ink.gamma_multiply(shown * 0.85),
        );
        if index == best || slot > 92.0 {
            let ink = if index == best {
                s.scene.pop
            } else {
                s.scene.ink
            };
            s.put(
                &thousands(counted(
                    column.messages,
                    s.go(0.35 + 0.07 * index as f32, 1.0),
                )),
                s.at(x, top - 20.0),
                Align2::CENTER_CENTER,
                s.face(if index == best { 34.0 } else { 20.0 }),
                ink.gamma_multiply(shown),
            );
        }
    }
}

fn clock(s: &mut Stage<'_>, about: &Subject<'_>) {
    let report = about.report;
    let (tall, more) = (s.tall(), s.room());
    let center = if tall {
        (s.w / 2.0, 292.0 + 100.0 * more)
    } else {
        (s.w * 0.30, s.h * 0.535)
    };
    let peak = report.peak_hour();
    let most = report.hours[peak].max(1) as f32;
    let (inner, reach) = if tall {
        (92.0 + 36.0 * more, 112.0 + 38.0 * more)
    } else {
        (132.0, 158.0)
    };
    let hub = s.at(center.0, center.1);
    let turning = (1.0 - ease(s.go(0.1, 1.4))) * -0.9;
    let rays = (0..24)
        .map(|hour| {
            let share = report.hours[hour] as f32 / most;
            let grown = spring(s.go(0.25 + 0.035 * hour as f32, 0.9));
            let long = (16.0 + reach * share) * grown.max(0.02);
            let angle = hour as f32 / 24.0 * TAU - PI / 2.0 + turning;
            let color = if hour == peak {
                s.scene.pop
            } else if (6..18).contains(&hour) {
                rgb(0x6fc3ff)
            } else {
                rgb(0x8f6bff)
            };
            let breathing = 1.0 + 0.02 * (s.clock * 2.0 + hour as f32 * 0.6).sin();
            Bubble::new(
                hub + vec2(angle.cos(), angle.sin()) * (inner + long * breathing / 2.0) * s.unit,
                vec2(inner * 0.185, long * breathing) * s.unit,
                color,
            )
            .turn(angle - PI / 2.0)
            .shadow(0.25)
        })
        .collect();
    s.bubbles(rays);
    for hour in [0, 6, 12, 18] {
        let angle = hour as f32 / 24.0 * TAU - PI / 2.0;
        s.put(
            &copy::hour(hour),
            hub + vec2(angle.cos(), angle.sin()) * (inner - 22.0) * s.unit,
            Align2::CENTER_CENTER,
            s.small(12.5),
            s.scene.ink.gamma_multiply(0.62 * s.go(1.2, 0.5)),
        );
    }
    let (icon, bob) = (copy::hour_emoji(peak), (s.clock * 1.4).sin() * 3.0);
    if s.go(0.8, 0.1) > 0.0 {
        s.emoji(icon, hub + vec2(0.0, bob * s.unit), 78.0);
    }
    let facts = copy::clock(report);
    let (x, mut y, anchor, width) = if tall {
        (
            s.w / 2.0,
            520.0 + 210.0 * more,
            Align2::CENTER_TOP,
            s.w * 0.86,
        )
    } else {
        (s.w * 0.575, s.h * 0.25, Align2::LEFT_TOP, s.w * 0.39)
    };
    let line = s.say(
        "Prime time is",
        (x, y),
        anchor,
        s.face(28.0),
        width,
        s.scene.ink,
        0.4,
    );
    y += line.height() / s.unit;
    let hour = copy::hour(peak);
    let big = s.title(
        &hour,
        (x, y),
        anchor,
        if tall { 84.0 + 30.0 * more } else { 136.0 },
        width * 1.3,
        s.scene.pop,
        0.6,
    );
    y += big.height() / s.unit + 12.0;
    for (index, fact) in facts
        .iter()
        .enumerate()
        .take(if tall && more < 0.9 { 1 } else { 3 })
    {
        let line = s.say(
            fact,
            (x, y),
            anchor,
            s.small(22.0),
            width,
            s.scene.ink,
            1.2 + 0.25 * index as f32,
        );
        y += line.height() / s.unit + 14.0;
    }
}

fn streak(s: &mut Stage<'_>, about: &Subject<'_>) {
    let report = about.report;
    let (cx, more) = (s.w / 2.0, s.room());
    let run = report.streak;
    let days = counted(run.days, s.go(0.2, 1.4)).to_string();
    let size = 190.0 + 50.0 * more;
    s.title(
        &days,
        (cx, 158.0 + 130.0 * more),
        Align2::CENTER_CENTER,
        size,
        s.w,
        s.scene.pop,
        0.15,
    );
    s.title(
        "days in a row",
        (cx, 276.0 + 160.0 * more),
        Align2::CENTER_CENTER,
        54.0,
        s.w,
        s.scene.ink,
        0.6,
    );
    s.say(
        &copy::streak(report),
        (cx, 318.0 + 165.0 * more),
        Align2::CENTER_TOP,
        s.small(21.0),
        s.w * 0.75,
        s.scene.ink,
        1.0,
    );
    // Every day a square, a week to a column.
    let all = &report.weeks[report.weeks.len().saturating_sub(53)..];
    let columns = all.len().max(1) as f32;
    let cell = (s.w * 0.88 / columns).min(34.0);
    let (left, top) = (
        cx - columns * cell / 2.0,
        s.h - 46.0 - 90.0 * more - 7.0 * cell,
    );
    let most = report.days.values().copied().max().unwrap_or(1).max(1) as f32;
    let gap = (cell * 0.14).max(1.0);
    let painter = s.ui.painter();
    for (column, (monday, _)) in all.iter().enumerate() {
        for row in 0..7_i64 {
            let Ok(day) = monday.checked_add(jiff::Span::new().days(row)) else {
                continue;
            };
            if day < report.first || day > report.last {
                continue;
            }
            let count = report.days.get(&day).copied().unwrap_or(0) as f32;
            let on_streak = day >= run.start && day <= run.end;
            let delay = 0.5 + column as f32 / columns * 0.9 + row as f32 * 0.03;
            let shown = spring(s.go(delay, 0.6));
            let strength = 0.14 + 0.66 * (count / most).sqrt();
            let color = if on_streak {
                mix(s.scene.pop, CREAM, 0.35 * (count / most).sqrt())
            } else {
                CREAM.gamma_multiply(if count > 0.0 { strength } else { 0.10 })
            };
            let rect = s.rect(
                (
                    left + (column as f32 + 0.5) * cell,
                    top + (row as f32 + 0.5) * cell,
                ),
                (cell - gap, cell - gap),
            );
            let rect = Rect::from_center_size(rect.center(), rect.size() * shown);
            painter.rect_filled(rect, rect.width() * 0.28, color);
        }
    }
}

/// Told as a chat tells it: somebody types, and there it is.
fn records(s: &mut Stage<'_>, about: &Subject<'_>) {
    heading(s, "The record book", "", 92.0);
    let records = copy::records(about.report, &|who| s.name(who));
    let more = s.room();
    let slot = ((s.h - 168.0) / records.len().max(1) as f32).min(140.0 + 75.0 * more);
    let top = 158.0 + (s.h - 168.0 - slot * records.len() as f32) * 0.4 * more;
    let wide = (s.w * 0.86).min(880.0);
    let (left, right) = ((s.w - wide) / 2.0, (s.w + wide) / 2.0);
    let mut bubbles = Vec::new();
    let mut texts = Vec::new();
    for (index, record) in records.iter().enumerate() {
        let start = 0.5 + index as f32 * 1.0;
        let mine = index % 2 == 1;
        let typing = s.go(start, 0.55);
        if typing <= 0.0 {
            continue;
        }
        let open = spring(s.go(start + 0.55, 0.75));
        let full = (wide * if s.tall() { 0.94 } else { 0.66 }, slot - 16.0);
        let size = (92.0 + (full.0 - 92.0) * open, 56.0 + (full.1 - 56.0) * open);
        let middle = top + slot * (index as f32 + 0.5);
        let x = if mine {
            right - size.0 / 2.0
        } else {
            left + size.0 / 2.0
        };
        let color = if mine {
            s.scene.pop
        } else {
            mix(s.scene.tones[1], CREAM, 0.10)
        };
        let pop = spring((typing * 1.8).min(1.0));
        bubbles.push(
            Bubble::new(s.at(x, middle), vec2(size.0, size.1) * pop * s.unit, color)
                .radius(30.0 * s.unit)
                .tail(if mine { Tail::Right } else { Tail::Left }),
        );
        texts.push((record, x, middle, full, start, color, open));
    }
    s.bubbles(bubbles);
    for (record, x, middle, full, start, color, open) in texts {
        let ink = on(color);
        if open < 0.02 {
            for dot in 0..3 {
                let up = ((s.clock * 7.0 - dot as f32 * 0.9).sin().max(0.0)) * 5.0;
                s.ui.painter().circle_filled(
                    s.at(x + (dot as f32 - 1.0) * 15.0, middle - up),
                    5.0 * s.unit,
                    ink.gamma_multiply(0.75),
                );
            }
            continue;
        }
        let edge = x - full.0 / 2.0 + 30.0;
        let end = x + full.0 / 2.0 - 30.0;
        s.say(
            record.label,
            (edge, middle - full.1 * 0.30),
            Align2::LEFT_CENTER,
            s.small(16.0 + 4.0 * more),
            full.0,
            ink.gamma_multiply(0.75),
            start + 0.75,
        );
        let value = s.title(
            &record.value,
            (edge, middle + 1.0),
            Align2::LEFT_CENTER,
            s.fit(&record.value, 40.0 + 16.0 * more, full.0 - 60.0),
            full.0,
            ink,
            start + 0.8,
        );
        let _ = (value, end);
        s.say(
            &record.detail,
            (edge, middle + full.1 * 0.32),
            Align2::LEFT_CENTER,
            s.small(16.0 + 3.0 * more),
            full.0 - 50.0,
            ink.gamma_multiply(0.85),
            start + 1.0,
        );
    }
}

fn ranking(s: &mut Stage<'_>, about: &Subject<'_>) {
    let report = about.report;
    let shown = report.people.len().min(7);
    let people = &report.people[..shown];
    let first = &people[0];
    let span = (s.w * 0.88).min(980.0);
    let left = (s.w - span) / 2.0;
    let slot =
        ((s.h - 246.0) / shown as f32).min(if shown <= 3 { 122.0 } else { 86.0 } + 28.0 * s.room());
    let (from, room) = (left + slot + 8.0, span - slot - 8.0 - 128.0);
    let most = first.messages.max(1) as f32;
    let start = 208.0 + (s.h - 246.0 - slot * shown as f32) * 0.42;
    let row = |index: usize| start + slot * (index as f32 + 0.5);
    // The winner comes last.
    let delay = |index: usize| 0.45 + (shown - 1 - index) as f32 * 0.30;
    // Nobody hears who it is before the last bar has stopped.
    let known = delay(0) + 1.0;
    let asking = ease(s.go(0.1, 0.4)) * (1.0 - ease(s.go(known - 0.25, 0.25)));
    if asking > 0.0 {
        s.put(
            "Who never shuts up?",
            s.at(s.w / 2.0, 112.0),
            Align2::CENTER_CENTER,
            s.face(s.fit("Who never shuts up?", 62.0, s.w * 0.88)),
            s.scene.ink.gamma_multiply(asking),
        );
    }
    let answer = format!("{} never shuts up.", s.name(&first.who));
    s.title(
        &answer,
        (s.w / 2.0, 108.0),
        Align2::CENTER_CENTER,
        s.fit(&answer, 62.0, s.w * 0.88),
        s.w * 0.94,
        s.scene.ink,
        known,
    );
    s.say(
        &copy::ranking(report, &|who| s.name(who)),
        (s.w / 2.0, 153.0),
        Align2::CENTER_TOP,
        s.small(21.0),
        s.w * 0.8,
        s.scene.dim(),
        known + 0.4,
    );
    let mut bars = Vec::new();
    for (index, person) in people.iter().enumerate() {
        let grown = ease(s.go(delay(index), 1.3));
        let thick = slot * 0.74;
        let long = thick + (room - thick) * person.messages as f32 / most * grown;
        bars.push(Bubble::new(
            s.at(from + long / 2.0, row(index)),
            vec2(long, thick) * s.unit * s.go(delay(index), 0.2).max(0.01),
            s.color(&person.who),
        ));
    }
    s.bubbles(bars);
    for (index, person) in people.iter().enumerate() {
        let grown = ease(s.go(delay(index), 1.3));
        let thick = slot * 0.74;
        let long = thick + (room - thick) * person.messages as f32 / most * grown;
        let y = row(index);
        let there = s.go(delay(index), 0.35);
        s.face_of(&person.who, s.at(left + slot * 0.44, y), slot * 0.76, there);
        let name = s.name(&person.who);
        let font = s.face((slot * 0.36).min(28.0));
        let wide = s.fit(&name, 1_000.0, 100.0);
        let fits = 100.0 / wide * (slot * 0.36).min(28.0) + 40.0 < long;
        if fits {
            s.put(
                &name,
                s.at(from + 24.0, y),
                Align2::LEFT_CENTER,
                font,
                on(s.color(&person.who)).gamma_multiply(there),
            );
        }
        let count = thousands(counted(person.messages, s.go(delay(index), 1.3)));
        let label = if fits {
            count
        } else {
            format!("{name}  {count}")
        };
        s.put(
            &label,
            s.at(from + long + 14.0, y),
            Align2::LEFT_CENTER,
            s.face((slot * 0.40).min(30.0)),
            s.scene.ink.gamma_multiply(there),
        );
    }
    let crown = s.go(delay(0) + 1.1, 0.8);
    if crown > 0.0 {
        let y = row(0) - slot * 0.38 - 25.0 - (1.0 - bounce(crown)) * 160.0;
        s.emoji("👑", s.at(left + slot * 0.44, y), 44.0);
    }
    let more = report.people.len() - shown;
    if more > 0 {
        s.say(
            &format!("and {more} more"),
            (s.w / 2.0, s.h - 26.0),
            Align2::CENTER_CENTER,
            s.small(16.0),
            s.w,
            s.scene.dim(),
            2.4,
        );
    }
}

/// Lays `count` tiles out in even rows and gives each one's middle and size.
fn tiles(
    s: &Stage<'_>,
    count: usize,
    columns: usize,
    top: f32,
    bottom: f32,
    gap: f32,
    most: (f32, f32),
) -> Vec<((f32, f32), (f32, f32))> {
    let rows = count.div_ceil(columns).max(1);
    let wide = ((s.w * 0.92 - gap * (columns - 1) as f32) / columns as f32).min(most.0);
    let high = ((bottom - top - gap * (rows - 1) as f32) / rows as f32).min(most.1);
    let used = rows as f32 * high + (rows - 1) as f32 * gap;
    let start = top + (bottom - top - used) / 2.0;
    (0..count)
        .map(|index| {
            let row = index / columns;
            let in_row = if row + 1 == rows {
                count - row * columns
            } else {
                columns
            };
            let across = in_row as f32 * wide + (in_row - 1) as f32 * gap;
            let x = (s.w - across) / 2.0 + (index % columns) as f32 * (wide + gap) + wide / 2.0;
            (
                (x, start + row as f32 * (high + gap) + high / 2.0),
                (wide, high),
            )
        })
        .collect()
}

fn people(s: &mut Stage<'_>, about: &Subject<'_>, hand: &mut Hand) {
    let report = about.report;
    let shown = report.people.len().min(8);
    let people = &report.people[..shown];
    heading(
        s,
        "So who are you, really?",
        if hand.posing {
            ""
        } else {
            "Tap anyone for the full file."
        },
        100.0,
    );
    let columns = match (s.tall(), shown) {
        (true, _) => 2,
        (false, 1..=5) => shown,
        (false, _) => shown.div_ceil(2),
    };
    let places = tiles(s, shown, columns, 190.0, s.h - 34.0, 18.0, (236.0, 400.0));
    let mut cards = Vec::new();
    let mut drawn = Vec::new();
    for (index, (person, (at, size))) in people.iter().zip(&places).enumerate() {
        let rect = s.rect(*at, *size);
        let delay = 0.5 + 0.12 * index as f32;
        let landed = spring(s.go(delay, 0.9));
        let response = s.button(rect, ("person", index), &s.name(&person.who));
        let hover = if !hand.posing && hand.open.is_none() {
            s.hover(&response)
        } else {
            0.0
        };
        if !hand.posing && response.clicked() && hand.open.is_none() {
            hand.open = Some((index, s.t));
        }
        let sway = (s.clock * 1.1 + index as f32 * 1.3).sin();
        let center =
            rect.center() + vec2(0.0, (1.0 - landed) * 500.0 - hover * 10.0 + sway * 3.0) * s.unit;
        cards.push(
            Bubble::new(
                center,
                rect.size() * (1.0 + 0.03 * hover),
                s.color(&person.who),
            )
            .radius(40.0 * s.unit)
            .turn(sway * 0.012 + (noise(index as u32 + 3) - 0.5) * 0.05 * (1.0 - hover)),
        );
        drawn.push((person, center, *size, landed));
    }
    s.bubbles(cards);
    for (person, center, size, landed) in drawn {
        let opacity = landed.clamp(0.0, 1.0);
        let ink = on(s.color(&person.who)).gamma_multiply(opacity);
        let (title, line) = copy::persona(person.persona);
        // Everything keeps its place in the card, however high it is.
        let at = |share: f32| pos2(center.x, center.y + (share - 0.5) * size.1 * s.unit);
        let face = (size.1 * 0.34).min(size.0 * 0.5);
        let faced = at(0.26);
        let name = s.name(&person.who);
        let small = s.fit(&name, 24.0, size.0 - 40.0) * 0.78;
        s.put(
            &name,
            at(0.515),
            Align2::CENTER_CENTER,
            s.small(small),
            ink.gamma_multiply(0.85),
        );
        let heavy = s.fit(title, 30.0, size.0 - 32.0);
        s.put(title, at(0.63), Align2::CENTER_CENTER, s.face(heavy), ink);
        let galley = {
            let mut job = egui::text::LayoutJob::simple(
                line.to_owned(),
                s.small(14.0),
                ink.gamma_multiply(0.88),
                (size.0 - 36.0) * s.unit,
            );
            job.halign = egui::Align::Center;
            s.ui.painter().layout_job(job)
        };
        s.ui.painter().galley(at(0.715), galley, ink);
        s.face_of(&person.who, faced, face, opacity);
    }
    if let Some((index, since)) = hand.open {
        dossier(s, &people[index.min(shown - 1)], report, s.t - since);
        if s.ui.input(|input| input.pointer.any_click()) && s.t - since > 0.15 {
            hand.open = None;
        }
    }
}

/// One person's full file, over the scene.
fn dossier(s: &mut Stage<'_>, person: &Person, report: &Report, t: f32) {
    let shown = ease(t / 0.35);
    s.ui.painter().rect_filled(
        s.screen,
        0.0,
        Color32::from_black_alpha((150.0 * shown) as u8),
    );
    let color = s.color(&person.who);
    let ink = on(color);
    let (wide, high) = (
        (s.w * 0.90).min(820.0),
        if s.tall() { 620.0 } else { 566.0 },
    );
    let scale = 0.7 + 0.3 * spring(t / 0.7);
    let middle = (s.w / 2.0, s.h * 0.52);
    s.bubbles(vec![
        Bubble::new(
            s.at(middle.0, middle.1),
            vec2(wide, high) * s.unit * scale,
            color,
        )
        .radius(56.0 * s.unit),
    ]);
    // Its own clock from here on.
    let outer = std::mem::replace(&mut s.t, t);
    let (left, top) = (middle.0 - wide / 2.0 + 46.0, middle.1 - high / 2.0 + 44.0);
    let (title, line) = copy::persona(person.persona);
    s.face_of(
        &person.who,
        s.at(left + 56.0, top + 56.0),
        112.0,
        ease(t / 0.4),
    );
    let x = left + 138.0;
    let room = wide - 138.0 - 92.0;
    s.say(
        &s.name(&person.who),
        (x, top + 14.0),
        Align2::LEFT_CENTER,
        s.small(20.0),
        room,
        ink.gamma_multiply(0.85),
        0.1,
    );
    s.title(
        title,
        (x, top + 50.0),
        Align2::LEFT_CENTER,
        s.fit(title, 48.0, room),
        room * 1.2,
        ink,
        0.15,
    );
    s.say(
        line,
        (x, top + 94.0),
        Align2::LEFT_CENTER,
        s.small(18.0),
        room,
        ink.gamma_multiply(0.9),
        0.4,
    );
    let facts = copy::facts(person, report);
    let columns = if s.tall() { 2 } else { 3 };
    let cell = (wide - 92.0) / columns as f32;
    for (index, (value, label)) in facts.iter().take(6).enumerate() {
        let x = left + cell * (index % columns) as f32;
        let y = top + 152.0 + (index / columns) as f32 * 78.0;
        let delay = 0.35 + 0.06 * index as f32;
        s.title(
            value,
            (x, y + 16.0),
            Align2::LEFT_CENTER,
            s.fit(value, 38.0, cell - 14.0),
            cell * 1.3,
            ink,
            delay,
        );
        s.say(
            label,
            (x, y + 46.0),
            Align2::LEFT_CENTER,
            s.small(15.0),
            cell - 10.0,
            ink.gamma_multiply(0.8),
            delay + 0.1,
        );
    }
    let rows = facts.len().min(6).div_ceil(columns) as f32;
    let mut y = top + 152.0 + rows * 78.0 + 2.0;
    if !person.signature.is_empty() {
        s.say(
            "Says it more than anyone",
            (left, y),
            Align2::LEFT_CENTER,
            s.small(15.0),
            wide,
            ink.gamma_multiply(0.8),
            0.7,
        );
        y += 34.0;
        let mut x = left;
        for (index, word) in person.signature.iter().enumerate() {
            let font = s.face(21.0);
            let long =
                s.ui.painter()
                    .layout_no_wrap(word.word.clone(), font.clone(), ink)
                    .size()
                    .x
                    / s.unit
                    + 32.0;
            if x + long > left + wide - 92.0 {
                break;
            }
            let chip = s.rect((x + long / 2.0, y + 4.0), (long, 40.0));
            let there = ease((t - 0.75 - 0.07 * index as f32) / 0.4);
            s.ui.painter()
                .rect_filled(chip, chip.height() / 2.0, ink.gamma_multiply(0.18 * there));
            s.put(
                &word.word,
                chip.center(),
                Align2::CENTER_CENTER,
                font,
                ink.gamma_multiply(there),
            );
            x += long + 10.0;
        }
    }
    // Their day, hour by hour.
    let floor = middle.1 + high / 2.0 - 54.0;
    let most = person.hours.iter().copied().max().unwrap_or(1).max(1) as f32;
    let slot = (wide - 92.0) / 24.0;
    for (hour, count) in person.hours.iter().enumerate() {
        let grown = spring((t - 0.6 - 0.02 * hour as f32) / 0.7);
        let tall = 5.0 + 62.0 * *count as f32 / most * grown;
        let rect = s.rect(
            (left + slot * (hour as f32 + 0.5), floor - tall / 2.0),
            (slot * 0.62, tall),
        );
        let ink = ink.gamma_multiply(if *count as f32 == most { 0.95 } else { 0.38 });
        s.ui.painter().rect_filled(rect, rect.width() * 0.4, ink);
        if hour % 6 == 0 {
            s.put(
                &copy::hour(hour),
                s.at(left + slot * (hour as f32 + 0.5), floor + 15.0),
                Align2::CENTER_CENTER,
                s.small(12.0),
                on(color).gamma_multiply(0.75 * ease((t - 0.8) / 0.4)),
            );
        }
    }
    s.t = outer;
}

fn duos(s: &mut Stage<'_>, about: &Subject<'_>) {
    let report = about.report;
    let best = &report.duos[0];
    heading(
        s,
        &format!("{} + {}", s.name(&best.a), s.name(&best.b)),
        &copy::duo(report, &|who| s.name(who)),
        104.0,
    );
    let shown = report.people.len().min(8);
    let mut circle: Vec<&Who> = report.people[..shown]
        .iter()
        .map(|person| &person.who)
        .collect();
    // The two of them face each other across it.
    for (who, seat) in [(&best.a, 0), (&best.b, shown / 2)] {
        if let Some(index) = circle.iter().position(|other| *other == who) {
            circle.swap(index, seat);
        }
    }
    let hub = (s.w / 2.0, s.h * 0.625);
    let (rx, ry) = ((s.w * 0.36).min(360.0), 176.0);
    let place = |index: usize| {
        let angle = index as f32 / shown as f32 * TAU + PI;
        (hub.0 + angle.cos() * rx, hub.1 + angle.sin() * ry)
    };
    let find = |who: &Who| circle.iter().position(|other| *other == who);
    let most = best.exchanges.max(1) as f32;
    let mut threads = Vec::new();
    for (rank, duo) in report.duos.iter().enumerate() {
        let (Some(a), Some(b)) = (find(&duo.a), find(&duo.b)) else {
            continue;
        };
        let (from, to) = (place(a), place(b));
        let bend = (
            (from.0 + to.0) / 2.0 * 0.55 + hub.0 * 0.45,
            (from.1 + to.1) / 2.0 * 0.55 + hub.1 * 0.45,
        );
        threads.push((
            rank,
            duo,
            [s.at(from.0, from.1), s.at(bend.0, bend.1), s.at(to.0, to.1)],
        ));
    }
    let along = |[a, b, c]: [Pos2; 3], x: f32| a.lerp(b, x).lerp(b.lerp(c, x), x);
    for (rank, duo, points) in threads.iter().rev() {
        let drawn = ease(s.go(0.5 + 0.05 * *rank as f32, 1.0));
        if drawn <= 0.0 {
            continue;
        }
        let share = (duo.exchanges as f32 / most).sqrt();
        let color = if *rank == 0 {
            s.scene.pop
        } else {
            s.scene.ink.gamma_multiply(0.10 + 0.34 * share * share)
        };
        let line: Vec<Pos2> = (0..=28)
            .map(|step| along(*points, step as f32 / 28.0 * drawn))
            .collect();
        s.ui.painter().add(Shape::line(
            line,
            Stroke::new((2.0 + 16.0 * share * share) * s.unit, color),
        ));
    }
    // Messages on their way between those who talk the most.
    let mut travelling = Vec::new();
    for (rank, duo, points) in threads.iter().take(7) {
        let often = 1.0 + 3.0 * (duo.exchanges as f32 / most);
        for piece in 0..often as usize {
            let x = (s.clock * (0.20 + 0.10 * noise(*rank as u32))
                + piece as f32 / often
                + *rank as f32 * 0.37)
                .fract();
            let there = piece % 2 == 0;
            let at = along(*points, if there { x } else { 1.0 - x });
            let color = s.color(if there { &duo.a } else { &duo.b });
            let edge = (x.min(1.0 - x) * 8.0).min(1.0) * s.go(1.2, 0.5);
            travelling.push(
                Bubble::new(at, vec2(36.0, 25.0) * s.unit * edge.max(0.01), color)
                    .radius(11.0 * s.unit)
                    .tail(if there { Tail::Right } else { Tail::Left })
                    .shadow(0.2),
            );
        }
    }
    s.bubbles(travelling);
    for (index, who) in circle.iter().enumerate() {
        let (x, y) = place(index);
        let landed = spring(s.go(0.3 + 0.07 * index as f32, 0.8));
        let star = **who == best.a || **who == best.b;
        let size = if star { 92.0 } else { 70.0 };
        let at = s.at(x, y + (1.0 - landed) * 40.0);
        s.face_of(who, at, size, landed.clamp(0.0, 1.0));
        s.put(
            &s.name(who),
            // Above those along the top, out of the traffic.
            at + vec2(
                0.0,
                (size / 2.0 + 18.0) * s.unit * if y < hub.1 - 20.0 { -1.0 } else { 1.0 },
            ),
            Align2::CENTER_CENTER,
            s.face(if star { 21.0 } else { 17.0 }),
            s.scene.ink.gamma_multiply(landed.clamp(0.0, 1.0)),
        );
    }
}

/// The words packed around the biggest one, each in a bubble.
fn words(s: &mut Stage<'_>, about: &Subject<'_>) {
    let report = about.report;
    let best = &report.top_words[0];
    heading(
        s,
        &format!("“{}”", best.0),
        &format!(
            "The chat’s favourite word: it’s in {} messages.",
            thousands(best.1)
        ),
        104.0,
    );
    let area = Rect::from_min_max(pos2(s.w * 0.04, 206.0), pos2(s.w * 0.96, s.h - 26.0));
    let count = report.top_words.len().min(22);
    let most = best.1.max(1) as f32;
    let mut taken: Vec<Rect> = Vec::new();
    let mut packed = Vec::new();
    for (index, (word, count)) in report.top_words[..count].iter().enumerate() {
        let size = 19.0 + 47.0 * (*count as f32 / most).powf(0.85);
        let text =
            s.ui.painter()
                .layout_no_wrap(word.clone(), s.face(size), CREAM)
                .size()
                / s.unit;
        let bubble = vec2(text.x + size * 1.15, size * 1.62);
        // Out along a spiral until it fits between the others.
        let place = (0..900).find_map(|step| {
            let turn = step as f32 * 0.21;
            let away = 2.4 * turn;
            let at = area.center() + vec2(turn.cos() * away * 1.9, turn.sin() * away * 0.92);
            let rect = Rect::from_center_size(at, bubble);
            (area.contains_rect(rect)
                && !taken.iter().any(|other| other.expand(5.0).intersects(rect)))
            .then_some(rect)
        });
        if let Some(rect) = place {
            taken.push(rect);
            packed.push((index, word, size, rect));
        }
    }
    let colors = [0xffe066, 0xff7a59, 0x5ad1ff, 0xff8ad1, 0xb8f05a, 0xc9a2ff].map(rgb);
    let mut bubbles = Vec::new();
    let mut texts = Vec::new();
    for (index, word, size, rect) in &packed {
        let landed = spring(s.go(0.45 + 0.055 * *index as f32, 0.8));
        let bob = (s.clock * 1.1 + *index as f32 * 1.9).sin() * 3.0;
        let color = colors[index % colors.len()];
        let at = s.at(rect.center().x, rect.center().y + bob);
        bubbles.push(
            Bubble::new(at, rect.size() * s.unit * landed.max(0.01), color)
                .radius(size * 0.62 * s.unit)
                .tail(if index % 2 == 0 {
                    Tail::Left
                } else {
                    Tail::Right
                }),
        );
        texts.push((word, at, *size, landed));
    }
    s.bubbles(bubbles);
    for (word, at, size, landed) in texts {
        if landed > 0.5 {
            s.put(
                word,
                at,
                Align2::CENTER_CENTER,
                s.face(size),
                rgb(0x24331a).gamma_multiply(landed.min(1.0)),
            );
        }
    }
}

fn catchphrases(s: &mut Stage<'_>, about: &Subject<'_>) {
    heading(
        s,
        "Guess who says it.",
        "The words only one of you can’t live without.",
        100.0,
    );
    let said: Vec<(&Person, &crate::wrapped::Signature)> = about
        .report
        .people
        .iter()
        .filter_map(|person| Some((person, person.signature.first()?)))
        .take(5)
        .collect();
    let (tall, more) = (s.tall(), s.room());
    let slot = ((s.h - 208.0) / said.len() as f32).min(106.0 + 50.0 * more);
    let wide = (s.w * 0.88).min(820.0);
    let (left, right) = ((s.w - wide) / 2.0, (s.w + wide) / 2.0);
    let top = 188.0 + (s.h - 208.0 - slot * said.len() as f32) / 2.0;
    let mut bubbles = Vec::new();
    let mut texts = Vec::new();
    for (index, (person, signature)) in said.iter().enumerate() {
        let start = 0.6 + 0.55 * index as f32;
        let mine = index % 2 == 1;
        let word = format!("“{}”", signature.word);
        let size = (slot * 0.42).min(42.0);
        let text =
            s.ui.painter()
                .layout_no_wrap(word.clone(), s.face(size), CREAM)
                .size()
                .x
                / s.unit;
        let long = text + 58.0;
        let y = top + slot * (index as f32 + 0.5);
        let face = slot * if tall { 0.56 } else { 0.66 };
        let x = if mine {
            right - face - 20.0 - long / 2.0
        } else {
            left + face + 20.0 + long / 2.0
        };
        let landed = spring(s.go(start, 0.8));
        let color = s.color(&person.who);
        bubbles.push(
            Bubble::new(
                s.at(x, y),
                vec2(long, slot * if tall { 0.56 } else { 0.72 }) * s.unit * landed.max(0.01),
                color,
            )
            .radius(slot * if tall { 0.24 } else { 0.30 } * s.unit)
            .tail(if mine { Tail::Right } else { Tail::Left }),
        );
        texts.push((
            *person, *signature, word, size, x, y, long, mine, start, face, landed,
        ));
    }
    s.bubbles(bubbles);
    for (person, signature, word, size, x, y, long, mine, start, face, landed) in texts {
        s.put(
            &word,
            s.at(x, y),
            Align2::CENTER_CENTER,
            s.face(size),
            on(s.color(&person.who)).gamma_multiply((landed * 2.0 - 1.0).clamp(0.0, 1.0)),
        );
        let at = if mine {
            right - face / 2.0
        } else {
            left + face / 2.0
        };
        s.face_of(&person.who, s.at(at, y), face, s.go(start - 0.1, 0.3));
        if tall {
            // Under the bubble, where there is room for a whole line.
            let (edge, anchor) = if mine {
                (right - face - 24.0, Align2::RIGHT_CENTER)
            } else {
                (left + face + 24.0, Align2::LEFT_CENTER)
            };
            s.say(
                &format!("{}: {}", s.name(&person.who), copy::times(signature)),
                (edge, y + slot * 0.28 + 20.0),
                anchor,
                s.small(17.0),
                wide - face - 24.0,
                s.scene.dim(),
                start + 0.4,
            );
            continue;
        }
        let beside = if mine {
            x - long / 2.0 - 26.0
        } else {
            x + long / 2.0 + 26.0
        };
        let anchor = if mine {
            Align2::RIGHT_CENTER
        } else {
            Align2::LEFT_CENTER
        };
        let room = (wide - long - face - 60.0).max(120.0);
        s.say(
            &s.name(&person.who),
            (beside, y - 13.0),
            anchor,
            s.face(22.0),
            room,
            s.scene.ink,
            start + 0.35,
        );
        s.say(
            &copy::times(signature),
            (beside, y + 13.0),
            anchor,
            s.small(16.0),
            room,
            s.scene.dim(),
            start + 0.45,
        );
    }
}

fn emoji(s: &mut Stage<'_>, about: &Subject<'_>) {
    let report = about.report;
    let (cx, h) = (s.w / 2.0, s.h);
    let best = &report.top_emoji[0];
    // It rains on both sides; the middle is for the words.
    for i in 0..36_u32 {
        let kinds = report.top_emoji.len().min(6) as f32;
        let (cluster, _) = &report.top_emoji[(noise(i + 300).powi(2) * kinds * 0.99) as usize];
        let lane = (i / 2) as f32 / 18.0 * 0.23 + 0.012 * (s.clock * 0.6 + i as f32).sin();
        let x = s.w * if i % 2 == 0 { 0.02 + lane } else { 0.98 - lane };
        let speed = 0.05 + 0.06 * noise(i + 30);
        let y = (noise(i + 60) + s.clock * speed).fract() * (h + 160.0) - 80.0;
        s.emoji(
            cluster,
            s.at(x, y),
            30.0 + (4.0 * noise(i + 90)).floor() * 13.0,
        );
    }
    s.say(
        "The official emoji is",
        (cx, 96.0),
        Align2::CENTER_CENTER,
        s.face(32.0),
        s.w,
        s.scene.ink,
        0.1,
    );
    let landed = s.go(0.3, 0.9);
    if landed > 0.0 {
        let up = (1.0 - bounce(landed)) * 330.0;
        let sway = (s.clock * 2.2).sin() * 5.0;
        s.emoji(&best.0, s.at(cx, 238.0 - up + sway), 196.0);
    }
    s.title(
        &format!("{} times", thousands(counted(best.1, s.go(0.8, 1.3)))),
        (cx, 392.0),
        Align2::CENTER_CENTER,
        66.0,
        s.w,
        s.scene.pop,
        0.8,
    );
    let runners: Vec<&(String, u32)> = report.top_emoji.iter().skip(1).take(5).collect();
    let slot = (s.w * 0.86 / runners.len().max(1) as f32).min(132.0);
    let from = cx - slot * runners.len() as f32 / 2.0;
    let mut bubbles = Vec::new();
    for index in 0..runners.len() {
        let up = spring(s.go(1.3 + 0.1 * index as f32, 0.8));
        bubbles.push(
            Bubble::new(
                s.at(
                    from + slot * (index as f32 + 0.5),
                    508.0 + (1.0 - up) * 90.0,
                ),
                vec2(slot - 14.0, 104.0) * s.unit * up.max(0.01),
                mix(s.scene.tones[1], CREAM, 0.16),
            )
            .radius(32.0 * s.unit),
        );
    }
    s.bubbles(bubbles);
    for (index, (cluster, count)) in runners.iter().map(|pair| (&pair.0, pair.1)).enumerate() {
        if s.go(1.5 + 0.1 * index as f32, 0.1) >= 1.0 {
            let x = from + slot * (index as f32 + 0.5);
            s.emoji(cluster, s.at(x, 490.0), 44.0);
            s.put(
                &thousands(count),
                s.at(x, 536.0),
                Align2::CENTER_CENTER,
                s.face(20.0),
                s.scene.ink,
            );
        }
    }
    if let Some(line) = copy::reactions(report, &|who| s.name(who)) {
        s.say(
            &line,
            (cx, 592.0),
            Align2::CENTER_TOP,
            s.small(20.0),
            s.w * 0.74,
            s.scene.ink,
            2.0,
        );
    }
}

fn media(s: &mut Stage<'_>, about: &Subject<'_>) {
    heading(s, "Words weren’t enough.", "", 96.0);
    let all = copy::media(about.report);
    let shown = all.len().min(6);
    let columns = if s.tall() { 2 } else { 3 };
    let places = tiles(s, shown, columns, 160.0, s.h - 36.0, 20.0, (330.0, 250.0));
    let tints = [0xff8552, 0x3fb8af, 0xffc145, 0xe0559a, 0x6c8cff, 0x8ecb4f].map(rgb);
    let mut bubbles = Vec::new();
    let mut moved = Vec::new();
    for (index, (at, size)) in places.iter().enumerate() {
        let landed = spring(s.go(0.4 + 0.12 * index as f32, 0.9));
        let bob = (s.clock * 0.9 + index as f32 * 1.4).sin() * 3.5;
        let center = s.at(at.0, at.1 + bob + (1.0 - landed) * 420.0);
        bubbles.push(
            Bubble::new(center, vec2(size.0, size.1) * s.unit, tints[index])
                .radius(44.0 * s.unit)
                .tail(if index % columns == 0 {
                    Tail::Left
                } else if index % columns + 1 == columns {
                    Tail::Right
                } else {
                    Tail::None
                }),
        );
        moved.push(center);
    }
    s.bubbles(bubbles);
    for (index, (item, center)) in all.iter().zip(moved).enumerate() {
        let size = places[index].1;
        let ink = on(tints[index]);
        let delay = 0.6 + 0.12 * index as f32;
        let edge = center - vec2(size.0 / 2.0 - 30.0, size.1 / 2.0 - 26.0) * s.unit;
        s.emoji(item.emoji, edge + vec2(24.0, 24.0) * s.unit, 48.0);
        let value = (item.value)(ease(s.go(delay, 1.3)));
        let full = (item.value)(1.0);
        let big = s.fit(&full, 58.0, size.0 - 60.0);
        s.put(
            &value,
            edge + vec2(0.0, (size.1 - 52.0) * 0.56 + 8.0) * s.unit,
            Align2::LEFT_CENTER,
            s.face(big),
            ink,
        );
        s.put(
            item.label,
            edge + vec2(0.0, (size.1 - 52.0) * 0.56 + 8.0 + big * 0.62) * s.unit,
            Align2::LEFT_CENTER,
            s.small(18.0),
            ink.gamma_multiply(0.92),
        );
        if let Some(who) = &item.most {
            let at = center + vec2(size.0 / 2.0 - 48.0, -size.1 / 2.0 + 50.0) * s.unit;
            s.face_of(who, at, 50.0, s.go(delay + 0.4, 0.4));
        }
    }
}

fn awards(s: &mut Stage<'_>, about: &Subject<'_>, hand: &mut Hand) {
    heading(
        s,
        "And the award goes to…",
        if hand.posing {
            ""
        } else {
            "Tap one for the runners-up."
        },
        96.0,
    );
    let all = copy::given(about.report, if s.tall() { 10 } else { 12 });
    let columns = if s.tall() { 2 } else { 4 };
    let shown = all.len();
    let places = tiles(s, shown, columns, 176.0, s.h - 30.0, 14.0, (262.0, 158.0));
    let mut tiles = Vec::new();
    let mut drawn = Vec::new();
    for (index, (at, size)) in places.iter().enumerate() {
        let rect = s.rect(*at, *size);
        let landed = spring(s.go(0.45 + 0.06 * index as f32, 0.8));
        let (emoji, title, _) = copy::award(all[index].award);
        let response = s.button(rect, ("award", index), title);
        let hover = if !hand.posing && hand.open.is_none() {
            s.hover(&response)
        } else {
            0.0
        };
        if !hand.posing && response.clicked() && hand.open.is_none() {
            hand.open = Some((index, s.t));
        }
        let color = mix(s.scene.tones[1], s.scene.pop, 0.10 + 0.55 * hover);
        let center = rect.center() + vec2(0.0, (1.0 - landed) * 60.0 - hover * 6.0) * s.unit;
        tiles
            .push(Bubble::new(center, rect.size() * landed.max(0.01), color).radius(30.0 * s.unit));
        drawn.push((index, center, *size, emoji, title, landed));
    }
    s.bubbles(tiles);
    for (index, center, size, emoji, title, landed) in drawn {
        if landed < 0.6 {
            continue;
        }
        let winner = &all[index].places[0];
        let left = center - vec2(size.0 / 2.0 - 20.0, 0.0) * s.unit;
        let line = size.1 * 0.5;
        s.emoji(emoji, left + vec2(17.0, -line * 0.42) * s.unit, 34.0);
        let big = s.fit(title, 19.0, size.0 - 82.0);
        s.put(
            title,
            left + vec2(44.0, -line * 0.42) * s.unit,
            Align2::LEFT_CENTER,
            s.face(big),
            s.scene.ink,
        );
        s.face_of(
            &winner.0,
            left + vec2(19.0, line * 0.36) * s.unit,
            38.0,
            1.0,
        );
        let name = s.name(&winner.0);
        s.put(
            &name,
            left + vec2(48.0, line * 0.22) * s.unit,
            Align2::LEFT_CENTER,
            s.face(s.fit(&name, 20.0, size.0 - 92.0)),
            s.scene.pop,
        );
        s.put(
            &copy::earned(all[index].award, winner.1),
            left + vec2(48.0, line * 0.54) * s.unit,
            Align2::LEFT_CENTER,
            s.small(13.5),
            s.scene.ink.gamma_multiply(0.82),
        );
    }
    if let Some((index, since)) = hand.open {
        podium(s, all[index.min(shown - 1)], s.t - since);
        if s.ui.input(|input| input.pointer.any_click()) && s.t - since > 0.15 {
            hand.open = None;
        }
    }
}

/// An award's three best on their steps.
fn podium(s: &mut Stage<'_>, ranking: &crate::wrapped::Ranking, t: f32) {
    let shown = ease(t / 0.35);
    s.ui.painter()
        .rect_filled(s.screen, 0.0, s.scene.tones[2].gamma_multiply(shown));
    let outer = std::mem::replace(&mut s.t, t);
    let (emoji, title, line) = copy::award(ranking.award);
    let cx = s.w / 2.0;
    if t > 0.1 {
        s.emoji(
            emoji,
            s.at(cx, 98.0 + (1.0 - spring(t / 0.8)) * -80.0),
            74.0,
        );
    }
    s.title(
        title,
        (cx, 178.0),
        Align2::CENTER_CENTER,
        s.fit(title, 60.0, s.w * 0.86),
        s.w,
        s.scene.ink,
        0.15,
    );
    s.say(
        line,
        (cx, 220.0),
        Align2::CENTER_TOP,
        s.small(20.0),
        s.w * 0.7,
        s.scene.dim(),
        0.4,
    );
    let wide = (s.w * 0.28).min(210.0);
    let steps = [
        (0, 0.0, 220.0, 0xffce4f),
        (1, -1.0, 160.0, 0xdfe6f2),
        (2, 1.0, 116.0, 0xf0a36b),
    ];
    let mut blocks = Vec::new();
    for (place, side, high, color) in steps {
        if place < ranking.places.len() {
            let high = high * spring((t - 0.75 + 0.2 * place as f32) / 0.9).max(0.01);
            blocks.push(
                Bubble::new(
                    s.at(cx + side * (wide + 12.0), s.h - 10.0 - high / 2.0),
                    vec2(wide, high + 40.0) * s.unit,
                    rgb(color),
                )
                .radius(28.0 * s.unit),
            );
        }
    }
    s.bubbles(blocks);
    for (place, side, high, _) in steps {
        let Some((who, value)) = ranking.places.get(place) else {
            continue;
        };
        let risen = spring((t - 0.75 + 0.2 * place as f32) / 0.9);
        let x = cx + side * (wide + 12.0);
        let top = s.h - 30.0 - high * risen;
        let there = ease((t - 0.6 + 0.2 * place as f32) / 0.4);
        s.face_of(
            who,
            s.at(x, top - 66.0),
            if place == 0 { 88.0 } else { 70.0 },
            there,
        );
        let name = s.name(who);
        s.put(
            &name,
            s.at(x, top + 34.0),
            Align2::CENTER_CENTER,
            s.face(s.fit(&name, 25.0, wide - 24.0)),
            rgb(0x2b1420).gamma_multiply(there),
        );
        s.put(
            &copy::earned(ranking.award, *value),
            s.at(x, top + 62.0),
            Align2::CENTER_CENTER,
            s.small(14.0),
            rgb(0x2b1420).gamma_multiply(there * 0.8),
        );
    }
    s.t = outer;
}

fn versus(s: &mut Stage<'_>, about: &Subject<'_>, hand: &mut Hand) {
    let people = &about.report.people;
    let count = people.len().min(12);
    let [a, b] = hand
        .rivals
        .unwrap_or([0, 1])
        .map(|index| index.min(count - 1));
    let sides = [&people[a], &people[b]];
    let colors = sides.map(|person| s.color(&person.who));
    let (cx, more) = (s.w / 2.0, s.room());
    let down = 70.0 * more;
    // Two halves that slam together along a slant.
    let shut = spring(s.go(0.05, 0.8));
    let slant = 70.0;
    for (side, color) in [(-1.0, colors[0]), (1.0, colors[1])] {
        let off = side * (1.0 - shut) * s.w * 0.6;
        let edge = [
            s.at(cx + slant + off, -10.0),
            s.at(cx - slant + off, s.h + 10.0),
        ];
        let far = if side < 0.0 { -s.w } else { s.w * 2.0 };
        let mut corners = vec![edge[0], edge[1], s.at(far, s.h + 10.0), s.at(far, -10.0)];
        if side > 0.0 {
            corners.reverse();
        }
        s.ui.painter().add(Shape::convex_polygon(
            corners,
            mix(color, Color32::BLACK, 0.12),
            Stroke::NONE,
        ));
    }
    let edge = if s.tall() { 0.215 } else { 0.17 };
    let ends = [s.w * edge, s.w * (1.0 - edge)];
    for side in 0..2 {
        let person = sides[side];
        let x = ends[side];
        let from = if side == 0 { -1.0 } else { 1.0 };
        let landed = ease(s.go(0.35, 0.7));
        let face = if s.tall() { 112.0 + 28.0 * more } else { 150.0 };
        s.face_of(
            &person.who,
            s.at(x + from * (1.0 - landed) * 300.0, 178.0 + down),
            face,
            landed,
        );
        let name = s.name(&person.who);
        s.title(
            &name,
            (x, 288.0 + 1.3 * down),
            Align2::CENTER_CENTER,
            s.fit(&name, 38.0, s.w * 0.29),
            s.w * 0.5,
            Color32::WHITE,
            0.5,
        );
        if count > 2 && !hand.posing {
            for (step, icon, away) in [
                (count - 1, Icon::ChevronLeft, -1.0),
                (1, Icon::ChevronRight, 1.0),
            ] {
                let rect = s.rect((x + away * (face / 2.0 + 34.0), 178.0 + down), (44.0, 44.0));
                let response = s.button(
                    rect,
                    ("rival", side, step),
                    if away < 0.0 {
                        "Previous person"
                    } else {
                        "Next person"
                    },
                );
                let hover = s.hover(&response);
                s.ui.painter().circle_filled(
                    rect.center(),
                    rect.width() / 2.0,
                    Color32::from_white_alpha((36.0 + 50.0 * hover) as u8),
                );
                crate::theme::paint_icon(s.ui, icon, rect, 22.0 * s.unit, Color32::WHITE);
                if response.clicked() {
                    let mut rivals = [a, b];
                    rivals[side] = (rivals[side] + step) % count;
                    if rivals[0] == rivals[1] {
                        rivals[side] = (rivals[side] + step) % count;
                    }
                    hand.rivals = Some(rivals);
                }
            }
        }
    }
    let duels = copy::duels(sides[0], sides[1]);
    let top = 344.0 + 1.6 * down;
    let slot = ((s.h - top - 12.0) / duels.len() as f32).min(56.0 + 26.0 * more);
    let mut score = [0, 0];
    let mut labels = Vec::new();
    for (index, duel) in duels.iter().enumerate() {
        let y = top + slot * (index as f32 + 0.5);
        let delay = 0.9 + 0.22 * index as f32;
        for side in 0..2 {
            score[side] += u32::from(duel.winner == Some(side));
            let won = duel.winner == Some(side);
            let ink = if won {
                Color32::WHITE
            } else {
                Color32::from_white_alpha(170)
            };
            s.say(
                &duel.values[side],
                (cx + if side == 0 { -118.0 } else { 118.0 }, y),
                if side == 0 {
                    Align2::RIGHT_CENTER
                } else {
                    Align2::LEFT_CENTER
                },
                s.face(if won { 32.0 } else { 23.0 }),
                s.w * 0.4,
                ink,
                delay,
            );
        }
        labels.push((duel.label, y, delay));
    }
    let plates = labels
        .iter()
        .map(|(_, y, delay)| {
            let up = spring(s.go(*delay, 0.6));
            Bubble::new(
                s.at(cx, *y),
                vec2(196.0, slot.min(56.0) * 0.72) * s.unit * up.max(0.01),
                rgb(0x24133f),
            )
        })
        .chain(std::iter::once(
            Bubble::new(
                s.at(cx, 178.0 + down),
                vec2(118.0, 92.0) * s.unit * spring(s.go(0.6, 0.8)).max(0.01),
                rgb(0x24133f),
            )
            .radius(34.0 * s.unit)
            .turn((s.clock * 1.5).sin() * 0.05),
        ))
        .collect();
    s.bubbles(plates);
    for (label, y, delay) in labels {
        s.put(
            label,
            s.at(cx, y),
            Align2::CENTER_CENTER,
            s.small(15.0),
            Color32::WHITE.gamma_multiply(s.go(delay + 0.2, 0.3)),
        );
    }
    let done = s.go(0.9 + 0.22 * duels.len() as f32, 0.5);
    let middle = if done < 1.0 {
        "vs".to_owned()
    } else {
        format!("{}–{}", score[0], score[1])
    };
    s.put(
        &middle,
        s.at(cx, 178.0 + down),
        Align2::CENTER_CENTER,
        s.face(if done < 1.0 { 44.0 } else { 38.0 }),
        s.scene.pop.gamma_multiply(s.go(0.8, 0.2)),
    );
}

/// The first and last day a report covers, short.
pub fn day(date: Date) -> String {
    date.strftime("%-d %b").to_string()
}
