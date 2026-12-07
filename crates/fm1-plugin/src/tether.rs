//! TETHER: the FM-1 as the terminal of the instance that has the focus.
//!
//! The FM-1 runs the TETHER Terminal firmware (fm1-tether): its panel comes through the host as
//! notes and controllers on MIDI channel 16, to the track the host routes a controller to, and a
//! controller profile maps them. One thread for the process (the bridge) opens the FM-1 itself:
//! its USB serial port where the host's process may (no host sees or records it), else its MIDI
//! port. It sends the Terminal the screen of the instance with the focus, as what changed, and its
//! lights (tether-host has the protocol). No instance with the focus: the Terminal's own page.
//!
//! The focus. The bridge asks the Terminal for a heartbeat: two controllers on the panel's channel
//! that carry a number the bridge just drew. They come back through the host, to the track it
//! routes the panel to, and the instance that gets the bridge's number has the focus (`claim`). A
//! host records what the FM-1 sends with the track and plays it back: a heartbeat played back
//! carries an old number and gives no focus, and neither do the panel's notes. While the host
//! plays (or records: Logic does not tell an AU which) the bridge asks for a heartbeat only when
//! the panel is touched, a second apart at most, so a take holds few of them, and the focus stays
//! where it is meanwhile. Stopped, it asks four times a second: a track selected takes the focus
//! with nothing touched, and a track without an instance gives the FM-1 back its own page.
use crate::engine::Shared;
use std::io::{Read, Write};
use std::sync::atomic::AtomicI32;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, Once, Weak};
use std::time::{Duration, Instant};
use tether_host::*;

/// The panel's MIDI channel (16), as a status byte's low bits.
pub const PANEL_CH: u8 = 15;
/// The Terminal's MASTER pot, a controller on the panel's channel.
const CC_MASTER: u8 = 27;
/// The heartbeat: its number's high 7 bits, then its low 7.
const CC_HEART_HI: u8 = 28;
const CC_HEART_LO: u8 = 29;
/// The focus is lost this long after the last message on the panel's channel.
const FOCUS_HOLD: Duration = Duration::from_millis(1500);

static OWNER: Mutex<Option<(Weak<Shared>, Instant)>> = Mutex::new(None);
static START: Once = Once::new();
/// The host's transport runs (as an instance's audio thread last saw it).
static PLAYING: AtomicBool = AtomicBool::new(false);
/// When the panel was last touched (a message of its own from the FM-1's MIDI port), and the
/// bridge's clock, in milliseconds.
static TOUCHED_MS: AtomicU64 = AtomicU64::new(0);
static CLOCK: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
/// The numbers of the last two heartbeats asked for, 14 bits each (0: none).
static NONCE: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

fn now_ms() -> u64 {
    CLOCK.get_or_init(Instant::now).elapsed().as_millis() as u64 + 10_000
}

/// The FM-1's MASTER pot for one instance. A pot has a position, and every instance its own level:
/// the pot moves an instance's level only once it has caught it (come to it, or crossed it), so a
/// track selected keeps its level and nothing jumps. The focus on another instance: to catch again.
pub struct Pot {
    /// the pot's last position since this instance has the focus, 0..127 (-1: none yet)
    pub seen: AtomicI32,
    pub caught: AtomicBool,
    /// the instance's level now, 0..127 (the machine's thread keeps it)
    pub level: AtomicI32,
    /// the level the window last gave the MASTER parameter for the pot (-1: none): a parameter that
    /// comes to it is the pot's doing, not the host's
    pub pushed: AtomicI32,
    /// a heartbeat's first controller, until its second comes (-1: none)
    pub heart: AtomicI32,
}

impl Default for Pot {
    fn default() -> Pot {
        Pot { seen: AtomicI32::new(-1), caught: AtomicBool::new(false), level: AtomicI32::new(0), pushed: AtomicI32::new(-1), heart: AtomicI32::new(-1) }
    }
}

impl Pot {
    /// The pot at `v`: the level it sets, once caught.
    fn at(&self, v: i32) -> Option<i32> {
        let prev = self.seen.swap(v, Ordering::Relaxed);
        if !self.caught.load(Ordering::Relaxed) {
            let l = self.level.load(Ordering::Relaxed);
            if (v - l).abs() <= 1 || (prev >= 0 && (prev - l) * (v - l) <= 0) {
                self.caught.store(true, Ordering::Relaxed);
            }
        }
        self.caught.load(Ordering::Relaxed).then_some(v)
    }

    fn released(&self) {
        self.seen.store(-1, Ordering::Relaxed);
        self.caught.store(false, Ordering::Relaxed);
    }
}

/// The bridge, once for the process.
pub fn start() {
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("fm1-tether".into()).spawn(bridge);
    });
}

/// The host's transport, from an instance's audio thread.
pub fn playing(on: bool) {
    if PLAYING.load(Ordering::Relaxed) != on {
        PLAYING.store(on, Ordering::Relaxed);
    }
}

/// A message from the host for this instance. A heartbeat with the bridge's number: the instance
/// has the focus. MASTER: the pot, for the instance that has the focus.
pub fn claim(shared: &Arc<Shared>, params: &crate::Fm1Params, bytes: &[u8]) {
    let [st, cc, v] = *bytes else { return };
    if st != 0xb0 | PANEL_CH {
        return;
    }
    match cc {
        CC_HEART_HI => shared.tether.heart.store(v as i32, Ordering::Relaxed),
        CC_HEART_LO => {
            let n = (shared.tether.heart.swap(-1, Ordering::Relaxed) as u32) << 7 | v as u32;
            if n != 0 && NONCE.iter().any(|x| x.load(Ordering::Relaxed) == n) {
                *OWNER.lock().unwrap() = Some((Arc::downgrade(shared), Instant::now()));
            }
        }
        CC_MASTER => {
            let mine = OWNER.lock().unwrap().as_ref().is_some_and(|(w, _)| std::ptr::eq(w.as_ptr(), Arc::as_ptr(shared)));
            if mine {
                if let Some(v) = shared.tether.at(v as i32) {
                    params.tether_master.store(v, Ordering::Relaxed);
                }
            }
        }
        _ => {}
    }
}

/// Whether this instance has the FM-1 now.
pub fn has(shared: &Arc<Shared>) -> bool {
    owner().is_some_and(|o| Arc::ptr_eq(&o, shared))
}

fn owner() -> Option<Arc<Shared>> {
    let o = OWNER.lock().unwrap();
    let (w, at) = o.as_ref()?;
    if at.elapsed() > FOCUS_HOLD && !PLAYING.load(Ordering::Relaxed) {
        return None;
    }
    w.upgrade().filter(|s| !s.quit.load(Ordering::Relaxed))
}

struct MidiPort {
    out: midir::MidiOutputConnection,
    _inp: midir::MidiInputConnection<()>,
    acks: mpsc::Receiver<()>,
    seq: u8,
}

impl MidiPort {
    /// The FM-1's port, by its name (macOS may still show a name an earlier firmware gave it).
    fn open() -> Option<MidiPort> {
        let is_fm1 = |n: &str| n.contains("TETHER") || n.contains("FM-1");
        let out = midir::MidiOutput::new("fm1-emu tether").ok()?;
        let mut inp = midir::MidiInput::new("fm1-emu tether").ok()?;
        inp.ignore(midir::Ignore::None);
        let op = out.ports().into_iter().find(|p| out.port_name(p).is_ok_and(|n| is_fm1(&n)))?;
        let ip = inp.ports().into_iter().find(|p| inp.port_name(p).is_ok_and(|n| is_fm1(&n)))?;
        let (tx, acks) = mpsc::channel();
        let _inp = inp
            .connect(&ip, "tether-in", move |_, msg, _| {
                // the Terminal's answer, one Active Sensing byte; or the panel touched (a message
                // of its channel that is not a heartbeat's)
                match *msg {
                    [0xFE, ..] => {
                        let _ = tx.send(());
                    }
                    [st, d1, ..] if (0x80..0xf0).contains(&st) && st & 15 == PANEL_CH
                        && !(st & 0xf0 == 0xb0 && (d1 == CC_HEART_HI || d1 == CC_HEART_LO)) =>
                    {
                        TOUCHED_MS.store(now_ms(), Ordering::Relaxed);
                    }
                    _ => {}
                }
            }, ())
            .ok()?;
        let out = out.connect(&op, "tether-out").ok()?;
        Some(MidiPort { out, _inp, acks, seq: 0 })
    }

    /// One frame and the Terminal's answer; false: it does not answer (unplugged, another firmware).
    fn send(&mut self, cmd: u8, body: &[u8]) -> bool {
        self.seq = (self.seq + 1) & 0x7f;
        let f = frame(cmd, self.seq, body);
        for _ in 0..2 {
            while self.acks.try_recv().is_ok() {} // (an answer that came late)
            if self.out.send(&f).is_err() {
                return false;
            }
            if self.acks.recv_timeout(Duration::from_millis(300)).is_ok() {
                return true;
            }
        }
        false
    }
}

/// The Terminal's USB serial port.
struct SerialPort(Box<dyn serialport::SerialPort>);

impl SerialPort {
    /// The serial port of the USB device that names itself TETHER, once the Terminal answers there.
    fn open(say: &mut impl FnMut(String)) -> Option<SerialPort> {
        let ports = match serialport::available_ports() {
            Ok(p) => p,
            Err(e) => {
                say(format!("serial: the ports cannot be listed: {e}"));
                return None;
            }
        };
        for info in ports {
            let serialport::SerialPortType::UsbPort(usb) = &info.port_type else { continue };
            let named = |s: &Option<String>| s.as_ref().is_some_and(|s: &String| s.contains("TETHER"));
            if !info.port_name.contains("/cu.") || !(named(&usb.product) || named(&usb.manufacturer)) {
                continue;
            }
            let mut port = match serialport::new(&info.port_name, 115_200).timeout(Duration::from_millis(300)).open() {
                Ok(p) => p,
                Err(e) => {
                    say(format!("serial: {} cannot be opened: {e}", info.port_name));
                    continue;
                }
            };
            let _ = port.write_data_terminal_ready(true);
            let _ = port.clear(serialport::ClearBuffer::All);
            if port.write_all(&serial_frame(CMD_HELLO, &[])).is_err() {
                say(format!("serial: {} takes nothing", info.port_name));
                continue;
            }
            let (mut got, mut buf) = (Vec::<u8>::new(), [0u8; 16]);
            while got.len() < 8 {
                match port.read(&mut buf) {
                    Ok(n) if n > 0 => got.extend(&buf[..n]),
                    _ => break,
                }
            }
            if got.len() >= 8 && got[..6] == SERIAL_HELLO_ANSWER {
                say(format!("serial: the Terminal (version {}) on {}", got[6], info.port_name));
                return Some(SerialPort(port));
            }
            say(format!("serial: no Terminal answers on {} ({got:02x?})", info.port_name));
        }
        None
    }
}

/// The way to the Terminal.
enum Port {
    Serial(SerialPort),
    Midi(MidiPort),
}

impl Port {
    fn open(say: &mut impl FnMut(String)) -> Option<Port> {
        if let Some(s) = SerialPort::open(say) {
            return Some(Port::Serial(s));
        }
        let m = MidiPort::open()?;
        say("midi: the FM-1's MIDI port (its answers go to the host too, which records them)".into());
        Some(Port::Midi(m))
    }

    /// One frame; false: the Terminal is gone (unplugged, another firmware).
    fn send(&mut self, cmd: u8, body: &[u8]) -> bool {
        match self {
            Port::Serial(s) => s.0.write_all(&serial_frame(cmd, body)).is_ok(),
            Port::Midi(m) => m.send(cmd, body),
        }
    }
}

/// The emulator's LEDs (by matrix key id: OCT-, OCT+, FX .. REC, then the 27 keys) as the
/// Terminal's lights frame (fm1-base's buttons: FX .. REC, OCT-, OCT+, then PLAY's green LED), at
/// its four levels.
fn lights(leds: &[f32; 41], play_green: f32) -> Vec<u8> {
    let (mut b, mut k) = ([0.0f32; 15], [0.0f32; 27]);
    b[14] = play_green;
    for (i, &l) in leds.iter().enumerate() {
        match i {
            0 | 1 => b[12 + i] = l,
            2..=13 => b[i - 2] = l,
            _ => k[i - 14] = l,
        }
    }
    levels_body(&b, &k)
}

fn bridge() {
    // what the bridge found, for whoever wonders why the FM-1 stays on its own page
    let mut log = std::fs::File::create(std::env::temp_dir().join("fm1-tether.log")).ok();
    let mut said = String::new();
    let mut lines = 0;
    let mut say = move |s: String| {
        if s != said && lines < 4000 {
            lines += 1;
            if let Some(f) = log.as_mut() {
                let _ = writeln!(f, "{:8} {s}", now_ms() - 10_000);
            }
            said = s;
        }
    };
    let mut seed = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos()) | 1) as u32;
    let mut asked_ms = 0u64;
    let mut port: Option<Port> = None;
    // (the first look two seconds from now: a host that sets MIDI up as it starts, as the standalone
    // app does, has made its own CoreMIDI client by then; two first clients at once and one fails)
    let mut tried = Instant::now();
    // what the FM-1 shows of an instance (none: its own page, or not known), its lights
    let mut shown: Option<()> = None;
    let mut shown_px = vec![0u16; W * H];
    let mut lit: Option<Vec<u8>> = None;
    let mut remote = false;
    // the instance the Terminal was last told has the focus (its address: only compared)
    let mut focus = 0usize;
    let (mut last, mut pinged) = (Instant::now(), Instant::now());
    let mut lcd = vec![0u16; W * H];
    loop {
        if port.is_none() {
            if tried.elapsed() < Duration::from_secs(2) {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            tried = Instant::now();
            port = Port::open(&mut say);
            (remote, shown, lit, focus) = (false, None, None, 0);
            if port.is_none() {
                continue;
            }
        }
        let p = port.as_mut().unwrap();
        let mut ok = true;
        // the heartbeat: the Terminal sends one through the host, to the track it routes the panel to
        // (over the serial port the bridge does not hear the panel: as if stopped)
        let due = if PLAYING.load(Ordering::Relaxed) && matches!(p, Port::Midi(_)) {
            TOUCHED_MS.load(Ordering::Relaxed) > asked_ms && pinged.elapsed() >= Duration::from_millis(1000)
        } else {
            pinged.elapsed() >= Duration::from_millis(250)
        };
        if due {
            pinged = Instant::now();
            asked_ms = now_ms();
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let n = (seed >> 9) & 0x3fff | 1;
            NONCE[1].store(NONCE[0].swap(n, Ordering::Relaxed), Ordering::Relaxed);
            ok = p.send(CMD_PING, &[(n >> 7) as u8, (n & 127) as u8]);
        }
        match owner() {
            None => {
                if ok && remote {
                    ok = p.send(CMD_FOCUS, &[FOCUS_NONE]);
                    (remote, shown, lit, focus) = (false, None, None, 0);
                }
                if ok {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            Some(sh) => {
                // (the firmware browser's page while it is open, the firmware's screen else)
                let leds = match sh.menu.draw(&mut lcd) {
                    Some(l) => lights(&l, 0.0),
                    None => {
                        let v = sh.view.lock().unwrap();
                        lcd.copy_from_slice(&v.lcd);
                        lights(&v.leds, v.play_green)
                    }
                };
                let who = Arc::as_ptr(&sh) as usize;
                if who != focus {
                    sh.tether.released(); // (before the Terminal sends its pot again, at the focus frame)
                }
                drop(sh);
                if ok && (who != focus || !remote || last.elapsed() > Duration::from_millis(1500)) {
                    // (the same instance still: what keeps the Terminal from going back to its page)
                    ok = p.send(CMD_FOCUS, &[if who != focus { FOCUS_NEW } else { FOCUS_SAME }]);
                    (remote, focus, last) = (true, who, Instant::now());
                }
                let rects = if shown.is_some() { changed_rects(&shown_px, &lcd, 4) } else { vec![(0, 0, W, H)] };
                'send: for (x, y, w, h) in rects {
                    for b in rect_bodies(&lcd, x, y, w, h) {
                        ok = ok && p.send(CMD_RECT, &b);
                        last = Instant::now();
                        if !ok {
                            break 'send;
                        }
                    }
                }
                if ok {
                    shown_px.copy_from_slice(&lcd);
                    shown = Some(());
                    if lit.as_ref() != Some(&leds) {
                        ok = p.send(CMD_LIGHTS, &leds);
                        lit = Some(leds);
                    }
                }
                if ok {
                    std::thread::sleep(Duration::from_millis(16));
                }
            }
        }
        if !ok {
            say("the Terminal does not answer: the port is let go".into());
            port = None; // the FM-1 left, or runs another firmware: look for it again in a while
            tried = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_pot_moves_a_level_once_it_has_caught_it() {
        let p = super::Pot::default();
        p.level.store(100, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(p.at(40), None, "the pot's position as the focus comes: the level stays");
        assert_eq!(p.at(60), None);
        assert_eq!(p.at(101), Some(101), "it came to the level");
        assert_eq!(p.at(30), Some(30), "and moves it from there");
        p.released();
        p.level.store(64, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(p.at(30), None);
        assert_eq!(p.at(90), Some(90), "turned fast across the level: caught");
    }

    #[test]
    fn the_lights_are_in_the_terminals_order() {
        let mut l = [0.0f32; 41];
        l[0] = 0.09; // OCT-
        l[2] = 0.09; // FX
        l[13] = 0.09; // REC
        l[14] = 0.05; // the first key
        l[40] = 0.011; // the last key, at the middle level
        let f = super::lights(&l, 0.09);
        assert_eq!(f[..6], [0x01, 0x58, 1, 0, 0, 0]);
        assert_eq!(f[6..12], [0, 0, 0, 0, 0, 4]);
    }
}
