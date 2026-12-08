//! TETHER: the firmware browser on the FM-1's own screen, worked from its panel.
//!
//! OCT- and HOME pressed together open it (neither press reaches the firmware: a press of one of the two waits
//! [`CHORD`] for the other before it goes on). While it is open the buttons and the encoders are the browser's, and
//! the keys still play the firmware that runs:
//!
//!   SELECT (or ALGORITHM, PRESETS)   the list, a firmware a detent
//!   OCT-, OCT+                       a page up, a page down
//!   KNOB 1                           the kind (where the list has kinds)
//!   PLAY                             fetch the firmware if it is not here, and load it
//!   EDIT                             find: the keys type a word (the page shows which key is which letter, the
//!                                    last key takes a letter back) and the list is the firmwares that have it,
//!                                    in their name, their maker's or what is said of them; EDIT again, the keys
//!                                    play again and the word stays
//!   HOME                             back to the firmware
//!
//!   REC                              the chosen firmware's screen (crate::catalog's picture of it, the LCD's own
//!                                    size) in place of the list, its name under it; REC again, the list. SELECT
//!                                    turns through the firmwares there too, a screen each
//!
//! The machine's thread gives it the panel's MIDI ([`Menu::feed`], [`Menu::tick`]) and takes the load it asks for
//! ([`Menu::take_load`]); the bridge's thread draws it in place of the firmware's screen ([`Menu::draw`]). The list
//! is crate::catalog's, the one the window's browser shows.

use crate::catalog::{self, Entry};
use crate::engine::Cmd;
use crate::savefile::SaveData;
use crate::tether::PANEL_CH;
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};

/// how long one of the chord's two presses waits for the other
const CHORD: Duration = Duration::from_millis(120);
const NOTE_BTN0: u8 = 96;
// the Terminal's buttons (note NOTE_BTN0 + these)
const B_HOME: u8 = 6;
const B_PLAY: u8 = 10;
const B_OCT_DOWN: u8 = 12;
const B_OCT_UP: u8 = 13;
const CC_ENC0: u8 = 20;
const E_KNOB1: u8 = 3;
const B_EDIT: u8 = 4;
const B_REC: u8 = 11;
/// the Terminal's keys: notes KEY0..KEY0 + 27 (F3..G5)
const KEY0: u8 = 53;
/// the longest word to find
const FIND_MAX: usize = 16;

/// What a key types while the page finds: the black keys, left to right, A to K; the white ones L to Z, and the last
/// one takes a letter back (none). The page draws the keys with their letters.
fn letter(key: u8) -> Option<char> {
    let black = |k: u8| matches!((KEY0 + k) % 12, 1 | 3 | 6 | 8 | 10);
    let before = (0..key).filter(|&k| black(k) == black(key)).count() as u8;
    match black(key) {
        true => Some((b'A' + before) as char),
        false if before < 15 => Some((b'L' + before) as char),
        false => None,
    }
}
const ROWS: usize = 8;

/// What the machine's thread does with a message of the panel's.
#[derive(Debug, PartialEq, Eq, Default)]
pub struct Fed {
    /// a press that waited, for the machine before anything else
    pub first: Option<[u8; 3]>,
    /// the message goes on to the machine
    pub pass: bool,
}

#[derive(Default)]
pub struct Menu(Mutex<Inner>);

#[derive(Default)]
struct Inner {
    open: bool,
    /// a press of OCT- or HOME that waits for the other
    held: Option<([u8; 3], Instant)>,
    /// the buttons whose release is the browser's (bit: the button)
    swallow: u16,
    /// the kind shown: 0 every kind, else kinds()[kind - 1]
    kind: usize,
    at: usize,
    msg: String,
    job: Option<mpsc::Receiver<Result<SaveData, String>>>,
    load: Option<SaveData>,
    reply: Option<mpsc::Receiver<Result<(), String>>>,
    /// the running firmware's name, to start the list at once the list is here (the first time it opens)
    seek: Option<String>,
    sought: bool,
    /// the clock (MHz) the firmware being loaded was seen to need
    needs: u32,
    /// the page shows the chosen firmware's screen, not the list
    peek: bool,
    /// the word the list's firmwares have
    find: String,
    /// the keys type the word
    typing: bool,
    /// the keys whose release is the browser's (bit: the key)
    typed: u32,
}

impl Inner {
    fn found(&self, list: &[Entry]) -> Vec<usize> {
        let kinds = catalog::kinds(list);
        let kind = self.kind.checked_sub(1).and_then(|k| kinds.get(k));
        (0..list.len()).filter(|&i| kind.is_none_or(|k| list[i].kind.contains(k)) && catalog::finds(&list[i], &self.find)).collect()
    }

    /// Start at the firmware that runs, once (the kind: every kind, so it is in the list shown).
    fn settle(&mut self, list: &[Entry]) {
        if list.is_empty() {
            return;
        }
        if let Some(i) = self.seek.take().and_then(|name| catalog::running(list, &name)) {
            self.kind = 0;
            self.at = i;
        }
    }

    fn button(&mut self, b: u8) {
        let list = catalog::state().lock().unwrap().list.clone();
        self.settle(&list);
        let n = self.found(&list).len();
        match b {
            B_HOME => {
                self.open = false;
                self.peek = false;
                self.typing = false;
            }
            B_EDIT => {
                self.typing = !self.typing;
                self.peek = false;
            }
            B_REC => {
                self.peek = !self.peek;
                self.typing = false;
            }
            B_OCT_DOWN => self.at = self.at.saturating_sub(ROWS),
            B_OCT_UP => self.at = (self.at + ROWS).min(n.saturating_sub(1)),
            B_PLAY if self.job.is_none() && self.load.is_none() && self.reply.is_none() => {
                let Some(e) = self.found(&list).get(self.at).map(|&i| list[i].clone()) else { return };
                self.msg = format!("{} {}...", if catalog::local(&e).is_some() { "Loading" } else { "Fetching" }, e.name);
                self.needs = e.min_mhz.unwrap_or(0);
                let (tx, rx) = mpsc::channel();
                self.job = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(catalog::fetch(&e).and_then(|p| crate::savefile::read(&p)));
                });
            }
            _ => {}
        }
    }

    fn encoder(&mut self, e: u8, clicks: i32) {
        let list = catalog::state().lock().unwrap().list.clone();
        self.settle(&list);
        if e == E_KNOB1 {
            let n = catalog::kinds(&list).len() as i32 + 1;
            self.kind = (self.kind as i32 + clicks.signum()).rem_euclid(n) as usize;
            self.at = 0;
        } else if e < E_KNOB1 {
            let n = self.found(&list).len() as i32;
            self.at = (self.at as i32 + clicks).clamp(0, (n - 1).max(0)) as usize;
        }
    }
}

impl Menu {
    pub fn is_open(&self) -> bool {
        self.0.lock().unwrap().open
    }

    /// Open it (an instance with no firmware that has the FM-1: the page to choose one from).
    pub fn show(&self) {
        let mut s = self.0.lock().unwrap();
        if !s.open {
            s.open = true;
            s.peek = false;
            s.typing = false;
            s.find.clear();
            catalog::open(false);
        }
    }

    /// A message from the host's MIDI. `owner`: this instance has the FM-1 (the chord opens the browser there only).
    pub fn feed(&self, bytes: &[u8], owner: bool, params: &crate::Fm1Params) -> Fed {
        let pass = Fed { first: None, pass: true };
        let [st, d1, d2] = *bytes else { return pass };
        if st & 0x0F != PANEL_CH {
            return pass;
        }
        let mut s = self.0.lock().unwrap();
        let button = (NOTE_BTN0..NOTE_BTN0 + 14).contains(&d1).then(|| d1 - NOTE_BTN0);
        match (st & 0xF0, button) {
            (0x90, Some(b)) if d2 > 0 => {
                if s.open {
                    s.swallow |= 1 << b;
                    s.button(b);
                    return Fed::default();
                }
                if !owner || (b != B_HOME && b != B_OCT_DOWN) {
                    return Fed { first: s.held.take().map(|h| h.0), pass: true };
                }
                match s.held.take() {
                    Some((h, t)) if h[1] != d1 && t.elapsed() < CHORD => {
                        s.swallow |= 1 << b | 1 << (h[1] - NOTE_BTN0);
                        s.open = true;
                        s.peek = false;
                        s.typing = false;
                        s.find.clear();
                        s.msg.clear();
                        if !std::mem::replace(&mut s.sought, true) {
                            s.seek = Some(params.firmware.lock().unwrap().name.clone());
                        }
                        catalog::open(false);
                        Fed::default()
                    }
                    h => {
                        s.held = Some(([st, d1, d2], Instant::now()));
                        Fed { first: h.map(|h| h.0), pass: false }
                    }
                }
            }
            (0x80 | 0x90, Some(b)) => {
                if s.swallow >> b & 1 != 0 {
                    s.swallow &= !(1 << b);
                    return Fed::default();
                }
                Fed { first: s.held.take().map(|h| h.0), pass: true }
            }
            (0xB0, _) if (CC_ENC0..CC_ENC0 + 7).contains(&d1) => {
                if s.open {
                    s.encoder(d1 - CC_ENC0, if d2 < 64 { d2 as i32 } else { d2 as i32 - 128 });
                    return Fed::default();
                }
                Fed { first: s.held.take().map(|h| h.0), pass: true }
            }
            // the keys while the page finds: letters
            (0x90, None) if d2 > 0 && s.open && s.typing && (KEY0..KEY0 + 27).contains(&d1) => {
                s.typed |= 1 << (d1 - KEY0);
                match letter(d1 - KEY0) {
                    Some(c) if s.find.len() < FIND_MAX => s.find.push(c),
                    Some(_) => {}
                    None => {
                        s.find.pop();
                    }
                }
                s.at = 0;
                Fed::default()
            }
            (0x80 | 0x90, None) if (KEY0..KEY0 + 27).contains(&d1) && s.typed >> (d1 - KEY0) & 1 != 0 => {
                s.typed &= !(1 << (d1 - KEY0));
                Fed::default()
            }
            // the keys: in the order they were played with a press that waits. The heartbeat and MASTER: not the panel's
            (0x80 | 0x90, None) => Fed { first: s.held.take().map(|h| h.0), pass: true },
            _ => pass,
        }
    }

    /// A press that waited long enough for the other: the firmware's after all.
    pub fn tick(&self) -> Option<[u8; 3]> {
        let mut s = self.0.lock().unwrap();
        if s.held.as_ref().is_some_and(|h| h.1.elapsed() >= CHORD) {
            return s.held.take().map(|h| h.0);
        }
        None
    }

    /// The load the browser asks the machine for, once its package is here, as the window's would.
    pub fn take_load(&self, params: &crate::Fm1Params) -> Option<Cmd> {
        let mut s = self.0.lock().unwrap();
        if let Some(r) = s.job.as_ref().and_then(|j| j.try_recv().ok()) {
            s.job = None;
            match r {
                Ok(data) => s.load = Some(data),
                Err(e) => s.msg = e,
            }
        }
        if let Some(r) = s.reply.as_ref().and_then(|j| j.try_recv().ok()) {
            s.reply = None;
            match r {
                Ok(()) => {
                    s.open = false;
                    // (the window raises the CPU clock to what the firmware was seen to need)
                    params.want_mhz.store(s.needs, std::sync::atomic::Ordering::Relaxed);
                }
                Err(e) => s.msg = e,
            }
        }
        let data = s.load.take()?;
        let (tx, rx) = mpsc::channel();
        s.reply = Some(rx);
        Some(Cmd::Load { firmware: data.firmware, sectors: data.sectors, reply: tx })
    }

    /// The browser's page as the FM-1's screen (240 x 240, RGB565) and its lights; none while it is closed.
    pub fn draw(&self, fb: &mut [u16]) -> Option<[f32; 41]> {
        let (list, status, busy) = {
            let c = catalog::state().lock().unwrap();
            (c.list.clone(), c.status.clone(), c.busy)
        };
        let (kind_at, at, msg, peek, find, typing) = {
            let mut s = self.0.lock().unwrap();
            if !s.open {
                return None;
            }
            s.settle(&list);
            (s.kind, s.at, s.msg.clone(), s.peek, s.find.clone(), s.typing)
        };
        const INK: u16 = 0xFFFF;
        const DIM: u16 = 0x8C71;
        const BAR: u16 = 0x0339;
        const WARM: u16 = 0xFD20;
        fb.fill(0);
        let kinds = catalog::kinds(&list);
        let kind = kind_at.checked_sub(1).and_then(|k| kinds.get(k));
        let found: Vec<&Entry> = list.iter().filter(|e| kind.is_none_or(|k| e.kind.contains(k)) && catalog::finds(e, &find)).collect();
        let at = at.min(found.len().saturating_sub(1));
        // the lights: the buttons that do something here (the panel's ids: OCT- 0, OCT+ 1, HOME 8, PLAY 12, REC 13)
        let mut leds = [0.0; 41];
        for id in [0, 1, 6, 8, 12, 13] {
            leds[id] = tether_host::LED_FULL;
        }
        if typing {
            // (the keys type: lit at the middle level, the one that takes a letter back fully)
            leds[14..41].fill(tether_host::LED_FULL * 0.12);
            leds[40] = tether_host::LED_FULL;
        }
        // REC: the chosen firmware's screen (asked of the page only now), while nothing is being said
        if let (true, true, Some(e)) = (peek, msg.is_empty(), found.get(at)) {
            match catalog::shot(&e.id) {
                catalog::Shot::Here(px) => {
                    for (o, p) in fb.iter_mut().zip(px.chunks_exact(4)) {
                        *o = (p[0] as u16 >> 3) << 11 | (p[1] as u16 >> 2) << 5 | p[2] as u16 >> 3;
                    }
                }
                shot => {
                    let said = if matches!(shot, catalog::Shot::Wait) { "Reading its screen..." } else { "No picture of its screen" };
                    text(fb, 120 - 3 * said.len() as i32, 110, said, 1, DIM);
                }
            }
            rect(fb, 0, 226, 240, 14, 0);
            text(fb, 4, 230, &e.name.chars().take(20).collect::<String>(), 1, INK);
            text(fb, 236 - 6 * 18, 230, "PLAY load REC list", 1, DIM);
            return Some(leds);
        }
        text(fb, 4, 4, "Firmwares", 2, INK);
        let count = if found.is_empty() { String::new() } else { format!("{}/{}", at + 1, found.len()) };
        text(fb, 236 - 6 * count.len() as i32, 8, &count, 1, DIM);
        if !kinds.is_empty() {
            text(fb, 4, 24, &format!("< {} >", kind.map_or("every kind", |k| k.as_str())), 1, WARM);
        }
        if typing || !find.is_empty() {
            let word = format!("Find: {find}{}", if typing { "_" } else { "" });
            text(fb, 236 - 6 * word.len() as i32, 24, &word, 1, INK);
        }
        rect(fb, 0, 36, 240, 1, DIM);
        if found.is_empty() {
            let why = if busy || list.is_empty() && status.is_empty() { "Reading the list..." } else if list.is_empty() { "No list: no network?" } else if !find.is_empty() { "None has this word" } else { "None of this kind" };
            text(fb, 4, 70, why, 1, DIM);
        }
        // (while the keys type, the keys' letters take the place of the list's last rows)
        let rows = if typing { 4 } else { ROWS };
        let top = at.saturating_sub(rows / 2).min(found.len().saturating_sub(rows));
        for (row, e) in found.iter().enumerate().skip(top).take(rows) {
            let y = 42 + (row - top) as i32 * 18;
            if row == at {
                rect(fb, 0, y - 2, 240, 18, BAR);
            }
            // a dot before the name, as in the window: full, its package is here; a ring, to fetch
            let ink = if row == at { INK } else { DIM };
            let here = catalog::local(e).is_some();
            for (dy, dx) in (-4i32..=4).flat_map(|dy| (-4i32..=4).map(move |dx| (dy, dx))) {
                let d = dx * dx + dy * dy;
                if d <= 17 && (here || d >= 9) {
                    rect(fb, 9 + dx, y + 7 + dy, 1, 1, ink);
                }
            }
            text(fb, 20, y, &e.name.chars().take(18).collect::<String>(), 2, ink);
        }
        if typing {
            // the keys as they are on the FM-1, each with what it types
            rect(fb, 0, 116, 240, 1, DIM);
            let mut white = 0;
            for key in 0..27u8 {
                let is_black = matches!((KEY0 + key) % 12, 1 | 3 | 6 | 8 | 10);
                // (a black key sits after the white keys before it, between two of them)
                let (x, y) = if is_black { (white * 15 - 7, 122) } else { (white * 15, 154) };
                rect(fb, x + 1, y, 13, 28, if is_black { BAR } else { 0x2945 });
                match letter(key) {
                    Some(c) => text(fb, x + 5, y + 11, &c.to_string(), 1, INK),
                    None => text(fb, x + 5, y + 11, "<", 1, WARM),
                }
                if !is_black { white += 1 }
            }
        }
        rect(fb, 0, 188, 240, 1, DIM);
        if let Some(e) = found.get(at) {
            text(fb, 4, 194, &format!("{} by {}", e.version, e.author).chars().take(39).collect::<String>(), 1, INK);
        }
        if msg.is_empty() && typing {
            text(fb, 4, 210, "Keys: letters   last key: back one", 1, DIM);
            text(fb, 4, 224, "EDIT: done   PLAY: load", 1, DIM);
        } else if msg.is_empty() {
            text(fb, 4, 210, "SELECT: list  KNOB 1: kind  EDIT: find", 1, DIM);
            text(fb, 4, 224, "PLAY: load  REC: screen  HOME: back", 1, DIM);
        } else {
            for (i, line) in msg.chars().take(78).collect::<Vec<_>>().chunks(39).enumerate() {
                text(fb, 4, 210 + 14 * i as i32, &line.iter().collect::<String>(), 1, WARM);
            }
        }
        Some(leds)
    }
}

fn rect(fb: &mut [u16], x: i32, y: i32, w: i32, h: i32, c: u16) {
    for py in y.max(0)..(y + h).min(240) {
        for px in x.max(0)..(x + w).min(240) {
            fb[py as usize * 240 + px as usize] = c;
        }
    }
}

/// A letter the panel's font has for one it does not: accents off, the typographic signs as the plain ones.
fn plain(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => 'a', 'ç' => 'c', 'è' | 'é' | 'ê' | 'ë' => 'e', 'ì' | 'í' | 'î' | 'ï' => 'i',
        'ñ' => 'n', 'ò' | 'ó' | 'ô' | 'ö' | 'õ' | 'ø' => 'o', 'ù' | 'ú' | 'û' | 'ü' => 'u', 'ý' | 'ÿ' => 'y',
        'À' | 'Á' | 'Â' | 'Ä' | 'Å' => 'A', 'Ç' => 'C', 'È' | 'É' | 'Ê' | 'Ë' => 'E', 'Ì' | 'Í' | 'Î' | 'Ï' => 'I',
        'Ñ' => 'N', 'Ò' | 'Ó' | 'Ô' | 'Ö' | 'Ø' => 'O', 'Ù' | 'Ú' | 'Û' | 'Ü' => 'U',
        '–' | '—' | '−' => '-', '’' | '‘' => '\'', '…' => '.',
        c => c,
    }
}

/// Text from (x, y), the panel's 5x7 letters, `scale` pixels a dot.
fn text(fb: &mut [u16], x: i32, y: i32, s: &str, scale: i32, c: u16) {
    for (i, ch) in s.chars().enumerate() {
        for (gx, col) in crate::panel::glyph(plain(ch)).iter().enumerate() {
            for gy in 0..7 {
                if col >> gy & 1 != 0 {
                    rect(fb, x + (i as i32 * 6 + gx as i32) * scale, y + gy * scale, scale, scale, c);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: u8 = 0x90 | PANEL_CH;
    const OFF: u8 = 0x80 | PANEL_CH;
    const HOME: u8 = NOTE_BTN0 + B_HOME;
    const DOWN: u8 = NOTE_BTN0 + B_OCT_DOWN;
    const PASS: Fed = Fed { first: None, pass: true };
    const EATEN: Fed = Fed { first: None, pass: false };

    #[test]
    fn the_chord_opens_it_and_the_firmware_sees_neither_press() {
        let (m, p) = (Menu::default(), crate::Fm1Params::default());
        assert_eq!(m.feed(&[ON, DOWN, 127], true, &p), EATEN);
        assert_eq!(m.feed(&[ON, HOME, 127], true, &p), EATEN);
        assert!(m.is_open() && m.tick().is_none());
        assert_eq!(m.feed(&[OFF, DOWN, 0], true, &p), EATEN);
        assert_eq!(m.feed(&[OFF, HOME, 0], true, &p), EATEN);
        // open: the encoders and the buttons are its own, the keys the firmware's
        assert_eq!(m.feed(&[0xB0 | PANEL_CH, CC_ENC0, 1], true, &p), EATEN);
        assert_eq!(m.feed(&[ON, 60, 100], true, &p), PASS);
        assert_eq!(m.feed(&[ON, HOME, 127], true, &p), EATEN);
        assert!(!m.is_open());
        assert_eq!(m.feed(&[OFF, HOME, 0], true, &p), EATEN);
        assert_eq!(m.feed(&[0xB0 | PANEL_CH, CC_ENC0, 1], true, &p), PASS);
    }

    #[test]
    fn one_of_the_two_alone_reaches_the_firmware_late_and_in_order() {
        let (m, p) = (Menu::default(), crate::Fm1Params::default());
        // a short tap: the press with its release
        assert_eq!(m.feed(&[ON, HOME, 127], true, &p), EATEN);
        assert_eq!(m.feed(&[OFF, HOME, 0], true, &p), Fed { first: Some([ON, HOME, 127]), pass: true });
        // held: the press once the other did not come
        assert_eq!(m.feed(&[ON, DOWN, 127], true, &p), EATEN);
        assert!(m.tick().is_none());
        std::thread::sleep(CHORD + Duration::from_millis(10));
        assert_eq!(m.tick(), Some([ON, DOWN, 127]));
        assert_eq!(m.feed(&[OFF, DOWN, 0], true, &p), PASS);
        // a key played while it waits comes after it
        assert_eq!(m.feed(&[ON, DOWN, 127], true, &p), EATEN);
        assert_eq!(m.feed(&[ON, 60, 100], true, &p), Fed { first: Some([ON, DOWN, 127]), pass: true });
        // too late for a chord: two presses
        assert_eq!(m.feed(&[ON, DOWN, 127], true, &p), EATEN);
        std::thread::sleep(CHORD + Duration::from_millis(10));
        assert_eq!(m.feed(&[ON, HOME, 127], true, &p), Fed { first: Some([ON, DOWN, 127]), pass: false });
        assert!(!m.is_open());
    }

    #[test]
    fn an_instance_without_the_fm1_and_other_channels_are_left_alone() {
        let (m, p) = (Menu::default(), crate::Fm1Params::default());
        assert_eq!(m.feed(&[ON, DOWN, 127], false, &p), PASS);
        assert_eq!(m.feed(&[ON, HOME, 127], false, &p), PASS);
        assert_eq!(m.feed(&[0x90, DOWN, 127], true, &p), PASS);
        assert_eq!(m.feed(&[0xB0 | PANEL_CH, 28, 5], true, &p), PASS);
        assert!(!m.is_open());
    }

    #[test]
    fn the_page_is_drawn_only_while_open() {
        let m = Menu::default();
        let mut fb = vec![0u16; 240 * 240];
        assert!(m.draw(&mut fb).is_none());
        m.0.lock().unwrap().open = true;
        let leds = m.draw(&mut fb).unwrap();
        assert!(fb.iter().any(|&p| p != 0) && leds[8] > 0.0 && leds[2] == 0.0);
    }
}

#[cfg(test)]
mod find {
    #[test]
    fn letters() {
        let all: String = (0..27).filter_map(super::letter).collect();
        let mut sorted: Vec<char> = all.chars().collect();
        sorted.sort();
        assert_eq!(sorted.iter().collect::<String>(), "ABCDEFGHIJKLMNOPQRSTUVWXYZ");
        assert_eq!(super::letter(26), None);
        assert_eq!(super::letter(1), Some('A')); // F#3, the first black key
        assert_eq!(super::letter(0), Some('L')); // F3, the first white key
    }
}
