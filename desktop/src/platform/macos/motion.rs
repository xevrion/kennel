//! System Settings › Accessibility › Display › "Reduce motion", which
//! NSWorkspace reads out and says when it changes.

use std::sync::OnceLock;

use futures_lite::StreamExt;
use futures_lite::stream::Boxed;

use super::objc;

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification: objc::Id;
}

// `[NSWorkspace sharedWorkspace]`, or null when AppKit isn't there.
fn workspace() -> objc::Id {
    let class = objc::class(c"NSWorkspace");
    if class.is_null() {
        return class;
    }
    // SAFETY: sharedWorkspace takes nothing and returns the one workspace.
    unsafe { objc::ask(class, c"sharedWorkspace") }
}

pub async fn reduced() -> Option<bool> {
    let workspace = workspace();
    if workspace.is_null() {
        return None;
    }
    // SAFETY: a BOOL property of NSWorkspace, which can be read from any
    // thread.
    Some(unsafe { objc::ask_flag(workspace, c"accessibilityDisplayShouldReduceMotion") })
}

// Where the observer tells of a change. Set once, by the first `changes`,
// for the whole run, as the observer it sends from lives that long.
static TOLD: OnceLock<async_channel::Sender<()>> = OnceLock::new();

// The display options (reduce motion, increase contrast, reduce
// transparency and the rest) changed: NSWorkspace posts that on its own
// notification center, on the main thread, with no thread of kennel's
// waiting in between. Once a run; None the second time.
pub async fn changes() -> Option<Boxed<()>> {
    // Room for one: a change that comes while kennel still reads the last
    // one is the same news.
    let (told, heard) = async_channel::bounded::<()>(1);
    TOLD.set(told).ok()?;
    let workspace = workspace();
    // SAFETY: `changed` takes (self, _cmd, notification) and returns
    // nothing. The observer is never released, so it outlives the center's
    // note of it; the notification's name is AppKit's own NSString.
    unsafe {
        let class = objc::observer_class(c"KennelMotionObserver", c"changed:", changed);
        let observer = objc::ask(class, c"new");
        if observer.is_null() || workspace.is_null() {
            return None;
        }
        let center = objc::ask(workspace, c"notificationCenter");
        let name = NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification;
        objc::observe(center, observer, c"changed:", name);
    }
    Some(heard.boxed())
}

extern "C" fn changed(_: objc::Id, _: objc::Id, _: objc::Id) {
    if let Some(told) = TOLD.get() {
        let _ = told.try_send(());
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::c_void;

    use futures_lite::StreamExt;

    use super::{NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification, objc, workspace};

    #[link(name = "objc", kind = "dylib")]
    unsafe extern "C" {
        fn sel_registerName(name: *const std::ffi::c_char) -> objc::Id;
        fn objc_msgSend();
    }

    // The setting reads, and the display options changing reaches the
    // stream at once, as System Settings changing them posts it.
    #[test]
    fn reduce_motion_is_read_and_its_changes_are_heard() {
        assert!(futures_lite::future::block_on(super::reduced()).is_some());
        let mut changes = futures_lite::future::block_on(super::changes()).expect("changes");
        // A second listener in one run gets none: the first has them.
        assert!(futures_lite::future::block_on(super::changes()).is_none());
        // SAFETY: postNotificationName:object: takes an NSString and an
        // object (nil here) and returns nothing.
        unsafe {
            let center = objc::ask(workspace(), c"notificationCenter");
            type Post = unsafe extern "C" fn(objc::Id, objc::Id, objc::Id, *mut c_void);
            let post = std::mem::transmute::<unsafe extern "C" fn(), Post>(objc_msgSend);
            post(
                center,
                sel_registerName(c"postNotificationName:object:".as_ptr()),
                NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
                std::ptr::null_mut(),
            );
        }
        // The center calls its observers as the notification is posted.
        let next = futures_lite::future::poll_once(changes.next());
        let heard = futures_lite::future::block_on(next) == Some(Some(()));
        assert!(heard);
    }
}
