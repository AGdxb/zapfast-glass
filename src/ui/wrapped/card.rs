//! The last scene: everything on one card, to send or to keep.

use egui::{Align2, Color32, Rect, vec2};

use super::copy;
use super::gl::{self, Bubble, Ground, Tail};
use super::scenes::{Ask, Hand, Subject, mix, pill};
use super::stage::{Stage, ease, noise, on, spring, thousands};

const CREAM: Color32 = Color32::from_rgb(255, 246, 230);

pub fn finale(s: &mut Stage<'_>, about: &Subject<'_>, hand: &mut Hand) {
    let tall = s.tall();
    // Nine by sixteen, as a phone shows a picture.
    let high = if hand.filming {
        s.h - 60.0
    } else if tall {
        s.h - 250.0
    } else {
        s.h - 116.0
    };
    let wide = high * 9.0 / 16.0;
    let landed = spring(s.go(0.1, 1.0));
    let x = if tall || hand.filming {
        s.w / 2.0
    } else {
        s.w * 0.5 - 170.0
    };
    let y = if hand.filming {
        s.h / 2.0
    } else if tall {
        64.0 + high / 2.0
    } else {
        72.0 + high / 2.0
    };
    let card = s.rect((x, y + (1.0 - landed) * 700.0), (wide, high));
    if landed >= 1.0 {
        hand.card = Some(card);
    }
    if !hand.posing {
        s.ui.painter().add(
            egui::epaint::Shadow {
                offset: [0, 18],
                blur: 60,
                spread: 0,
                color: Color32::from_black_alpha(110),
            }
            .as_shape(card, 0.0),
        );
    }
    draw(s, about, card);
    if hand.posing {
        return;
    }
    let (bx, by) = if tall {
        (s.w / 2.0, 64.0 + high + 48.0)
    } else {
        (x + wide / 2.0 + 190.0, s.h * 0.5)
    };
    if tall {
        for (index, (name, label, ask)) in [
            ("send", "Send to chat", Ask::Send),
            ("copy", "Copy", Ask::Copy),
            ("save", "Save…", Ask::Save),
        ]
        .into_iter()
        .enumerate()
        {
            if pill(
                s,
                name,
                label,
                (bx + (index as f32 - 1.0) * 176.0, by),
                0.9 + 0.1 * index as f32,
                false,
            ) {
                hand.ask = Some(ask);
            }
        }
        if pill(
            s,
            "video",
            "Export video",
            (bx - 108.0, by + 60.0),
            1.2,
            true,
        ) {
            hand.ask = Some(Ask::Video);
        }
        if pill(
            s,
            "again",
            "Watch it again",
            (bx + 120.0, by + 60.0),
            1.3,
            false,
        ) {
            hand.ask = Some(Ask::Replay);
        }
        return;
    }
    s.title(
        "That’s a wrap.",
        (bx, by - 164.0),
        Align2::CENTER_CENTER,
        46.0,
        380.0,
        s.scene.ink,
        0.6,
    );
    s.say(
        "Now make everyone else look at it.",
        (bx, by - 126.0),
        Align2::CENTER_TOP,
        s.small(18.0),
        380.0,
        s.scene.dim(),
        0.9,
    );
    if pill(s, "video", "Export video", (bx, by - 36.0), 1.1, true) {
        hand.ask = Some(Ask::Video);
    }
    for (index, (name, label, ask)) in [
        ("send", "Send picture to chat", Ask::Send),
        ("copy", "Copy picture", Ask::Copy),
        ("save", "Save picture…", Ask::Save),
        ("again", "Watch it again", Ask::Replay),
    ]
    .into_iter()
    .enumerate()
    {
        if pill(
            s,
            name,
            label,
            (bx, by + 38.0 + 56.0 * index as f32),
            1.25 + 0.1 * index as f32,
            false,
        ) {
            hand.ask = Some(ask);
        }
    }
}

/// The card, laid out 360 wide and 640 tall.
fn draw(s: &mut Stage<'_>, about: &Subject<'_>, card: Rect) {
    let report = about.report;
    let one = card.width() / 360.0;
    let scale = one / s.unit;
    let at = |x: f32, y: f32| card.min + vec2(x, y) * one;
    let outer = s.ui.clip_rect();
    s.ui.set_clip_rect(card.intersect(outer));
    let tones = [
        Color32::from_rgb(0xff, 0x5a, 0x36),
        Color32::from_rgb(0xff, 0x84, 0x52),
        Color32::from_rgb(0xe0, 0x35, 0x5f),
    ];
    s.ui.painter().add(gl::ground(
        card,
        Ground {
            tones,
            before: tones,
            spread: 1.0,
            from: card.center(),
            time: 3.0,
            opacity: 1.0,
        },
    ));
    let screen = s.screen;
    let around = |bubbles: Vec<Bubble>| gl::bubbles(screen, bubbles);
    let colors: Vec<Color32> = report
        .people
        .iter()
        .take(6)
        .map(|p| s.color(&p.who))
        .collect();
    // A few that peek in from the edges.
    let peeking = [
        (348.0, 26.0, 104.0),
        (356.0, 246.0, 84.0),
        (10.0, 628.0, 110.0),
        (352.0, 614.0, 92.0),
    ];
    s.ui.painter().add(around(
        peeking
            .iter()
            .enumerate()
            .map(|(index, (x, y, size))| {
                Bubble::new(
                    at(*x, *y),
                    vec2(*size, size * 0.66) * one,
                    colors[(index + 1) % colors.len().max(1)],
                )
                .radius(size * 0.26 * one)
                .tail(if *x < 180.0 { Tail::Right } else { Tail::Left })
                .turn((noise(index as u32 + 11) - 0.5) * 0.8)
            })
            .collect(),
    ));
    let face = |size: f32| s.face(size * scale);
    let small = |size: f32| s.small(size * scale);
    let put = |text: &str, x: f32, y: f32, anchor: Align2, font: egui::FontId, color: Color32| {
        s.put(text, at(x, y), anchor, font, color)
    };
    let fit = |text: &str, size: f32, width: f32| s.fit(text, size, width);
    let year = report
        .year
        .map_or_else(|| "all time".to_owned(), |year| year.to_string());
    put(
        &format!("{year}, wrapped"),
        26.0,
        42.0,
        Align2::LEFT_CENTER,
        face(19.0),
        Color32::from_rgb(255, 224, 102),
    );
    put(
        about.title,
        26.0,
        78.0,
        Align2::LEFT_CENTER,
        face(fit(about.title, 42.0, 270.0)),
        CREAM,
    );
    let messages = thousands(report.messages);
    put(
        &messages,
        24.0,
        144.0,
        Align2::LEFT_CENTER,
        face(fit(&messages, 86.0, 300.0)),
        CREAM,
    );
    put(
        "messages",
        28.0,
        202.0,
        Align2::LEFT_CENTER,
        face(22.0),
        CREAM,
    );

    // The three who wrote the most.
    let podium = &report.people[..report.people.len().min(3)];
    let most = podium[0].messages.max(1) as f32;
    let bars = podium
        .iter()
        .enumerate()
        .map(|(index, person)| {
            let long = 96.0 + 166.0 * person.messages as f32 / most;
            Bubble::new(
                at(66.0 + long / 2.0, 246.0 + 48.0 * index as f32),
                vec2(long, 38.0) * one,
                s.color(&person.who),
            )
            .shadow(0.22)
        })
        .collect();
    s.ui.painter().add(around(bars));
    let mut faces = Vec::new();
    for (index, person) in podium.iter().enumerate() {
        let y = 246.0 + 48.0 * index as f32;
        let ink = on(s.color(&person.who));
        let name = s.name(&person.who);
        let long = 96.0 + 166.0 * person.messages as f32 / most;
        let count = thousands(person.messages);
        put(
            &count,
            66.0 + long - 14.0,
            y,
            Align2::RIGHT_CENTER,
            face(14.0),
            ink.gamma_multiply(0.85),
        );
        put(
            &name,
            82.0,
            y,
            Align2::LEFT_CENTER,
            face(fit(&name, 18.0, long - 84.0)),
            ink,
        );
        faces.push((person.who.clone(), at(44.0, y)));
    }
    // Four facts, each on its own cushion.
    let mut facts = vec![
        ("days in a row".to_owned(), report.streak.days.to_string()),
        ("prime time".to_owned(), copy::hour(report.peak_hour())),
    ];
    if let Some((word, _)) = report.top_words.first() {
        facts.push(("word of the year".to_owned(), format!("“{word}”")));
    }
    if let Some((emoji, count)) = report.top_emoji.first() {
        facts.push((format!("{} times", thousands(*count)), emoji.clone()));
    }
    let tile = |index: usize| {
        at(
            100.0 + 160.0 * (index % 2) as f32,
            432.0 + 84.0 * (index / 2) as f32,
        )
    };
    let cushions = (0..facts.len())
        .map(|index| {
            Bubble::new(
                tile(index),
                vec2(150.0, 74.0) * one,
                mix(CREAM, tones[1], 0.06),
            )
            .radius(22.0 * one)
            .shadow(0.25)
        })
        .collect();
    s.ui.painter().add(around(cushions));
    let ink = Color32::from_rgb(64, 16, 34);
    for (index, (label, value)) in facts.iter().enumerate() {
        let center = tile(index);
        let line = center - vec2(0.0, 10.0) * one;
        if index == 3 {
            s.emoji(value, line - vec2(0.0, 3.0) * one, 32.0 * scale);
        } else {
            s.put(
                value,
                line,
                Align2::CENTER_CENTER,
                face(fit(value, 27.0, 128.0)),
                ink,
            );
        }
        s.put(
            label,
            center + vec2(0.0, 19.0) * one,
            Align2::CENTER_CENTER,
            small(12.0),
            ink.gamma_multiply(0.75),
        );
    }
    if about.group
        && let Some(duo) = report.duos.first()
    {
        let line = format!("{} + {}", s.name(&duo.a), s.name(&duo.b));
        s.put(
            "inseparable",
            at(180.0, 574.0),
            Align2::CENTER_CENTER,
            small(12.0),
            CREAM.gamma_multiply(0.85),
        );
        s.put(
            &line,
            at(180.0, 594.0),
            Align2::CENTER_CENTER,
            face(fit(&line, 22.0, 250.0)),
            CREAM,
        );
    }
    s.put(
        "ZapFast Glass",
        at(180.0, 624.0),
        Align2::CENTER_CENTER,
        small(10.0),
        CREAM.gamma_multiply(0.6),
    );
    let there = ease(s.go(0.2, 0.4));
    for (who, center) in faces {
        s.face_of(&who, center, 36.0 * scale, there);
    }
    s.ui.set_clip_rect(outer);
}
