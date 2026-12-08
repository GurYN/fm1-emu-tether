//! The FM-1's front panel in the proportions of the instrument itself, beside crate::panel's, whose screen is drawn
//! twice the size to be read. Measured on a straight-on picture of an FM-1 (the numbers below are that picture's
//! pixels, the body 1732 x 1032 of them from (100, 448)); drawn at the scale that gives the screen its 240 pixels.
//! The controls, their ids and their order are crate::panel's, and so are the colours (its themes).

use crate::panel::{canvas, knob, mix, rrect, text, Ctl, State, Theme, AMBER, GREEN, ROOM};
use fm1_map::{Profile, Target};

/// The picture's pixels to the canvas's: the screen's 296 are the LCD's 240.
const S: f32 = 240.0 / 296.0;
const fn px(p: f32) -> f32 {
    14.0 + (p - 100.0) * S
}
const fn py(p: f32) -> f32 {
    14.0 + (p - 448.0) * S
}

pub const W: usize = 1432;
pub const H: usize = 865;
pub const LCD_X: usize = 423;
pub const LCD_Y: usize = 123;

const KNOB_R: f32 = 40.0 * S;
/// Encoders, in crate::panel::ENCS's order: (label, centre x, centre y).
const ENCS: [(&str, f32, f32); 7] = [
    ("SELECT", px(428.0), py(610.0)),
    ("PRESETS", px(245.0), py(792.0)),
    ("ALGORITHM", px(428.0), py(792.0)),
    ("KNOB1", px(1076.0), py(608.0)),
    ("KNOB2", px(1270.0), py(608.0)),
    ("KNOB3", px(1465.0), py(608.0)),
    ("KNOB4", px(1660.0), py(608.0)),
];
const POT: (f32, f32) = (px(245.0), py(610.0));

/// A rectangle of the picture (left, top, width, height), on the canvas.
fn rect(x: f32, y: f32, w: f32, h: f32) -> (usize, usize, usize, usize) {
    (px(x).round() as usize, py(y).round() as usize, (w * S).round() as usize, (h * S).round() as usize)
}

/// Buttons: (label, matrix id, x, y, w, h), crate::panel's names and ids.
pub fn buttons() -> Vec<(&'static str, u8, usize, usize, usize, usize)> {
    let names = crate::panel::buttons();
    let name = |id: u8| names.iter().find(|b| b.1 == id).map_or("", |b| b.0);
    let mut v = Vec::new();
    for (id, x) in [(0u8, 222.0), (1, 358.0)] {
        let (x, y, w, h) = rect(x, 905.0, 97.0, 58.0);
        v.push((name(id), id, x, y, w, h));
    }
    for r in 0..2u8 {
        for i in 0..6u8 {
            let id = 2 + r * 6 + i;
            let (x, y, w, h) = rect(1099.0 + 108.4 * i as f32 - 44.0, 800.0 + 111.0 * r as f32 - 44.0, 88.0, 88.0);
            v.push((name(id), id, x, y, w, h));
        }
    }
    v
}

/// Note keys: (matrix id, x, y, w, h, black), F3..G5 as crate::panel's.
pub fn keys() -> Vec<(u8, usize, usize, usize, usize, bool)> {
    let (first, pitch, kw) = (236.0, 97.4, 80.0);
    let mut v = Vec::new();
    let whites = [0u8, 2, 4, 6, 7, 9, 11, 12, 14, 16, 18, 19, 21, 23, 24, 26];
    for (i, n) in whites.iter().enumerate() {
        let (x, y, w, h) = rect(first + pitch * i as f32 - kw / 2.0, 1235.0, kw, 155.0);
        v.push((14 + n, x, y, w, h, false));
    }
    // a black key sits between white key i and the next
    let blacks = [(1u8, 0usize), (3, 1), (5, 2), (8, 4), (10, 5), (13, 7), (15, 8), (17, 9), (20, 11), (22, 12), (25, 14)];
    for (n, after) in blacks {
        let (x, y, w, h) = rect(first + pitch * (after as f32 + 0.5) - kw / 2.0, 1065.0, kw, 157.0);
        v.push((14 + n, x, y, w, h, true));
    }
    v
}

pub fn hit(x: f32, y: f32) -> Option<Ctl> {
    let near = |cx: f32, cy: f32| (x - cx).powi(2) + (y - cy).powi(2) <= (KNOB_R + 6.0).powi(2);
    if let Some(i) = ENCS.iter().position(|e| near(e.1, e.2)) {
        return Some(Ctl::Enc(i));
    }
    if near(POT.0, POT.1) {
        return Some(Ctl::Pot);
    }
    let inside = |px: usize, py: usize, w: usize, h: usize| x >= px as f32 && x < (px + w) as f32 && y >= py as f32 && y < (py + h) as f32;
    if let Some(b) = buttons().into_iter().find(|b| inside(b.2, b.3, b.4, b.5)) {
        return Some(Ctl::Btn(b.1));
    }
    keys().into_iter().find(|k| inside(k.1, k.2, k.3, k.4)).map(|k| Ctl::Key(k.0))
}

/// A tray of the picture, in one colour.
fn tray(b: &mut [u32], x: f32, y: f32, w: f32, h: f32, r: f32, c: u32) {
    rrect(b, px(x), py(y), w * S, h * S, r * S, c, c);
}

/// The parts that never change: body, trays, bezel, labels.
pub fn base(theme: &Theme) -> Vec<u32> {
    canvas(W);
    let mut b = vec![ROOM; W * H];
    rrect(&mut b, 14.0, 14.0, (W - 28) as f32, (H - 28) as f32, 75.0 * S, theme.body_top, theme.body_bot);
    tray(&mut b, 546.0, 524.0, 412.0, 412.0, 50.0, 0x0c0c0e);
    tray(&mut b, 202.0, 893.0, 268.0, 82.0, 14.0, theme.tray);
    tray(&mut b, 1022.0, 736.0, 692.0, 239.0, 28.0, theme.tray);
    // the keys are of the keyboard's own mat on the FM-1: the mat in the tray's colour, each key ringed
    tray(&mut b, 163.0, 1040.0, 1607.0, 375.0, 55.0, theme.tray);
    text(&mut b, POT.0, POT.1 - KNOB_R - 30.0, "MASTER", 2, theme.silk);
    for (name, cx, cy) in ENCS {
        text(&mut b, cx, cy - KNOB_R - 30.0, name, 2, theme.silk);
    }
    let ring = mix(theme.tray, 0x000000, 0.28);
    for (_, _, x, y, w, h) in buttons() {
        rrect(&mut b, x as f32 - 2.0, y as f32 - 1.0, w as f32 + 4.0, h as f32 + 5.0, 10.0, ring, ring);
    }
    for (_, x, y, w, h, _) in keys() {
        rrect(&mut b, x as f32 - 3.0, y as f32 - 2.0, w as f32 + 6.0, h as f32 + 7.0, w as f32 / 2.0 + 3.0, ring, ring);
    }
    b
}

fn bright(f: f32) -> f32 {
    (f / 0.08).clamp(0.0, 1.0).sqrt()
}

pub fn draw(buf: &mut [u32], base: &[u32], st: &State, theme: &Theme) {
    canvas(W);
    buf.copy_from_slice(base);
    for y in 0..240 {
        let row = (LCD_Y + y) * W + LCD_X;
        for x in 0..240 {
            let p = st.lcd[y * 240 + x] as u32;
            buf[row + x] = ((p >> 11) * 255 / 31) << 16 | (((p >> 5) & 63) * 255 / 63) << 8 | ((p & 31) * 255 / 31);
        }
    }
    for (i, (_, cx, cy)) in ENCS.iter().enumerate() {
        let glow = (st.turning[i] as f32 / 10.0).min(1.0);
        knob(buf, *cx, *cy, KNOB_R, (st.enc_clicks[i] as f32 * 18.0).to_radians(), glow);
    }
    let pa = (-135.0 + 270.0 * st.pot as f32 / 1023.0).to_radians();
    knob(buf, POT.0, POT.1, KNOB_R, pa, (st.turning[7] as f32 / 10.0).min(1.0));
    for (name, id, x, y, w, h) in buttons() {
        let down = st.down[id as usize];
        let led = bright(st.leds[id as usize]);
        let tint = if id == 12 { GREEN } else { AMBER };
        let off = if down { 2.0 } else { 0.0 };
        let (top, bot) = (mix(theme.btn_top, tint, led * 0.85), mix(theme.btn_bot, tint, led * 0.7));
        rrect(buf, x as f32, y as f32 + off, w as f32, h as f32, 9.0, top, bot);
        let ink = if led > 0.5 { 0x2a1a03 } else { theme.btn_ink };
        text(buf, (x + w / 2) as f32, (y + h / 2) as f32 - 7.0 + off, name, 2, ink);
    }
    for (id, x, y, w, h, _) in keys() {
        let down = st.down[id as usize];
        let led = bright(st.leds[id as usize]);
        let off = if down { 3.0 } else { 0.0 };
        let heat = if down { 0.55 } else { led * 0.6 };
        rrect(buf, x as f32, y as f32 + off, w as f32, h as f32, w as f32 / 2.0, mix(theme.key_top, AMBER, heat), mix(theme.key_bot, AMBER, heat * 0.8));
        let line = mix(theme.key_line, 0xffe2b0, if down { 1.0 } else { led });
        rrect(buf, (x + w / 2) as f32 - 3.0, y as f32 + 26.0 + off, 6.0, h as f32 - 52.0, 3.0, line, line);
    }
}

/// The tags of what a controller profile binds, over each control (crate::labels', for this panel).
pub fn labels(buf: &mut [u32], profile: &Profile, learning: Option<Target>) {
    canvas(W);
    let col = |t: Target| if learning == Some(t) { 0xff6b6b } else { 0x8fd3ff };
    let tag = |t: Target| -> Option<String> {
        if learning == Some(t) {
            return Some("LEARN".into());
        }
        profile.tag_of(t).map(|s| s.to_ascii_uppercase().chars().filter(|c| c.is_ascii_alphanumeric() || "+-/.".contains(*c)).take(7).collect())
    };
    for (i, (_, cx, cy)) in ENCS.iter().enumerate() {
        let t = Target::Enc(crate::panel::ENCS[i].1);
        if let Some(s) = tag(t) {
            text(buf, *cx, cy + KNOB_R + 6.0, &s, 2, col(t));
        }
    }
    if let Some(s) = tag(Target::Master) {
        text(buf, POT.0, POT.1 + KNOB_R + 6.0, &s, 2, col(Target::Master));
    }
    for (_, id, x, y, w, _) in buttons() {
        let t = Target::Button(id);
        if let Some(s) = tag(t) {
            text(buf, (x + w / 2) as f32, y as f32 - 12.0, &s, 1, col(t));
        }
    }
    for (id, x, y, w, h, _) in keys() {
        let t = Target::Key(id - fm1_map::KEY0);
        if let Some(s) = tag(t) {
            text(buf, (x + w / 2) as f32, (y + h) as f32 - 14.0, &s, 1, col(t));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_control_is_on_the_panel_and_hit_at_its_centre() {
        let bs = buttons();
        assert_eq!(bs.len(), 14);
        for (_, id, x, y, w, h) in bs {
            assert!(x + w < W && y + h < H);
            assert_eq!(hit((x + w / 2) as f32, (y + h / 2) as f32), Some(Ctl::Btn(id)));
        }
        let ks = keys();
        assert_eq!(ks.len(), 27);
        for (id, x, y, w, h, _) in ks {
            assert!(x + w < W && y + h < H);
            assert_eq!(hit((x + w / 2) as f32, (y + h / 2) as f32), Some(Ctl::Key(id)));
        }
        for (i, (_, cx, cy)) in ENCS.iter().enumerate() {
            assert_eq!(hit(*cx, *cy), Some(Ctl::Enc(i)));
            assert_eq!(ENCS[i].0, crate::panel::ENCS[i].0);
        }
        assert_eq!(hit(POT.0, POT.1), Some(Ctl::Pot));
        assert_eq!(base(Theme::by_name("default")).len(), W * H);
    }
}
