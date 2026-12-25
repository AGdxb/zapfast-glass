//! The stage a scene is played on: its measures, its clock, and what every
//! scene draws with.
//!
//! A scene is laid out in stage units, 700 of them to the window's height,
//! so it fills a small window and a large screen alike.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use egui::{Align, Align2, Color32, FontId, Galley, Pos2, Rect, Shape, Vec2, pos2, vec2};

use super::gl::{self, Bubble, Tones};
use crate::theme::{self, Palette};
use crate::ui::widgets;
use crate::wrapped::Who;

/// The colours one scene is played in.
#[derive(Clone, Copy, Debug)]
pub struct Scene {
    pub tones: Tones,
    /// What is written on them.
    pub ink: Color32,
    /// The one thing that should catch the eye.
    pub pop: Color32,
}

impl Scene {
    pub fn dim(&self) -> Color32 {
        self.ink.gamma_multiply(0.72)
    }
}

/// Everybody's colour, by rank.
pub const COLORS: [Color32; 10] = [
    Color32::from_rgb(255, 84, 112),
    Color32::from_rgb(66, 135, 255),
    Color32::from_rgb(255, 176, 32),
    Color32::from_rgb(18, 196, 142),
    Color32::from_rgb(164, 92, 255),
    Color32::from_rgb(255, 122, 41),
    Color32::from_rgb(38, 198, 218),
    Color32::from_rgb(240, 98, 196),
    Color32::from_rgb(140, 198, 62),
    Color32::from_rgb(198, 128, 88),
];

/// One of the chat's people, as every scene shows them.
#[derive(Clone, Debug)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub color: Color32,
    pub picture: Option<PathBuf>,
}

pub type Cast = HashMap<Who, Member>;

pub struct Stage<'a> {
    pub ui: &'a mut egui::Ui,
    pub palette: &'a Palette,
    pub cast: &'a Cast,
    pub scene: Scene,
    pub screen: Rect,
    /// Points to a stage unit.
    pub unit: f32,
    pub w: f32,
    pub h: f32,
    /// Seconds since the scene came on.
    pub t: f32,
    /// Seconds of the show, for what never stops moving.
    pub clock: f32,
}

/// 0 to 1, fast first and settling at the end.
pub fn ease(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(4)
}

/// 0 to 1 past the mark and back, as something with weight lands.
pub fn spring(x: f32) -> f32 {
    if x <= 0.0 {
        0.0
    } else if x >= 1.0 {
        1.0
    } else {
        1.0 - (-6.2 * x).exp() * (9.5 * x).cos() * (1.0 - x)
    }
}

/// A fixed number between 0 and 1 for `seed`: the same scatter every time.
pub fn noise(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995;
    x ^= x >> 15;
    x = x.wrapping_mul(0x85eb_ca6b);
    x ^= x >> 13;
    x = x.wrapping_mul(0xc2b2_ae35);
    x ^= x >> 16;
    x as f32 / u32::MAX as f32
}

pub fn thousands(number: u32) -> String {
    let digits = number.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// What is written on a bubble of this colour.
pub fn on(color: Color32) -> Color32 {
    let [r, g, b, _] = color.to_array().map(f32::from);
    if 0.299 * r + 0.587 * g + 0.114 * b > 172.0 {
        Color32::from_rgb(48, 20, 40)
    } else {
        Color32::WHITE
    }
}

impl Stage<'_> {
    pub fn at(&self, x: f32, y: f32) -> Pos2 {
        self.screen.min + vec2(x, y) * self.unit
    }

    pub fn rect(&self, center: (f32, f32), size: (f32, f32)) -> Rect {
        Rect::from_center_size(
            self.at(center.0, center.1),
            vec2(size.0, size.1) * self.unit,
        )
    }

    /// How far something that starts at `delay` and takes `length` is, from
    /// 0 to 1.
    pub fn go(&self, delay: f32, length: f32) -> f32 {
        ((self.t - delay) / length).clamp(0.0, 1.0)
    }

    /// Whether the window is taller than it is wide, or nearly.
    pub fn tall(&self) -> bool {
        self.w < 860.0
    }

    /// How much of a phone's height there is to fill, from 0 in a window as
    /// high as it is wide to 1.
    pub fn room(&self) -> f32 {
        if self.tall() {
            ((self.h - 700.0) / 400.0).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// The show's own heavy face.
    pub fn face(&self, size: f32) -> FontId {
        theme::wrapped(size * self.unit)
    }

    /// The interface's face, for what is small.
    pub fn small(&self, size: f32) -> FontId {
        theme::semibold(size * self.unit)
    }

    /// The largest size up to `size` at which `text` is no wider than `width`.
    pub fn fit(&self, text: &str, size: f32, width: f32) -> f32 {
        // Measured small: every letter measured is drawn and kept, and large
        // ones by the hundred fill the memory.
        const SMALL: f32 = 20.0;
        let wide = self
            .ui
            .painter()
            .layout_no_wrap(text.to_owned(), self.face(SMALL), Color32::WHITE)
            .size()
            .x
            / self.unit;
        size.min(width / wide.max(0.2) * SMALL)
    }

    fn lay(
        &self,
        text: &str,
        font: FontId,
        color: Color32,
        width: f32,
        align: Align,
    ) -> Arc<Galley> {
        let mut job =
            egui::text::LayoutJob::simple(text.to_owned(), font.clone(), color, width * self.unit);
        job.halign = align;
        // The heavy face stands closer than its line height.
        for section in &mut job.sections {
            section.format.line_height = Some(font.size * 1.02);
        }
        self.ui.painter().layout_job(job)
    }

    /// Big type whose letters pop in one after the other. `anchor` says which
    /// point of the text lies at (`x`, `y`). Returns its rectangle.
    #[allow(clippy::too_many_arguments)]
    pub fn title(
        &self,
        text: &str,
        (x, y): (f32, f32),
        anchor: Align2,
        size: f32,
        width: f32,
        color: Color32,
        delay: f32,
    ) -> Rect {
        let galley = self.lay(text, self.face(size), color, width, anchor.x());
        let (origin, rect) = placed(&galley, self.at(x, y), anchor);
        let letters = galley
            .rows
            .iter()
            .map(|row| row.row.glyphs.len())
            .sum::<usize>();
        let step = (0.5 / letters.max(1) as f32).min(0.045);
        let shape = popping(galley, origin, self.t - delay, step, size * self.unit);
        self.ui.painter().add(shape);
        rect
    }

    /// Text that fades up into its place.
    #[allow(clippy::too_many_arguments)]
    pub fn say(
        &self,
        text: &str,
        (x, y): (f32, f32),
        anchor: Align2,
        font: FontId,
        width: f32,
        color: Color32,
        delay: f32,
    ) -> Rect {
        let shown = ease(self.go(delay, 0.6));
        let galley = self.lay(text, font, color.gamma_multiply(shown), width, anchor.x());
        let at = self.at(x, y + 16.0 * (1.0 - shown));
        let (origin, rect) = placed(&galley, at, anchor);
        if shown > 0.0 {
            self.ui.painter().galley(origin, galley, color);
        }
        rect
    }

    /// Text that is simply there, at `opacity`: on something that moves.
    pub fn put(&self, text: &str, at: Pos2, anchor: Align2, font: FontId, color: Color32) -> Rect {
        self.ui.painter().text(at, anchor, text, font, color)
    }

    /// Draws bubbles over what is there already.
    pub fn bubbles(&self, bubbles: Vec<Bubble>) {
        self.ui.painter().add(gl::bubbles(self.screen, bubbles));
    }

    /// Somebody's picture in a ring, at `opacity`.
    pub fn face_of(&mut self, who: &str, center: Pos2, size: f32, opacity: f32) {
        let Some(member) = self.cast.get(who).cloned() else {
            return;
        };
        self.picture(
            &member.id,
            &member.name,
            member.picture.as_deref(),
            center,
            size,
            opacity,
        );
    }

    pub fn picture(
        &mut self,
        id: &str,
        name: &str,
        picture: Option<&std::path::Path>,
        center: Pos2,
        size: f32,
        opacity: f32,
    ) {
        if opacity <= 0.0 {
            return;
        }
        let size = size * self.unit;
        let ring = (size * 0.055).max(2.0);
        let rect = Rect::from_center_size(center, Vec2::splat(size));
        let mut child = self
            .ui
            .new_child(egui::UiBuilder::new().max_rect(rect.expand(ring)));
        child.set_opacity(opacity);
        child
            .painter()
            .circle_filled(center, size / 2.0 + ring, Color32::WHITE);
        widgets::paint_avatar(&child, self.palette, rect, name, id, picture);
    }

    pub fn emoji(&self, cluster: &str, center: Pos2, size: f32) {
        let rect = Rect::from_center_size(center, Vec2::splat(size * self.unit));
        crate::emoji::paint_cluster(self.ui, cluster, rect);
    }

    pub fn name(&self, who: &str) -> String {
        self.cast
            .get(who)
            .map_or_else(|| "Someone".to_owned(), |member| member.name.clone())
    }

    pub fn color(&self, who: &str) -> Color32 {
        self.cast.get(who).map_or(COLORS[9], |member| member.color)
    }

    /// Something to click. Drawn before it is asked, so the caller moves it
    /// by what the last frame said.
    pub fn button(
        &self,
        rect: Rect,
        name: impl std::hash::Hash + std::fmt::Debug,
        label: &str,
    ) -> egui::Response {
        let id = egui::Id::unique("wrapped").with(name);
        let response = self
            .ui
            .interact(rect, id, egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        response
    }

    /// 0 to 1 while the pointer is over what `response` answers for.
    pub fn hover(&self, response: &egui::Response) -> f32 {
        self.ui
            .ctx()
            .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.14)
    }
}

/// Where a galley goes for `anchor` to lie at `at`, and what it covers.
fn placed(galley: &Galley, at: Pos2, anchor: Align2) -> (Pos2, Rect) {
    // The galley's own origin is already its left, middle or right.
    let height = galley.size().y;
    let top = match anchor.y() {
        Align::Min => at.y,
        Align::Center => at.y - height / 2.0,
        Align::Max => at.y - height,
    };
    let origin = pos2(at.x, top);
    (origin, galley.rect.translate(origin.to_vec2()))
}

/// The galley with each letter as far into its landing as `t` says.
fn popping(galley: Arc<Galley>, origin: Pos2, t: f32, step: f32, size: f32) -> Shape {
    const LAND: f32 = 0.62;
    let letters: usize = galley.rows.iter().map(|row| row.row.glyphs.len()).sum();
    if t >= step * letters as f32 + LAND {
        return Shape::galley(origin, galley, Color32::WHITE);
    }
    if t <= 0.0 {
        return Shape::Noop;
    }
    let mut galley = (*galley).clone();
    let mut index = 0;
    for placed in &mut galley.rows {
        let row = Arc::make_mut(&mut placed.row);
        let vertices = &mut row.visuals.mesh.vertices;
        for glyph in &row.glyphs {
            let mine = t - step * index as f32;
            index += 1;
            let first = glyph.first_vertex as usize;
            if glyph.uv_rect.is_nothing() || first + 4 > vertices.len() {
                continue;
            }
            let x = mine / LAND;
            let scale = spring(x);
            let (sin, cos) =
                ((1.0 - spring(x)) * if index % 2 == 0 { 0.35 } else { -0.35 }).sin_cos();
            let drop = (1.0 - ease(x)) * size * 0.35;
            let letter = &mut vertices[first..first + 4];
            let mut bounds = Rect::NOTHING;
            for vertex in letter.iter() {
                bounds.extend_with(vertex.pos);
            }
            let foot = pos2(bounds.center().x, bounds.bottom());
            for vertex in letter {
                let from = (vertex.pos - foot) * scale;
                vertex.pos = foot
                    + vec2(from.x * cos - from.y * sin, from.x * sin + from.y * cos)
                    + vec2(0.0, drop);
                vertex.color = vertex.color.gamma_multiply((x * 5.0).clamp(0.0, 1.0));
            }
        }
    }
    // Letters on their way leave the text's own box.
    galley.mesh_bounds = galley.mesh_bounds.expand(size);
    Shape::galley(origin, Arc::new(galley), Color32::WHITE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_well() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_000), "1,000");
        assert_eq!(thousands(25_185), "25,185");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }

    #[test]
    fn what_moves_starts_and_ends_where_it_should() {
        for curve in [ease, spring] {
            assert_eq!(
                (curve(-1.0), curve(0.0), curve(1.0), curve(2.0)),
                (0.0, 0.0, 1.0, 1.0)
            );
        }
        assert!(
            (0..100).any(|x| spring(x as f32 / 100.0) > 1.05),
            "it overshoots"
        );
        assert!((0..1_000).all(|seed| (0.0..=1.0).contains(&noise(seed))));
    }
}
