//! The plugin's window: the front panel (the native window's and the page's drawing code) with the
//! machine's screen and LEDs, played with the mouse as on the page (keys and buttons held while
//! pressed, a drag across the keys a glissando, knobs dragged up / down or scrolled, MASTER a pot
//! that is the host's "Master" parameter), and a bar to load a firmware package.

use crate::engine::Cmd;
use crate::{map, panel, panel_real, panel_smk, Clock, Fm1Params, Lead, Link};
use fm1_map::{KeysMode, Profile, Target};
use fm1_soc::Board;
use nih_plug::prelude::*;
use nih_plug_egui::{create_egui_editor, egui, widgets};
use std::sync::Arc;

/// A pointer's grab: what it hit (fm1-web's panel_hit codes), where it was, what it holds.
struct Grab {
    ctl: i32,
    last_y: f32,
    acc: f32,
    held: i32,
}

struct Ui {
    board: Board,
    base: Vec<u32>,
    buf: Vec<u32>,
    rgba: Vec<u8>,
    tex: Option<egui::TextureHandle>,
    down: [bool; 64],
    enc_clicks: [i32; 8],
    turning: [u32; 9],
    /// SMK-37: its analog inputs as set (fm1_soc::smk's ANALOG_* indices)
    analog: [u16; 23],
    grab: Option<Grab>,
    wheel_acc: f32,
    msg: String,
    msg_until: Option<std::time::Instant>,
    /// the file dialog's answer, while it is open
    picking: Option<(FileAction, Answer)>,
    job: Option<Job>,
    /// the controller profiles to choose from (built-ins and the user's)
    profiles: Vec<Profile>,
    /// a click on the panel learns that control instead of pressing it
    learn_mode: bool,
    labels: bool,
    /// the profile as the machine's thread last published it, and its revision
    map_rev: u64,
    map_profile: Option<Profile>,
    map_labels: u32,
    /// the firmware browser: open, what is searched, the firmware chosen (its id)
    browse: bool,
    find: String,
    chosen: Option<String>,
    kind: Option<String>,
    /// the list's row to bring into view (the firmware that runs, when the browser opens)
    show_row: Option<usize>,
    /// the panel's colours the base picture was drawn in (a panel theme's name)
    theme: String,
    /// the browser's card: the picture of the chosen firmware's screen (its id)
    shot: Option<(String, egui::TextureHandle)>,
    /// the base picture is crate::panel_real's (the FM-1's own proportions)
    real: bool,
}

impl Default for Ui {
    fn default() -> Self {
        let mut analog = [0; 23];
        analog[fm1_soc::smk::ANALOG_PITCH as usize] = fm1_soc::smk::PITCH_REST;
        analog[fm1_soc::smk::ANALOG_MOD as usize] = fm1_soc::smk::MOD_REST;
        Ui {
            board: Board::Fm1,
            base: Vec::new(),
            buf: Vec::new(),
            rgba: Vec::new(),
            tex: None,
            down: [false; 64],
            enc_clicks: [0; 8],
            turning: [0; 9],
            analog,
            grab: None,
            wheel_acc: 0.0,
            msg: String::new(),
            msg_until: None,
            picking: None,
            job: None,
            profiles: Vec::new(),
            learn_mode: false,
            labels: false,
            map_rev: 0,
            map_profile: None,
            map_labels: 0,
            browse: false,
            find: String::new(),
            chosen: None,
            kind: None,
            show_row: None,
            theme: String::new(),
            real: false,
            shot: None,
        }
    }
}

const NKEY: i32 = 37;
/// The window's size, and the width the firmware browser adds to it
pub const BASE: (u32, u32) = (960, 660);
const DRAWER: u32 = 400;

pub fn create(params: Arc<Fm1Params>, link: Arc<Link>) -> Option<Box<dyn Editor>> {
    // (the state outlives a window: one opened again has a new egui context, so the panel's
    // texture, which belongs to the old one, is made again)
    let build = |_: &egui::Context, ui: &mut Ui| {
        ui.tex = None;
        ui.grab = None;
        ui.shot = None;
        ui.browse = false; // (a window opens at its own size, without the browser beside the panel)
    };
    let win = crate::hostwin::HostWin::new(params.editor_state.clone());
    let host = win.clone();
    let made = create_egui_editor(params.editor_state.clone(), Ui::default(), build, move |ctx, setter, ui| {
        // a text field (the browser's search) wants the keyboard: the host may have it for its own key commands
        if ctx.wants_keyboard_input() {
            host.take_keys();
        }
        // a firmware loaded from a browser that was seen to need a faster clock than the one set: raised to it
        let want = params.want_mhz.swap(0, std::sync::atomic::Ordering::Relaxed) as u64;
        if let Some(c) = Clock::ALL.into_iter().find(|c| c.mhz() >= want).filter(|c| c.mhz() > params.clock.value().mhz()) {
            setter.begin_set_parameter(&params.clock);
            setter.set_parameter(&params.clock, c);
            setter.end_set_parameter(&params.clock);
            ui.msg = format!("CPU clock raised to {}: this firmware needs it", c.name());
            ui.msg_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(6));
        }
        // TETHER: MASTER as the FM-1's pot set it, to the parameter (the machine's thread sees the
        // parameter there and lets go of its own copy)
        let tm = params.tether_master.load(std::sync::atomic::Ordering::Relaxed);
        if tm >= 0 {
            setter.begin_set_parameter(&params.master);
            link.shared.tether.pushed.store(tm, std::sync::atomic::Ordering::Relaxed);
            setter.set_parameter(&params.master, tm as f32 / 127.0);
            setter.end_set_parameter(&params.master);
        }
        let (lcd, leds, pads, board, booted, halted, speed, late) = {
            let v = link.shared.view.lock().unwrap();
            (v.lcd.clone(), v.leds, v.pads, v.board, v.booted, v.halted, v.speed, v.late)
        };
        let theme = map::theme();
        let real = map::real() && board != Board::Smk37;
        if board != ui.board || ui.base.is_empty() || theme != ui.theme || real != ui.real {
            ui.board = board;
            ui.theme = theme;
            ui.real = real;
            ui.base = if board == Board::Smk37 {
                panel_smk::base()
            } else if real {
                panel_real::base(panel::Theme::by_name(&ui.theme))
            } else {
                panel::base(panel::Theme::by_name(&ui.theme))
            };
            ui.buf = vec![0; ui.base.len()];
        }
        let smk = board == Board::Smk37;
        let (w, h) = if smk { (panel_smk::W, panel_smk::H) } else if real { (panel_real::W, panel_real::H) } else { (panel::W, panel::H) };

        egui::TopBottomPanel::top("bar").show(ctx, |bar| {
            bar.horizontal_wrapped(|bar| {
                if ui.msg_until.is_some_and(|until| std::time::Instant::now() >= until) {
                    ui.msg.clear(); ui.msg_until = None;
                }
                if let Some(result) = ui.job.as_ref().and_then(|job| job.lock().unwrap().take()) {
                    ui.job = None;
                    ui.msg_until = result.as_ref().ok().map(|_| std::time::Instant::now() + std::time::Duration::from_secs(3));
                    ui.msg = match result { Ok(message) => message, Err(error) => error };
                }
                let name = params.firmware.lock().unwrap().name.clone();
                let idle = ui.picking.is_none() && ui.job.is_none();
                if bar.add_enabled(idle, egui::Button::new("Load firmware / save…"))
                    .on_hover_text("Open a .fwsc firmware package or a shared .fm1save setup").clicked() {
                    ui.picking = Some((FileAction::Load, pick(FileAction::Load, &name)));
                }
                if bar.selectable_label(ui.browse, "Browse firmwares…")
                    .on_hover_text("The community firmwares that run here: choose one, and it is fetched and loaded").clicked() {
                    ui.browse = !ui.browse;
                    // the browser opens beside the panel: the window grows by its width (where the host refuses, it
                    // takes its width of the panel's)
                    host.resize(ctx, (BASE.0 + if ui.browse { DRAWER } else { 0 }, BASE.1));
                    if ui.browse {
                        crate::catalog::open(false);
                        if ui.chosen.is_none() { ui.chosen = Some(String::new()); } // (to settle on the one that runs)
                    }
                }
                let has_firmware = !params.firmware.lock().unwrap().pkg.is_empty();
                if bar.add_enabled(idle && has_firmware, egui::Button::new("Export save…"))
                    .on_hover_text("Share the running firmware, patches and settings as a .fm1save file").clicked() {
                    ui.picking = Some((FileAction::Export, pick(FileAction::Export, &name)));
                }
                let chosen = ui.picking.as_ref().and_then(|(action, answer)|
                    answer.lock().unwrap().take().map(|path| (*action, path)));
                if let Some((action, path)) = chosen {
                    ui.picking = None;
                    if let Some(path) = path {
                        ui.msg_until = None;
                        ui.msg = if matches!(action, FileAction::Load) { "Loading save…" } else { "Exporting live flash…" }.into();
                        ui.job = Some(file_job(action, path, params.clone(), link.clone()));
                    }
                }
                bar.label(egui::RichText::new(if name.is_empty() { "no firmware".into() } else { name }).strong());
                bar.separator();
                bar.label("MIDI channel");
                bar.add(widgets::ParamSlider::for_param(&params.channel, setter).with_width(90.0));
                bar.label("CPU clock").on_hover_text("The emulated FM-1's clock, 240 MHz as on the chip. Lower it if this computer can't keep up with a heavy firmware (\"frames late\"); raise it if a firmware runs out of time. Changing it restarts the firmware");
                // a menu in the clocks' order (the parameter's own order keeps v0.2.0's projects)
                enum_menu(bar, setter, "clock", &params.clock, &Clock::ALL, 90.0, Clock::name);
                bar.label("Lead").on_hover_text("How far ahead of the host the firmware runs, beyond one host block: a note you play waits this long, plus the host's own buffers, before it sounds. 23 ms is room for any firmware; try less, and go back up if \"frames late\" appear in the status bar. An AU host learns the new latency when the plugin is loaded again");
                enum_menu(bar, setter, "lead", &params.lead, &Lead::ALL, 70.0, Lead::name);
                bar.separator();
                // the recorder: a WAV of the output, as the machine's thread reports it
                let (file, said) = {
                    let mut r = params.rec.lock().unwrap();
                    (r.file.clone(), r.msg.take())
                };
                if let Some(said) = said {
                    ui.msg = said;
                    ui.msg_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(4));
                }
                let rec_label = match &file {
                    Some((_, frames)) => format!("■ Stop  {}:{:02}", frames / 44_100 / 60, frames / 44_100 % 60),
                    None => "● Record".into(),
                };
                if bar.add_enabled(booted, egui::Button::new(rec_label))
                    .on_hover_text("Write the FM-1's output to a WAV (44.1 kHz, 16-bit) in your Music folder's fm1-emu").clicked() {
                    let _ = link.cmds.send(Cmd::Record);
                }
                bar.separator();
                let stopped = params.halt.lock().unwrap().clone();
                let status = if !ui.msg.is_empty() {
                    ui.msg.clone()
                } else if let Some(why) = stopped.filter(|_| !booted || halted) {
                    why
                } else if !booted {
                    "Open a .fwsc firmware or shared .fm1save to start".into()
                } else if halted {
                    "The firmware stopped: an instruction the emulator does not know".into()
                } else {
                    let late = if late > 0 { format!(", {late} frames late in the last second") } else { String::new() };
                    if speed > 0.0 { format!("could run {speed:.1}x real time{late}") } else { format!("starting{late}") }
                };
                bar.label(status);
            });
        });

        // the MIDI controller: its profile, learning, labels, the keys' mode
        let (keys_mode, learning, map_down, map_enc, map_save, map_labels, map_msg) = {
            let mut v = params.map.lock().unwrap();
            if v.rev != ui.map_rev {
                ui.map_rev = v.rev;
                // (MASTER is the host's parameter here: the labels leave its bindings out)
                ui.map_profile = v.profile.clone().map(|mut p| {
                    p.bindings.retain(|b| b.to != Target::Master);
                    p
                });
            }
            (v.keys_mode, v.learning, v.down, v.enc, v.save.take(), v.labels, v.msg.take())
        };
        if map_labels != ui.map_labels {
            ui.map_labels = map_labels;
            ui.labels = !ui.labels;
        }
        if let Some(msg) = map_msg {
            ui.msg = msg;
            ui.msg_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(4));
        }
        if let Some(p) = map_save {
            // a learned profile, to the user's profiles (here, not on the machine's thread)
            match fm1_map::save_user(&p) {
                Ok(_) => ui.msg = format!("Learned: saved as {}", p.name),
                Err(e) => ui.msg = format!("Learned, not saved: {e}"),
            }
            ui.msg_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(4));
        }
        if ui.profiles.is_empty() {
            ui.profiles = fm1_map::all_profiles().0;
        }
        egui::TopBottomPanel::top("controller").show(ctx, |bar| {
            bar.horizontal_wrapped(|bar| {
                bar.label("Controller").on_hover_text("A MIDI controller as the FM-1's panel: its pads hold the buttons, its knobs turn the encoders, its keys press the panel's keys (or go to the firmware's MIDI IN). Profiles are JSON; yours are saved in your settings folder's fm1-emu\\controllers");
                let now = ui.map_profile.as_ref().map(|p| p.name.clone());
                let mut pick: Option<Option<Profile>> = None;
                egui::ComboBox::from_id_salt("profile").width(170.0)
                    .selected_text(now.clone().unwrap_or_else(|| "Off (MIDI IN only)".into()))
                    .show_ui(bar, |menu| {
                        if menu.selectable_label(now.is_none(), "Off (MIDI IN only)").clicked() {
                            pick = Some(None);
                        }
                        for p in &ui.profiles {
                            if menu.selectable_label(now.as_deref() == Some(p.name.as_str()), p.name.as_str()).on_hover_text(p.notes.as_str()).clicked() {
                                pick = Some(Some(p.clone()));
                            }
                        }
                    });
                if let Some(p) = pick {
                    {
                        let mut c = params.controller.lock().unwrap();
                        c.chosen = true;
                        c.profile = p.clone();
                    }
                    map::remember(p.as_ref());
                    let _ = link.cmds.send(Cmd::Map(p));
                }
                if bar.small_button("⟳").on_hover_text("Read the profiles again (after editing a file)").clicked() {
                    ui.profiles = fm1_map::all_profiles().0;
                }
                if !smk {
                    bar.label("Panel").on_hover_text("The FM-1 as it is, or with its screen drawn large to be read: kept for every project");
                    egui::ComboBox::from_id_salt("panel").width(110.0).selected_text(if ui.real { "As the FM-1" } else { "Large screen" }).show_ui(bar, |menu| {
                        if menu.selectable_label(!ui.real, "Large screen").clicked() { map::set_real(false); }
                        if menu.selectable_label(ui.real, "As the FM-1").clicked() { map::set_real(true); }
                    });
                    bar.label("Colour").on_hover_text("The panel's colours, as your own FM-1's: kept for every project");
                    let name = panel::THEMES.iter().find(|t| t.0 == ui.theme).map_or("", |t| t.1);
                    egui::ComboBox::from_id_salt("theme").width(130.0).selected_text(name).show_ui(bar, |menu| {
                        for (id, name, _) in panel::THEMES {
                            if menu.selectable_label(*id == ui.theme, *name).clicked() {
                                map::set_theme(id);
                            }
                        }
                    });
                }
                let on = ui.map_profile.is_some();
                if on {
                    bar.label("Keys");
                    egui::ComboBox::from_id_salt("keys-mode").width(100.0).selected_text(keys_mode.name()).show_ui(bar, |menu| {
                        for k in [KeysMode::Panel, KeysMode::Midi, KeysMode::Auto] {
                            if menu.selectable_label(k == keys_mode, k.name()).clicked() && k != keys_mode {
                                let _ = link.cmds.send(Cmd::KeysMode(k));
                            }
                        }
                    }).response.on_hover_text("Panel keys: your keys press the FM-1's keys (every firmware, every layer). MIDI IN: they play the firmware over MIDI, with your keyboard's range. Auto: MIDI IN, but the panel's keys while a function button (FX..SEQ) is held");
                    let learn = bar.toggle_value(&mut ui.learn_mode, if learning.is_some() { "Learning…" } else { "Learn" })
                        .on_hover_text("Click a knob, button or key on the panel, then move or press a control of your controller. A key: press the note that should play it");
                    if learn.changed() {
                        ui.labels |= ui.learn_mode;
                        if !ui.learn_mode {
                            let _ = link.cmds.send(Cmd::Learn(None));
                        }
                    }
                    if let Some(t) = learning {
                        bar.label(format!("{t}: move a control"));
                        if bar.small_button("Unbind").clicked() {
                            let t = if matches!(t, fm1_map::Target::Key(_)) { fm1_map::Target::Keys } else { t };
                            let _ = link.cmds.send(Cmd::Unbind(t));
                        }
                    }
                    bar.checkbox(&mut ui.labels, "Labels").on_hover_text("Show what each panel control is bound to");
                }
            });
        });


        if ui.browse {
            browser(ctx, ui, &params, &link);
            if !ui.browse { host.resize(ctx, BASE); } // (closed by its own button)
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(egui::Color32::from_rgb(0x18, 0x19, 0x1b))).show(ctx, |c| {
            let avail = c.available_rect_before_wrap();
            let k = (avail.width() / w as f32).min(avail.height() / h as f32);
            let rect = egui::Rect::from_center_size(avail.center(), egui::vec2(w as f32 * k, h as f32 * k));
            let resp = c.allocate_rect(rect, egui::Sense::click_and_drag());
            let at = |p: egui::Pos2| ((p.x - rect.min.x) / k, (p.y - rect.min.y) / k);

            // the pointer
            let (pressed, released, pos, scroll) =
                ctx.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_released(), i.pointer.interact_pos(), i.raw_scroll_delta.y));
            if pressed && resp.hovered() {
                if let Some(p) = pos {
                    let (x, y) = at(p);
                    let ctl = hit(smk, real, x, y);
                    let mut g = Grab { ctl, last_y: y, acc: 0.0, held: -1 };
                    let learn_target = if ui.learn_mode && !smk { map::target_of_hit(ctl) } else { None };
                    if let Some(t) = learn_target {
                        let _ = link.cmds.send(Cmd::Learn(Some(t)));
                        g.ctl = -1; // (learning, not pressing)
                    } else if (100..200).contains(&ctl) {
                        g.held = ctl - 100;
                        if smk && g.held < NKEY {
                            velocity(&link, panel_smk_hit_y(x, y));
                        }
                        key(ui, &link, g.held, true);
                    } else if smk && ctl >= 200 {
                        slide(ui, &link, ctl, y);
                    } else if !smk && ctl == 7 {
                        setter.begin_set_parameter(&params.master);
                    }
                    ui.grab = Some(g);
                }
            }
            if let (Some(g), Some(p)) = (ui.grab.as_mut(), pos) {
                let (x, y) = at(p);
                let keys = if smk { 0..NKEY } else { 14..41 };
                if (100..200).contains(&g.ctl) && keys.contains(&g.held) {
                    let h = hit(smk, real, x, y);
                    if keys.contains(&(h - 100)) && h - 100 != g.held {
                        let old = g.held;
                        g.held = h - 100;
                        let new = g.held;
                        key(ui, &link, old, false);
                        if smk {
                            velocity(&link, panel_smk_hit_y(x, y));
                        }
                        key(ui, &link, new, true);
                    }
                } else if smk && g.ctl >= 300 {
                    let ctl = g.ctl;
                    slide(ui, &link, ctl, y);
                } else if g.ctl >= 0 && g.ctl < if smk { 8 } else { 7 } {
                    // 12 px of drag a click
                    g.acc += g.last_y - y;
                    let clicks = (g.acc / 12.0).trunc();
                    g.acc -= clicks * 12.0;
                    let ctl = g.ctl;
                    if clicks != 0.0 {
                        turn(ui, &link, smk, ctl, clicks as i32);
                    }
                } else if !smk && g.ctl == 7 {
                    let v = (params.master.value() + (g.last_y - y) * 4.0 / 1023.0).clamp(0.0, 1.0);
                    setter.set_parameter(&params.master, v);
                    ui.turning[7] = 10;
                }
                if let Some(g) = ui.grab.as_mut() {
                    g.last_y = y;
                }
            }
            if released {
                if let Some(g) = ui.grab.take() {
                    if g.held >= 0 {
                        key(ui, &link, g.held, false);
                    }
                    if smk && (200..216).contains(&g.ctl) {
                        analog(ui, &link, (g.ctl - 200) as usize, 0); // a pad let go
                    }
                    if smk && g.ctl == 400 {
                        analog(ui, &link, fm1_soc::smk::ANALOG_PITCH as usize, fm1_soc::smk::PITCH_REST); // springs back
                    }
                    if !smk && g.ctl == 7 {
                        setter.end_set_parameter(&params.master);
                    }
                }
            }
            if scroll != 0.0 && resp.hovered() {
                if let Some(p) = pos {
                    let (x, y) = at(p);
                    let h = hit(smk, real, x, y);
                    if smk && (300..304).contains(&h) {
                        let i = 16 + (h - 300) as usize;
                        analog(ui, &link, i, (ui.analog[i] as f32 + scroll * 2.0).clamp(0.0, 1023.0) as u16);
                    } else if !smk && h == 7 {
                        let v = (params.master.value() + scroll * 0.5 / 1023.0).clamp(0.0, 1.0);
                        setter.begin_set_parameter(&params.master);
                        setter.set_parameter(&params.master, v);
                        setter.end_set_parameter(&params.master);
                    } else if (0..if smk { 8 } else { 7 }).contains(&h) {
                        ui.wheel_acc += scroll;
                        while ui.wheel_acc >= 40.0 {
                            ui.wheel_acc -= 40.0;
                            turn(ui, &link, smk, h, 1);
                        }
                        while ui.wheel_acc <= -40.0 {
                            ui.wheel_acc += 40.0;
                            turn(ui, &link, smk, h, -1);
                        }
                    }
                }
            }

            // the panel
            if smk {
                let a = &ui.analog;
                let st = panel_smk::State {
                    lcd: &lcd,
                    enc_clicks: &ui.enc_clicks,
                    turning: &std::array::from_fn(|i| ui.turning[i]),
                    down: &ui.down,
                    leds: &std::array::from_fn(|i| leds[i]),
                    pads: &pads,
                    pad_force: &std::array::from_fn(|p| a[p]),
                    faders: &std::array::from_fn(|f| a[16 + f]),
                    pitch: a[fm1_soc::smk::ANALOG_PITCH as usize],
                    modw: a[fm1_soc::smk::ANALOG_MOD as usize],
                };
                panel_smk::draw(&mut ui.buf, &ui.base, &st);
            } else {
                let st = panel::State {
                    lcd: &lcd,
                    enc_clicks: &std::array::from_fn(|i| ui.enc_clicks[i] + map_enc[i]),
                    pot: (params.master.value() * 1023.0).round() as u16,
                    down: &std::array::from_fn(|i| ui.down[i] || map_down[i]),
                    leds: &leds,
                    turning: &std::array::from_fn(|i| ui.turning[i]),
                };
                if real {
                    panel_real::draw(&mut ui.buf, &ui.base, &st, panel::Theme::by_name(&ui.theme));
                } else {
                    panel::draw(&mut ui.buf, &ui.base, &st, panel::Theme::by_name(&ui.theme));
                }
                if ui.labels {
                    if let Some(p) = &ui.map_profile {
                        if real { panel_real::labels(&mut ui.buf, p, learning); } else { crate::labels::draw(&mut ui.buf, p, learning); }
                    }
                }
            }
            for t in ui.turning.iter_mut() {
                *t = t.saturating_sub(1);
            }
            ui.rgba.clear();
            ui.rgba.extend(ui.buf.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]));
            let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &ui.rgba);
            match ui.tex.as_mut() {
                Some(t) if t.size() == [w, h] => t.set(img, egui::TextureOptions::LINEAR),
                _ => ui.tex = Some(ctx.load_texture("panel", img, egui::TextureOptions::LINEAR)),
            }
            if let Some(t) = &ui.tex {
                c.painter().image(t.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            }
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    })?;
    Some(crate::hostwin::wrap(made, win))
}

/// Ask for a package. The dialog runs modally, so not from inside the window's frame: macOS
/// sends the window events while it is open (a mouse leaving it), and the window's code is still
/// in the frame then (in GarageBand's AU host that aborts). On macOS it opens from the main queue
/// once the frame is done; elsewhere on a thread of its own. On Windows it gets the window the
/// click came from (the host's window around the plugin) as its owner, so it opens on top of it
/// and that window takes no clicks until it closes; without one it opened behind the host. The
/// answer lands in the returned slot (a path, or None if cancelled).
type Answer = Arc<std::sync::Mutex<Option<Option<std::path::PathBuf>>>>;
/// A menu for an enum parameter, in the order given (not the enum's own, which the saved index
/// keeps), setting it through the host.
fn enum_menu<T: Enum + PartialEq + Copy + 'static>(
    bar: &mut egui::Ui, setter: &ParamSetter, salt: &str, param: &EnumParam<T>, order: &[T], width: f32, name: fn(T) -> String,
) {
    let now = param.value();
    egui::ComboBox::from_id_salt(salt).width(width).selected_text(name(now)).show_ui(bar, |menu| {
        for &v in order {
            if menu.selectable_label(v == now, name(v)).clicked() && v != now {
                setter.begin_set_parameter(param);
                setter.set_parameter(param, v);
                setter.end_set_parameter(param);
            }
        }
    });
}

type Job = Arc<std::sync::Mutex<Option<Result<String, String>>>>;
#[derive(Clone, Copy)]
enum FileAction { Load, Export }

fn pick(action: FileAction, name: &str) -> Answer {
    let answer: Answer = Default::default();
    let slot = answer.clone();
    let name: String = name.chars().take(100).map(|c|
        if c.is_alphanumeric() || " _-".contains(c) { c } else { '_' }).collect();
    #[cfg(target_os = "windows")]
    let owner = win_owner::foreground();
    let ask = move || {
        let dialog = rfd::FileDialog::new();
        #[cfg(target_os = "windows")]
        let dialog = match &owner { Some(o) => dialog.set_parent(o), None => dialog };
        let path = match action {
            FileAction::Load => dialog
                .add_filter("FM-1 firmware or shared save", &["fwsc", "fm1save", "json"]).pick_file(),
            FileAction::Export => dialog.add_filter("FM-1 shared save", &["fm1save"])
                .set_file_name(format!("{}.fm1save", if name.is_empty() { "FM-1" } else { &name })).save_file(),
        };
        *slot.lock().unwrap() = Some(path);
    };
    #[cfg(target_os = "macos")]
    dispatch2::DispatchQueue::main().exec_async(ask);
    #[cfg(not(target_os = "macos"))]
    std::thread::spawn(ask);
    answer
}

/// The window a Windows file dialog belongs to: the foreground window when the button was
/// clicked, as a raw-window-handle for rfd.
#[cfg(target_os = "windows")]
mod win_owner {
    use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle,
                            RawWindowHandle, Win32WindowHandle, WindowHandle};
    use std::num::NonZeroIsize;

    #[link(name = "user32")]
    extern "system" { fn GetForegroundWindow() -> isize; }

    pub struct Owner(NonZeroIsize);

    pub fn foreground() -> Option<Owner> {
        NonZeroIsize::new(unsafe { GetForegroundWindow() }).map(Owner)
    }

    impl HasWindowHandle for Owner {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let raw = RawWindowHandle::Win32(Win32WindowHandle::new(self.0));
            // the handle came from the OS and is only used while the dialog is up
            Ok(unsafe { WindowHandle::borrow_raw(raw) })
        }
    }

    impl HasDisplayHandle for Owner {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            Ok(DisplayHandle::windows())
        }
    }
}

/// A firmware package or a shared save, from its file to the machine. Blocks until the machine has booted it.
fn load_file(path: &std::path::Path, params: &Fm1Params, link: &Link) -> Result<String, String> {
    let current = params.firmware.lock().unwrap().clone();
    let data = crate::savefile::read_with_firmware(path, Some(&current))?;
    let firmware = data.firmware.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    link.cmds.send(Cmd::Load { firmware: data.firmware, sectors: data.sectors, reply: tx })
        .map_err(|_| "the machine stopped".to_owned())?;
    rx.recv().map_err(|_| "the machine stopped while loading".to_owned())??;
    Ok(format!("Loaded {}", firmware.name))
}

/// A firmware of the browser's list: its package fetched if it is not here yet, then loaded as a file is.
fn hub_job(entry: crate::catalog::Entry, params: Arc<Fm1Params>, link: Arc<Link>) -> Job {
    let job: Job = Default::default();
    let result = job.clone();
    std::thread::spawn(move || {
        let run = || -> Result<String, String> {
            let said = load_file(&crate::catalog::fetch(&entry)?, &params, &link)?;
            params.want_mhz.store(entry.min_mhz.unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
            Ok(said)
        };
        *result.lock().unwrap() = Some(run().map_err(|e| format!("{}: {e}", entry.name)));
    });
    job
}

/// The firmware browser: the list (crate::catalog) with a search, the chosen firmware's card, and Load.
fn browser(ctx: &egui::Context, ui: &mut Ui, params: &Arc<Fm1Params>, link: &Arc<Link>) {
    use crate::catalog;
    let (list, status, busy) = {
        let s = catalog::state().lock().unwrap();
        (s.list.clone(), s.status.clone(), s.busy)
    };
    let idle = ui.picking.is_none() && ui.job.is_none();
    // opened with nothing chosen: the firmware that runs, shown in the list
    if ui.chosen.as_deref() == Some("") && !list.is_empty() {
        let name = params.firmware.lock().unwrap().name.clone();
        ui.chosen = catalog::running(&list, &name).map(|i| list[i].id.clone());
        ui.show_row = ui.chosen.as_ref().and_then(|id| list.iter().filter(|e| ui.kind.as_ref().is_none_or(|k| e.kind.contains(k))).position(|e| &e.id == id));
    }
    let clock = params.clock.value().mhz();
    let mut open = true;
    let mut load: Option<catalog::Entry> = None;
    egui::SidePanel::right("firmwares").exact_width(DRAWER as f32).resizable(false).show(ctx, |w| {
        w.add_space(4.0);
        w.horizontal(|w| {
            w.label(egui::RichText::new("Firmwares").strong().size(15.0));
            w.with_layout(egui::Layout::right_to_left(egui::Align::Center), |w| {
                if w.small_button("Close").clicked() { open = false; }
            });
        });
        w.horizontal(|w| {
            w.add(egui::TextEdit::singleline(&mut ui.find).hint_text("Search: name, author, word").desired_width(150.0));
            let kinds = catalog::kinds(&list);
            if kinds.is_empty() {
                ui.kind = None;
            } else {
                egui::ComboBox::from_id_salt("fw-kind").width(110.0)
                    .selected_text(ui.kind.clone().unwrap_or_else(|| "every kind".into())).show_ui(w, |m| {
                    if m.selectable_label(ui.kind.is_none(), "every kind").clicked() { ui.kind = None; }
                    for k in kinds {
                        if m.selectable_label(ui.kind.as_ref() == Some(&k), k.as_str()).clicked() { ui.kind = Some(k); }
                    }
                });
            }
            if w.add_enabled(!busy, egui::Button::new("Refresh")).on_hover_text("Read the list again from the network").clicked() {
                catalog::open(true);
            }
            if busy { w.spinner(); }
        });
        w.separator();
        let found: Vec<&catalog::Entry> = list.iter()
            .filter(|e| ui.kind.as_ref().is_none_or(|k| e.kind.contains(k)))
            .filter(|e| catalog::finds(e, &ui.find)).collect();
        // the foot first, so the list takes what is left
        egui::TopBottomPanel::bottom("fw-foot").show_inside(w, |w| {
            w.horizontal_wrapped(|w| {
                w.small(if ui.find.trim().is_empty() && ui.kind.is_none() { status.clone() } else { format!("{} of {}", found.len(), list.len()) });
                w.small("·");
                w.hyperlink_to(egui::RichText::new(catalog::CREDIT).small(), catalog::CREDIT_URL);
                w.small("· each firmware is its maker's work, under its own licence");
            });
        });
        let chosen = ui.chosen.as_ref().and_then(|id| list.iter().find(|e| &e.id == id));
        if let Some(e) = chosen {
            egui::TopBottomPanel::bottom("fw-card").resizable(false).show_inside(w, |w| {
                w.add_space(4.0);
                w.horizontal_wrapped(|w| {
                    w.label(egui::RichText::new(&e.name).strong().size(15.0));
                    w.label(&e.version);
                    w.label(format!("by {}", if e.author.is_empty() { "?" } else { &e.author }));
                    w.label(format!("· {}", if e.license.is_empty() { "see the repository" } else { &e.license }));
                    if !e.kind.is_empty() { w.label(format!("· {}", e.kind.join(", "))); }
                });
                // its screen, where the page has a picture of it (asked when the firmware is chosen, then kept)
                let pic = match catalog::shot(&e.id) {
                    catalog::Shot::Here(px) => {
                        if ui.shot.as_ref().is_none_or(|s| s.0 != e.id) {
                            let img = egui::ColorImage::from_rgba_unmultiplied([catalog::SHOT_SIDE; 2], &px);
                            ui.shot = Some((e.id.clone(), ctx.load_texture("fw-shot", img, egui::TextureOptions::LINEAR)));
                        }
                        ui.shot.as_ref().map(|s| s.1.id())
                    }
                    _ => None,
                };
                w.horizontal(|w| {
                    if let Some(id) = pic {
                        w.add(egui::Image::new((id, egui::vec2(96.0, 96.0))).corner_radius(4.0))
                            .on_hover_text("Its screen, as the emulator drew it");
                    }
                    egui::ScrollArea::vertical().id_salt("fw-about").max_height(96.0).show(w, |w| w.add(egui::Label::new(&e.about).wrap()));
                });
                if let Some(mhz) = e.min_mhz.filter(|&mhz| u64::from(mhz) > clock) {
                    w.colored_label(egui::Color32::from_rgb(0xE0, 0xA0, 0x40),
                        format!("Seen to run from {mhz} MHz up: loading it raises the CPU clock from {clock} MHz"));
                }
                w.horizontal(|w| {
                    let here = catalog::local(e).is_some();
                    if w.add_enabled(idle, egui::Button::new(if here { "Load" } else { "Fetch and load" }))
                        .on_hover_text("Replaces the firmware running in this instance; its package is kept in your Music folder's fm1-emu/firmwares").clicked() {
                        load = Some(e.clone());
                    }
                    if let Some(repo) = &e.repo {
                        w.hyperlink_to("Its repository", repo).on_hover_text(repo);
                    }
                });
                w.add_space(2.0);
            });
        }
        egui::CentralPanel::default().show_inside(w, |w| {
            if list.is_empty() {
                w.label(if busy { "Reading the list…".to_owned() } else { status.clone() });
                return;
            }
            let row = w.text_style_height(&egui::TextStyle::Body) + 4.0;
            let mut area = egui::ScrollArea::vertical().id_salt("fw-list").auto_shrink([false, false]);
            if let Some(i) = ui.show_row.take() {
                area = area.vertical_scroll_offset((i as f32 - 3.0).max(0.0) * (row + w.spacing().item_spacing.y));
            }
            area.show_rows(w, row, found.len(), |w, rows| {
                for e in &found[rows] {
                    let on = ui.chosen.as_deref() == Some(e.id.as_str());
                    // (a dot, drawn: the window's font has no sign for it. Full: its package is here, it loads
                    // with no network)
                    let here = catalog::local(e).is_some();
                    let r = w.horizontal(|w| {
                        let (dot, _) = w.allocate_exact_size(egui::vec2(10.0, row), egui::Sense::hover());
                        let ink = w.visuals().weak_text_color();
                        if here {
                            w.painter().circle_filled(dot.center(), 3.5, w.visuals().strong_text_color());
                        } else {
                            w.painter().circle_stroke(dot.center(), 3.0, egui::Stroke::new(1.0_f32, ink));
                        }
                        w.selectable_label(on, format!("{}   {}   — {}", e.name, e.version, e.author))
                    }).inner;
                    if r.clicked() { ui.chosen = Some(e.id.clone()); }
                    if r.double_clicked() && idle { load = Some((*e).clone()); }
                }
            });
        });
    });
    if !open { ui.browse = false; }
    if let Some(e) = load {
        ui.msg_until = None;
        ui.msg = format!("Loading {}…", e.name);
        ui.job = Some(hub_job(e, params.clone(), link.clone()));
    }
}

// File I/O, hashing and serialization never run in the audio callback or window frame.
// The machine acknowledges imports only after a validated boot has replaced the old setup.
fn file_job(action: FileAction, mut path: std::path::PathBuf, params: Arc<Fm1Params>, link: Arc<Link>) -> Job {
    let job: Job = Default::default();
    let result = job.clone();
    std::thread::spawn(move || {
        if matches!(action, FileAction::Export) && path.extension().is_none() { path.set_extension("fm1save"); }
        let run = || -> Result<String, String> {
            match action {
                FileAction::Load => load_file(&path, &params, &link),
                FileAction::Export => {
                    let firmware = params.firmware.lock().unwrap().clone();
                    if firmware.pkg.is_empty() { return Err("load a firmware first".into()); }
                    let (tx, rx) = std::sync::mpsc::channel();
                    link.cmds.send(Cmd::Snapshot { pkg: firmware.pkg.clone(), reply: tx })
                        .map_err(|_| "the machine stopped".to_owned())?;
                    let sectors = rx.recv().map_err(|_| "the machine stopped while exporting".to_owned())??;
                    crate::savefile::write(&path, &crate::savefile::SaveData { firmware, sectors })?;
                    Ok(format!("Exported {}", path.file_name().unwrap_or_default().to_string_lossy()))
                }
            }
        };
        // (the error says which of the two it was: a refused load once read "Save file: …", #56)
        let what = match action { FileAction::Load => "Load", FileAction::Export => "Export" };
        *result.lock().unwrap() = Some(run().map_err(|e| format!("{what}: {e}")));
    });
    job
}

/// fm1-web's `panel_hit` codes: -1 nothing, 0..6 an encoder (FM-1; SMK-37 0..7 K1..K8), 7 the
/// FM-1's pot, 100 + id a button or key, SMK-37: 200 + p a pad, 300 + f a fader, 400 / 401 the
/// pitch / mod wheel.
fn hit(smk: bool, real: bool, x: f32, y: f32) -> i32 {
    if smk {
        return match panel_smk::hit(x, y) {
            Some(panel_smk::Ctl::Enc(i)) => i as i32,
            Some(panel_smk::Ctl::Btn(id)) | Some(panel_smk::Ctl::Key(id, _)) => 100 + id as i32,
            Some(panel_smk::Ctl::Pad(p)) => 200 + p as i32,
            Some(panel_smk::Ctl::Fader(f)) => 300 + f as i32,
            Some(panel_smk::Ctl::Pitch) => 400,
            Some(panel_smk::Ctl::Mod) => 401,
            None => -1,
        };
    }
    match if real { panel_real::hit(x, y) } else { panel::hit(x, y) } {
        Some(panel::Ctl::Enc(i)) => i as i32,
        Some(panel::Ctl::Pot) => 7,
        Some(panel::Ctl::Btn(id)) | Some(panel::Ctl::Key(id)) => 100 + id as i32,
        None => -1,
    }
}

/// How far down a key the SMK-37's panel was hit (0 top .. 1 bottom).
fn panel_smk_hit_y(x: f32, y: f32) -> f32 {
    match panel_smk::hit(x, y) {
        Some(panel_smk::Ctl::Key(_, f)) => f,
        _ => 0.5,
    }
}

fn key(ui: &mut Ui, link: &Link, id: i32, down: bool) {
    if !(0..64).contains(&id) || ui.down[id as usize] == down {
        return;
    }
    ui.down[id as usize] = down;
    let _ = link.cmds.send(Cmd::Key { id: id as u8, down });
}

fn turn(ui: &mut Ui, link: &Link, smk: bool, i: i32, clicks: i32) {
    ui.enc_clicks[i as usize] += clicks;
    ui.turning[i as usize] = 10;
    let enc = if smk { i as u8 } else { panel::ENCS[i as usize].1 };
    let _ = link.cmds.send(Cmd::Enc { enc, clicks });
}

fn analog(ui: &mut Ui, link: &Link, i: usize, v: u16) {
    if ui.analog[i] != v {
        ui.analog[i] = v;
        let _ = link.cmds.send(Cmd::Analog { idx: i as u8, value: v });
    }
}

/// SMK-37: a pad pressed, a fader or a wheel dragged.
fn slide(ui: &mut Ui, link: &Link, ctl: i32, y: f32) {
    if ctl < 300 {
        analog(ui, link, (ctl - 200) as usize, 700);
    } else if ctl < 400 {
        let f = (ctl - 300) as usize;
        analog(ui, link, 16 + f, panel_smk::fader_value(f, y));
    } else {
        let pitch = ctl == 400;
        analog(ui, link, if pitch { 20 } else { 21 }, panel_smk::wheel_value(pitch, y));
    }
}

/// SMK-37: the next keys' velocity, from how far down the key was hit (fm1-web's curve).
fn velocity(link: &Link, f: f32) {
    let us = (80000f32.ln() + (2000f32.ln() - 80000f32.ln()) * f.clamp(0.0, 1.0)).exp();
    let _ = link.cmds.send(Cmd::Vel(us as u32));
}
