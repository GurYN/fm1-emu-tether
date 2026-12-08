//! What the plugin's window asks of the host's, beyond what nih_plug_egui does for it:
//! - the keyboard for its text fields, on macOS. The plugin's view takes the keyboard when it is put in the host's
//!   window and never asks for it again, so once the host has it back (Logic takes it for its key commands) a text
//!   field gets no key. While a field wants the keyboard, [`HostWin::take_keys`] makes the plugin's view the
//!   window's first responder;
//! - another size, when the firmware browser opens beside the panel ([`HostWin::resize`]).
//!
//! [`wrap`] puts the editor in one that remembers the host's view and its context for both.
use nih_plug::params::persist::PersistentField;
use nih_plug::prelude::*;
use nih_plug_egui::{egui, EguiState};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

pub struct HostWin {
    /// The host's NSView the plugin's window was put in, while it is open (0: none)
    parent: AtomicUsize,
    context: Mutex<Option<Arc<dyn GuiContext>>>,
    state: Arc<EguiState>,
    /// the size a window opens at
    base: (u32, u32),
}

impl HostWin {
    pub fn new(state: Arc<EguiState>) -> Arc<Self> {
        let base = crate::editor::BASE;
        Arc::new(HostWin { parent: AtomicUsize::new(0), context: Mutex::new(None), state, base })
    }

    fn set_size(&self, size: (u32, u32)) {
        if let Ok(s) = Arc::try_unwrap(EguiState::from_size(size.0, size.1)) {
            self.state.set(s);
        }
    }

    /// The window at `size` (logical pixels): asked of the host, then the plugin's view follows. Where the host's
    /// view did not follow, the plugin's keeps the size it had (on macOS; see `told_resized`).
    pub fn resize(self: &Arc<Self>, ctx: &egui::Context, size: (u32, u32)) {
        let was = self.state.size();
        if was == size {
            return;
        }
        let Some(context) = self.context.lock().unwrap().clone() else { return };
        // (the host asks the editor its size back. Its answer is not trusted: clap-wrapper's standalone host
        // resizes its window and says no)
        self.set_size(size);
        context.request_resize();
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(size.0 as f32, size.1 as f32)));
        // baseview tells its window a new size only when the screen's scale changes: told here, once this frame has
        // resized the view
        #[cfg(target_os = "macos")]
        {
            let me = self.clone();
            dispatch2::DispatchQueue::main().exec_async(move || me.told_resized(was));
        }
        #[cfg(not(target_os = "macos"))]
        let _ = was;
    }

    /// The plugin's own view (baseview's) in the host's.
    #[cfg(target_os = "macos")]
    #[allow(unexpected_cfgs)] // (objc's macros test a cfg of their own)
    fn view(&self) -> Option<*mut objc::runtime::Object> {
        use objc::runtime::{Object, BOOL, YES};
        use objc::{msg_send, sel, sel_impl};
        let parent = self.parent.load(Ordering::Relaxed) as *mut Object;
        if parent.is_null() {
            return None;
        }
        unsafe {
            let subs: *mut Object = msg_send![parent, subviews];
            let n: usize = msg_send![subs, count];
            for i in 0..n {
                let v: *mut Object = msg_send![subs, objectAtIndex: i];
                let takes: BOOL = msg_send![v, acceptsFirstResponder];
                if takes == YES {
                    return Some(v);
                }
            }
        }
        None
    }

    /// The plugin's view and what it draws in (its OpenGL view) at the editor's size, and its window told. Where the
    /// host's view is smaller than that, it refused the size: back to `was`.
    #[cfg(target_os = "macos")]
    #[allow(unexpected_cfgs)]
    fn told_resized(&self, was: (u32, u32)) {
        use objc::runtime::Object;
        use objc::{msg_send, sel, sel_impl};
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct NSSize {
            w: f64,
            h: f64,
        }
        unsafe impl objc::Encode for NSSize {
            fn encode() -> objc::Encoding {
                unsafe { objc::Encoding::from_str("{CGSize=dd}") }
            }
        }
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct NSRect {
            x: f64,
            y: f64,
            size: NSSize,
        }
        unsafe impl objc::Encode for NSRect {
            fn encode() -> objc::Encoding {
                unsafe { objc::Encoding::from_str("{CGRect={CGPoint=dd}{CGSize=dd}}") }
            }
        }
        let Some(v) = self.view() else { return };
        let (mut w, mut h) = self.state.size();
        unsafe {
            let parent = self.parent.load(Ordering::Relaxed) as *mut Object;
            let room: NSRect = msg_send![parent, bounds];
            if room.size.w + 1.0 < w as f64 {
                self.set_size(was);
                (w, h) = was;
            }
        }
        let size = NSSize { w: w as f64, h: h as f64 };
        unsafe {
            let _: () = msg_send![v, setFrameSize: size];
            let subs: *mut Object = msg_send![v, subviews];
            let n: usize = msg_send![subs, count];
            for i in 0..n {
                let sub: *mut Object = msg_send![subs, objectAtIndex: i];
                let _: () = msg_send![sub, setFrameSize: size];
            }
            let nil: *mut Object = std::ptr::null_mut();
            let _: () = msg_send![v, viewDidChangeBackingProperties: nil];
        }
    }

    /// The keyboard to the plugin's view, when another view of the host's window has it.
    #[cfg(target_os = "macos")]
    #[allow(unexpected_cfgs)]
    pub fn take_keys(&self) {
        use objc::runtime::{Object, BOOL};
        use objc::{msg_send, sel, sel_impl};
        let Some(v) = self.view() else { return };
        unsafe {
            let window: *mut Object = msg_send![v, window];
            if window.is_null() {
                return;
            }
            let first: *mut Object = msg_send![window, firstResponder];
            if first != v {
                let _: BOOL = msg_send![window, makeFirstResponder: v];
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    pub fn take_keys(&self) {}
}

/// `inner`, telling `win` the host's view and context of each window it opens. A window opens at its first size.
pub fn wrap(inner: Box<dyn Editor>, win: Arc<HostWin>) -> Box<dyn Editor> {
    Box::new(Wrapped { inner, win })
}

struct Wrapped {
    inner: Box<dyn Editor>,
    win: Arc<HostWin>,
}

/// An open window: the editor's own handle, and the host's view forgotten when it closes.
struct Open {
    _inner: Box<dyn std::any::Any + Send>,
    win: Arc<HostWin>,
}

impl Drop for Open {
    fn drop(&mut self) {
        self.win.parent.store(0, Ordering::Relaxed);
        *self.win.context.lock().unwrap() = None;
        // (closed with the browser open: the next window is not that wide)
        self.win.set_size(self.win.base);
    }
}

impl Editor for Wrapped {
    fn spawn(&self, parent: ParentWindowHandle, context: Arc<dyn GuiContext>) -> Box<dyn std::any::Any + Send> {
        let view = match parent {
            ParentWindowHandle::AppKitNsView(v) => v as usize,
            _ => 0,
        };
        self.win.parent.store(view, Ordering::Relaxed);
        *self.win.context.lock().unwrap() = Some(context.clone());
        // (a project saved with the browser open has the wider size)
        self.win.set_size(self.win.base);
        Box::new(Open { _inner: self.inner.spawn(parent, context), win: self.win.clone() })
    }

    fn size(&self) -> (u32, u32) {
        // a host asks the size before it opens the window: the first size then, whatever the last window's was or
        // the project kept
        if self.win.context.lock().unwrap().is_none() {
            return self.win.base;
        }
        self.inner.size()
    }

    fn set_scale_factor(&self, factor: f32) -> bool {
        self.inner.set_scale_factor(factor)
    }

    fn param_value_changed(&self, id: &str, normalized_value: f32) {
        self.inner.param_value_changed(id, normalized_value)
    }

    fn param_modulation_changed(&self, id: &str, modulation_offset: f32) {
        self.inner.param_modulation_changed(id, modulation_offset)
    }

    fn param_values_changed(&self) {
        self.inner.param_values_changed()
    }
}
