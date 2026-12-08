//! The keyboard for the window's text fields, on macOS. The plugin's view takes the keyboard when
//! it is put in the host's window and never asks for it again, so once the host has it back (Logic
//! takes it for its key commands) a text field gets no key. While a field wants the keyboard, the
//! view asks for it: [`Keys`] remembers the host's view the plugin's was put in, [`Keys::take`]
//! makes the plugin's view the window's first responder.
use nih_plug::prelude::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[derive(Default)]
pub struct Keys {
    /// The host's NSView the plugin's window was put in, while it is open (0: none)
    parent: AtomicUsize,
}

impl Keys {
    /// The keyboard to the plugin's view, when another view of the host's window has it.
    #[cfg(target_os = "macos")]
    #[allow(unexpected_cfgs)] // (objc's macros test a cfg of their own)
    pub fn take(&self) {
        use objc::runtime::{Object, BOOL, YES};
        use objc::{msg_send, sel, sel_impl};
        let parent = self.parent.load(Ordering::Relaxed) as *mut Object;
        if parent.is_null() {
            return;
        }
        unsafe {
            let subs: *mut Object = msg_send![parent, subviews];
            let n: usize = msg_send![subs, count];
            for i in 0..n {
                let v: *mut Object = msg_send![subs, objectAtIndex: i];
                // (baseview's view: the one that takes keys)
                let takes: BOOL = msg_send![v, acceptsFirstResponder];
                if takes != YES {
                    continue;
                }
                let window: *mut Object = msg_send![v, window];
                if window.is_null() {
                    return;
                }
                let first: *mut Object = msg_send![window, firstResponder];
                if first != v {
                    let _: BOOL = msg_send![window, makeFirstResponder: v];
                }
                return;
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    pub fn take(&self) {}
}

/// `inner`, telling `keys` the host's view each window is opened in.
pub fn wrap(inner: Box<dyn Editor>, keys: Arc<Keys>) -> Box<dyn Editor> {
    Box::new(Wrapped { inner, keys })
}

struct Wrapped {
    inner: Box<dyn Editor>,
    keys: Arc<Keys>,
}

impl Editor for Wrapped {
    fn spawn(&self, parent: ParentWindowHandle, context: Arc<dyn GuiContext>) -> Box<dyn std::any::Any + Send> {
        let view = match parent {
            ParentWindowHandle::AppKitNsView(v) => v as usize,
            _ => 0,
        };
        self.keys.parent.store(view, Ordering::Relaxed);
        self.inner.spawn(parent, context)
    }

    fn size(&self) -> (u32, u32) {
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
