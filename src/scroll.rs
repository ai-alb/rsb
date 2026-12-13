//! Wheel scrolling as in SumatraPDF. The view chases a target offset, so more
//! notches only move the target and the speed stays continuous. Over the scroll
//! bar one notch is half a window.

use eframe::egui;

/// Points per wheel notch (egui default 40 felt slow).
pub const WHEEL_STEP: f32 = 120.0;
/// Scroll bar width when hovered; the fast wheel zone starts at its left edge.
pub const BAR_WIDTH: f32 = 16.0;
/// Share of the remaining distance closed per second: much softer than SumatraPDF's 15 (95 % in 0.75 s, not 0.2 s).
const RATE: f32 = 4.0;
/// The glide ends when this close to the target.
const SNAP: f32 = 0.5;
/// Wheel speed at the column's right edge and in the margin right of it, times the normal notch (html `ZONE_MAX`).
const ZONE_MAX: f32 = 10.0;

#[derive(Default)]
pub struct Glide {
    pos: f32,
    target: f32,
    active: bool,
    // The scroll area as it was last frame.
    offset: f32,
    max: f32,
    view: f32,
    bar_left: f32,
    // The text column on screen: its middle and its right edge.
    col_mid: f32,
    col_right: f32,
}

impl Glide {
    /// The content above the view grew by `by`: move with it. Returns the new offset.
    pub fn shift(&mut self, by: f32) -> f32 {
        self.pos += by;
        self.target += by;
        self.offset += by;
        self.max += by;
        self.offset
    }

    /// The text column as it is now: left edge and width.
    pub fn column(&mut self, left: f32, width: f32) {
        self.col_mid = left + width / 2.0;
        self.col_right = left + width;
    }

    /// Notch size factor at screen position `x` (html `zoneMult`, user 2026-12-13): 1 left of the column's middle,
    /// rising to `ZONE_MAX` at its right edge, and that in the margin right of it.
    fn zone(&self, x: f32) -> f32 {
        let span = self.col_right - self.col_mid;
        if span <= 0.0 {
            return 1.0;
        }
        1.0 + (ZONE_MAX - 1.0) * ((x - self.col_mid) / span).clamp(0.0, 1.0)
    }

    pub fn stop(&mut self) {
        self.active = false;
    }

    /// Glides to `offset` as the wheel does (read aloud follows the voice with it). A glide that runs is re-aimed.
    pub fn to(&mut self, offset: f32) {
        if !self.active {
            self.active = true;
            self.pos = self.offset;
        }
        self.target = offset.clamp(0.0, self.max);
    }

    /// Call before the scroll area. Returns the offset to set, if gliding. `held`: the wheel belongs to something else
    /// (the footnote preview), so it does not move the book.
    pub fn step(&mut self, ctx: &egui::Context, held: bool) -> Option<f32> {
        let ppp = ctx.pixels_per_point();
        let (wheel, dt, pressed) = ctx.input(|i| {
            // The window margin right of the bar counts as the bar.
            let at = i.pointer.hover_pos().map_or(0.0, |p| p.x);
            let over_bar = i.pointer.hover_pos().is_some() && at >= self.bar_left;
            let zone = WHEEL_STEP * self.zone(at);
            let step = if over_bar { (self.view / 2.0).max(zone) } else { zone };
            let mut wheel = 0.0_f32;
            for event in &i.events {
                let egui::Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers, .. } = event else {
                    continue;
                };
                // Ctrl + wheel is zoom, Shift + wheel is sideways.
                if held || modifiers.ctrl || modifiers.command || modifiers.shift {
                    continue;
                }
                let notches = match unit {
                    egui::MouseWheelUnit::Line => delta.y,
                    egui::MouseWheelUnit::Point => delta.y / WHEEL_STEP,
                    egui::MouseWheelUnit::Page => delta.y * self.view / WHEEL_STEP,
                };
                wheel -= notches * step;
            }
            (wheel, i.unstable_dt, i.pointer.any_pressed())
        });
        if pressed {
            self.active = false;
        }
        // The first frame of a glide has no frame time of its own: assume 60 Hz.
        let mut dt = dt.clamp(0.0005, 0.05);
        if wheel != 0.0 {
            if !self.active {
                self.active = true;
                self.pos = self.offset;
                self.target = self.offset;
                dt = 1.0 / 60.0;
            }
            self.target = (self.target + wheel).clamp(0.0, self.max);
        }
        if !self.active {
            return None;
        }
        let rest = self.target - self.pos;
        if rest.abs() < SNAP {
            self.pos = self.target;
            self.active = false;
        } else {
            self.pos += rest * (1.0 - (-RATE * dt).exp());
        }
        ctx.request_repaint();
        // Whole screen pixels only: every block then moves by the same whole pixels, so lines do not shimmer.
        Some((self.pos * ppp).round() / ppp)
    }

    /// Call after the scroll area with what it ended up with.
    pub fn follow(&mut self, offset: f32, content_height: f32, view: egui::Rect) {
        // Something else moved the view (bar drag, re-layout): leave it there.
        if self.active && (offset - self.pos).abs() > 1.5 {
            self.active = false;
        }
        self.offset = offset;
        self.max = (content_height - view.height()).max(0.0);
        self.view = view.height();
        self.bar_left = view.right() - BAR_WIDTH;
    }
}
