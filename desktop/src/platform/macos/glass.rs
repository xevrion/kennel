//! Real glass, on macOS 26 and later: an NSGlassEffectView under each shape
//! kennel draws see-through. They sit in the window's content view just
//! below GPUI's own view, so kennel's text and icons stay on top, and the
//! window's blurred background (GPUI's, the desktop behind it) is what the
//! glass bends.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui_kit::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::objc::{self, Id, Rect};
use crate::platform::GlassShape;

// The glass views one window has, in the order of the shapes they show,
// and what they last showed, so a frame that changes nothing touches none.
#[derive(Default)]
struct Panes {
    views: Vec<Id>,
    shapes: Vec<GlassShape>,
    height: f64,
    blurred: bool,
}

thread_local! {
    // By GPUI's view for the window. AppKit is only ever touched from the
    // main thread, which is where GPUI paints.
    static WINDOWS: RefCell<HashMap<usize, Panes>> = RefCell::default();
}

pub fn glass_available() -> bool {
    !objc::class(c"NSGlassEffectView").is_null()
}

pub fn sync_glass(window: &mut Window, shapes: &[GlassShape]) {
    if !glass_available() {
        return;
    }
    let Some(view) = gpui_view(window) else {
        return;
    };
    let height = f64::from(window.viewport_size().height);
    // The window is see-through, and blurs the desktop behind it, only while
    // it has glass to show: an opaque window costs the compositor less.
    let want_blur = !shapes.is_empty();
    let changed = WINDOWS.with_borrow_mut(|windows| {
        let panes = windows.entry(view as usize).or_default();
        if panes.shapes != shapes || panes.height != height {
            // SAFETY: `view` is GPUI's live view for this window, and paint
            // runs on the main thread.
            unsafe { panes.show(view, shapes, height) };
        }
        let changed = panes.blurred != want_blur;
        panes.blurred = want_blur;
        changed
    });
    if changed {
        window.set_background_appearance(if want_blur {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Opaque
        });
    }
}

impl Panes {
    // SAFETY: `view` is a live NSView with a superview, on the main thread.
    unsafe fn show(&mut self, view: Id, shapes: &[GlassShape], height: f64) {
        unsafe {
            let parent = objc::ask(view, c"superview");
            if parent.is_null() {
                return;
            }
            while self.views.len() < shapes.len() {
                let glass = objc::ask(objc::class(c"NSGlassEffectView"), c"alloc");
                let glass = objc::with_rect(glass, c"initWithFrame:", frame(None, height));
                // Each new one goes right under GPUI's view, so over the ones
                // before it: a shape drawn inside another comes after it.
                objc::add_below(parent, glass, view);
                self.views.push(glass);
            }
            for glass in self.views.drain(shapes.len()..) {
                objc::send(glass, c"removeFromSuperview");
                objc::send(glass, c"release");
            }
            // Glass that answers a press is macOS 27's.
            let interactive = objc::instances_respond(
                objc::class(c"NSGlassEffectView"),
                c"setEffectIsInteractive:",
            );
            for (&glass, shape) in self.views.iter().zip(shapes) {
                objc::with_rect(glass, c"setFrame:", frame(Some(shape.bounds), height));
                objc::tell_float(glass, c"setCornerRadius:", f64::from(shape.radius));
                objc::tell_int(glass, c"setStyle:", isize::from(shape.lens));
                if interactive {
                    objc::tell_int(glass, c"setEffectIsInteractive:", isize::from(shape.lens));
                }
                let tint = Rgba::from(shape.tint);
                let color = objc::color(
                    f64::from(tint.r),
                    f64::from(tint.g),
                    f64::from(tint.b),
                    f64::from(tint.a),
                );
                objc::tell(glass, c"setTintColor:", color);
            }
            self.shapes = shapes.to_vec();
            self.height = height;
        }
    }
}

// GPUI's bounds, from the top left, as AppKit's frame in the content view,
// from the bottom left. None is an empty frame.
fn frame(bounds: Option<Bounds<Pixels>>, height: f64) -> Rect {
    let Some(b) = bounds else {
        return Rect {
            x: 0.,
            y: 0.,
            width: 0.,
            height: 0.,
        };
    };
    let top = f64::from(b.origin.y);
    let tall = f64::from(b.size.height);
    Rect {
        x: f64::from(b.origin.x),
        y: height - top - tall,
        width: f64::from(b.size.width),
        height: tall,
    }
}

// GPUI's NSView for the window.
fn gpui_view(window: &Window) -> Option<Id> {
    // Spelled out: GPUI's Window has an inherent `window_handle` of its own.
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    Some(handle.ns_view.as_ptr())
}
