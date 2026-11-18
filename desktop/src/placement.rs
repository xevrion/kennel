//! Where the window opens: where it was when kennel last saved it, on the
//! display it was on, when that display is still connected and the window's
//! header would still be on it; else in the middle of the main display, or
//! at its top left on X11, whose one display spans every monitor. The same
//! rules on every system. Each one's `window_options`
//! (platform/*/window.rs) opens the window where this says; a Wayland
//! compositor places windows itself and leaves out the place.
//!
//! A window's place and a display's visible area come from GPUI in the same
//! coordinates on each system (a Mac's from the display's top left, the
//! others' from the desktop's), so they are compared as they are.

use gpui_kit::{
    App, Bounds, DisplayId, Pixels, Point, Size, Window, WindowBounds, point, px, size,
};

use crate::prefs::{Prefs, WindowShown};

// No window is opened smaller than this.
pub fn min_size() -> Size<Pixels> {
    size(px(640.), px(400.))
}

// How much of the header has to be on a display for the window to open
// there: enough of it to grab and drag back.
const GRIP: Size<f32> = Size {
    width: 80.,
    height: 20.,
};

// What kennel keeps of the window between runs (desktop.json's window_*).
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub size: Size<Pixels>,
    pub origin: Option<Point<Pixels>>,
    pub display: Option<String>,
    pub shown: WindowShown,
}

impl Saved {
    pub fn from_prefs(prefs: &Prefs) -> Saved {
        Saved {
            size: size(px(prefs.window_width), px(prefs.window_height)),
            origin: match (prefs.window_x, prefs.window_y) {
                (Some(x), Some(y)) => Some(point(px(x), px(y))),
                _ => None,
            },
            display: prefs.window_display.clone(),
            shown: prefs.window_shown,
        }
    }

    pub fn write_to(&self, prefs: &mut Prefs) {
        prefs.window_width = self.size.width.into();
        prefs.window_height = self.size.height.into();
        prefs.window_x = self.origin.map(|o| o.x.into());
        prefs.window_y = self.origin.map(|o| o.y.into());
        prefs.window_display = self.display.clone();
        prefs.window_shown = self.shown;
    }

    // The window as it is now. Maximized or full screen, the bounds are the
    // ones it goes back to. A window that never was windowed reports empty
    // ones, and then what was kept before stays.
    pub fn of(window: &Window, cx: &App, before: &Saved) -> Saved {
        let (bounds, shown) = match window.window_bounds() {
            WindowBounds::Windowed(b) => (b, WindowShown::Windowed),
            WindowBounds::Maximized(b) => (b, WindowShown::Maximized),
            WindowBounds::Fullscreen(b) => (b, WindowShown::Fullscreen),
        };
        let display = window
            .display(cx)
            .and_then(|d| d.uuid().ok())
            .map(|uuid| uuid.to_string());
        if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
            return Saved {
                shown,
                display: display.or_else(|| before.display.clone()),
                ..before.clone()
            };
        }
        Saved {
            size: bounds.size,
            origin: Some(bounds.origin),
            display,
            shown,
        }
    }
}

// A display as placing a window needs it.
pub struct Screen<Id> {
    pub id: Id,
    pub uuid: Option<String>,
    pub visible: Bounds<Pixels>,
}

// GPUI gives X11's one screen, which spans every monitor, this id.
const SPANS_MONITORS: &str = "00000000-0000-0000-0000-000000000000";

impl<Id> Screen<Id> {
    // Whether this "display" may be several monitors side by side, so its
    // middle can fall in the gap between two of them.
    fn spans_monitors(&self) -> bool {
        self.uuid.as_deref() == Some(SPANS_MONITORS)
    }
}

// Where to open the window, for `window_options`.
pub struct Place {
    pub display: Option<DisplayId>,
    pub bounds: WindowBounds,
}

pub fn place(saved: &Saved, cx: &App) -> Place {
    let screen = |d: &std::rc::Rc<dyn gpui_kit::PlatformDisplay>| Screen {
        id: d.id(),
        uuid: d.uuid().ok().map(|uuid| uuid.to_string()),
        visible: d.visible_bounds(),
    };
    let screens: Vec<_> = cx.displays().iter().map(screen).collect();
    let main = cx.primary_display().map(|d| screen(&d));
    let (display, bounds) = pick(saved, &screens, main.as_ref());
    Place {
        display,
        bounds: match saved.shown {
            WindowShown::Windowed => WindowBounds::Windowed(bounds),
            WindowShown::Maximized => WindowBounds::Maximized(bounds),
            WindowShown::Fullscreen => WindowBounds::Fullscreen(bounds),
        },
    }
}

// The display and bounds to open on: the saved place on the saved display
// when it is connected and enough of the header lands on it, else the
// middle of the main display. With no display known, the top left, and on
// one that spans every monitor (X11), the top left of what's visible, which
// is on one monitor.
fn pick<Id: Copy>(
    saved: &Saved,
    screens: &[Screen<Id>],
    main: Option<&Screen<Id>>,
) -> (Option<Id>, Bounds<Pixels>) {
    let size = saved.size.max(&min_size());
    let was_on = saved
        .display
        .as_ref()
        .and_then(|uuid| screens.iter().find(|s| s.uuid.as_ref() == Some(uuid)));
    if let (Some(screen), Some(origin)) = (was_on, saved.origin) {
        let bounds = Bounds { origin, size };
        if can_grab(bounds, screen.visible) {
            return (Some(screen.id), bounds);
        }
    }
    match main {
        Some(main) if main.spans_monitors() => (
            Some(main.id),
            Bounds {
                origin: main.visible.origin,
                size,
            },
        ),
        Some(main) => (Some(main.id), centered(size, main.visible)),
        None => (
            None,
            Bounds {
                origin: point(px(0.), px(0.)),
                size,
            },
        ),
    }
}

// Whether enough of the window's header is in `visible` to drag it by.
fn can_grab(window: Bounds<Pixels>, visible: Bounds<Pixels>) -> bool {
    let header = Bounds {
        origin: window.origin,
        size: size(window.size.width, px(40.)),
    };
    let on = header.intersect(&visible);
    on.size.width >= px(GRIP.width) && on.size.height >= px(GRIP.height)
}

// In the middle of `visible`, or at its top left when it doesn't fit.
fn centered(size: Size<Pixels>, visible: Bounds<Pixels>) -> Bounds<Pixels> {
    let room = |have: Pixels, need: Pixels| (have - need).max(px(0.)) / 2.;
    Bounds {
        origin: point(
            visible.origin.x + room(visible.size.width, size.width),
            visible.origin.y + room(visible.size.height, size.height),
        ),
        size,
    }
}

// Where the mini window was (desktop.json's mini_*). Its size is its own
// (ui/mini.rs), so only the place is kept.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MiniSaved {
    pub origin: Option<Point<Pixels>>,
    pub display: Option<String>,
}

impl MiniSaved {
    pub fn from_prefs(prefs: &Prefs) -> MiniSaved {
        MiniSaved {
            origin: match (prefs.mini_x, prefs.mini_y) {
                (Some(x), Some(y)) => Some(point(px(x), px(y))),
                _ => None,
            },
            display: prefs.mini_display.clone(),
        }
    }

    pub fn write_to(&self, prefs: &mut Prefs) {
        prefs.mini_x = self.origin.map(|o| o.x.into());
        prefs.mini_y = self.origin.map(|o| o.y.into());
        prefs.mini_display = self.display.clone();
    }

    // The window as it is now; one that reports no size yet keeps what was
    // kept before.
    pub fn of(window: &Window, cx: &App, before: &MiniSaved) -> MiniSaved {
        let bounds = window.bounds();
        if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
            return before.clone();
        }
        MiniSaved {
            origin: Some(bounds.origin),
            display: window
                .display(cx)
                .and_then(|d| d.uuid().ok())
                .map(|uuid| uuid.to_string())
                .or_else(|| before.display.clone()),
        }
    }
}

// How far the mini window keeps from the display's edges when it opens in
// its corner, in screen pixels.
const MINI_MARGIN: f32 = 16.;

pub fn mini_place(saved: &MiniSaved, size: Size<Pixels>, cx: &App) -> Place {
    let screen = |d: &std::rc::Rc<dyn gpui_kit::PlatformDisplay>| Screen {
        id: d.id(),
        uuid: d.uuid().ok().map(|uuid| uuid.to_string()),
        visible: d.visible_bounds(),
    };
    let screens: Vec<_> = cx.displays().iter().map(screen).collect();
    let main = cx.primary_display().map(|d| screen(&d));
    let (display, bounds) = mini_pick(saved, size, &screens, main.as_ref());
    Place {
        display,
        bounds: WindowBounds::Windowed(bounds),
    }
}

// The saved place on the saved display when that is connected and enough of
// the window is on it to grab, else the top right of the main display, out
// of the way of most windows' own buttons on the left. On X11's one screen
// that spans every monitor the top right can fall past the last monitor, so
// there it is the top left.
fn mini_pick<Id: Copy>(
    saved: &MiniSaved,
    size: Size<Pixels>,
    screens: &[Screen<Id>],
    main: Option<&Screen<Id>>,
) -> (Option<Id>, Bounds<Pixels>) {
    let was_on = saved
        .display
        .as_ref()
        .and_then(|uuid| screens.iter().find(|s| s.uuid.as_ref() == Some(uuid)));
    if let (Some(screen), Some(origin)) = (was_on, saved.origin) {
        let bounds = Bounds { origin, size };
        if can_grab(bounds, screen.visible) {
            return (Some(screen.id), bounds);
        }
    }
    let margin = px(MINI_MARGIN);
    match main {
        Some(main) if main.spans_monitors() => (
            Some(main.id),
            Bounds {
                origin: main.visible.origin + point(margin, margin),
                size,
            },
        ),
        Some(main) => {
            let visible = main.visible;
            let x = visible.origin.x + (visible.size.width - size.width - margin).max(px(0.));
            (
                Some(main.id),
                Bounds {
                    origin: point(x, visible.origin.y + margin),
                    size,
                },
            )
        }
        None => (
            None,
            Bounds {
                origin: point(margin, margin),
                size,
            },
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds {
            origin: point(px(x), px(y)),
            size: size(px(w), px(h)),
        }
    }

    fn screen(id: u32, uuid: &str, visible: Bounds<Pixels>) -> Screen<u32> {
        Screen {
            id,
            uuid: Some(uuid.into()),
            visible,
        }
    }

    fn saved(x: f32, y: f32, display: &str) -> Saved {
        Saved {
            size: size(px(1000.), px(700.)),
            origin: Some(point(px(x), px(y))),
            display: Some(display.into()),
            shown: WindowShown::Windowed,
        }
    }

    #[test]
    fn the_window_opens_where_it_was_on_the_display_it_was_on() {
        let laptop = screen(1, "laptop", rect(0., 25., 1512., 920.));
        let side = screen(2, "side", rect(1512., 0., 2560., 1440.));
        let screens = [laptop, side];
        let main = &screens[0];
        let (display, bounds) = pick(&saved(1800., 200., "side"), &screens, Some(main));
        assert_eq!(display, Some(2));
        assert_eq!(bounds, rect(1800., 200., 1000., 700.));
        let (display, bounds) = pick(&saved(300., 120., "laptop"), &screens, Some(main));
        assert_eq!(display, Some(1));
        assert_eq!(bounds.origin, point(px(300.), px(120.)));
    }

    #[test]
    fn a_window_whose_display_is_gone_opens_in_the_middle_of_the_main_one() {
        let screens = [screen(1, "laptop", rect(0., 25., 1512., 920.))];
        let (display, bounds) = pick(&saved(1800., 200., "side"), &screens, Some(&screens[0]));
        assert_eq!(display, Some(1));
        assert_eq!(bounds, rect(256., 135., 1000., 700.));
    }

    #[test]
    fn a_window_off_its_display_opens_in_the_middle_of_the_main_one() {
        let screens = [screen(1, "laptop", rect(0., 25., 1512., 920.))];
        let main = Some(&screens[0]);
        // Past the right edge, and with only 40 px of the header left on it.
        for (x, y) in [(1600., 100.), (1472., 100.), (100., -60.), (100., 940.)] {
            let (_, bounds) = pick(&saved(x, y, "laptop"), &screens, main);
            assert_eq!(bounds.origin, point(px(256.), px(135.)), "at {x}, {y}");
        }
        // Mostly off to the left, but a good piece of the header still on.
        let (_, bounds) = pick(&saved(-800., 100., "laptop"), &screens, main);
        assert_eq!(bounds.origin, point(px(-800.), px(100.)));
    }

    #[test]
    fn a_file_from_before_places_kept_opens_in_the_middle() {
        let screens = [screen(1, "laptop", rect(0., 25., 1512., 920.))];
        let old = Saved::from_prefs(&Prefs::default());
        assert_eq!(old.origin, None);
        let (display, bounds) = pick(&old, &screens, Some(&screens[0]));
        assert_eq!(display, Some(1));
        // 1280 by 800, the default size, in the middle of what's visible.
        assert_eq!(bounds, rect(116., 85., 1280., 800.));
    }

    #[test]
    fn a_window_bigger_than_the_display_opens_at_its_top_left_and_never_below_the_minimum() {
        let screens = [screen(1, "small", rect(0., 0., 800., 600.))];
        let mut big = saved(0., 0., "gone");
        big.size = size(px(1400.), px(900.));
        let (_, bounds) = pick(&big, &screens, Some(&screens[0]));
        assert_eq!(bounds, rect(0., 0., 1400., 900.));
        let mut tiny = saved(10., 10., "small");
        tiny.size = size(px(100.), px(50.));
        assert_eq!(pick(&tiny, &screens, None).1.size, min_size());
    }

    #[test]
    fn on_x11_with_several_monitors_the_window_opens_at_the_top_left() {
        let desktop = screen(0, SPANS_MONITORS, rect(0., 0., 3840., 1080.));
        let screens = [desktop];
        let main = Some(&screens[0]);
        let old = Saved::from_prefs(&Prefs::default());
        let (display, bounds) = pick(&old, &screens, main);
        assert_eq!(display, Some(0));
        assert_eq!(bounds, rect(0., 0., 1280., 800.));
        // A saved place that's off the screen goes back there too.
        let (_, bounds) = pick(&saved(5000., 100., SPANS_MONITORS), &screens, main);
        assert_eq!(bounds.origin, point(px(0.), px(0.)));
        // And one that's on it is kept.
        let (_, bounds) = pick(&saved(2200., 90., SPANS_MONITORS), &screens, main);
        assert_eq!(bounds.origin, point(px(2200.), px(90.)));
    }

    #[test]
    fn the_place_and_state_round_trip_through_the_settings_file() {
        let kept = Saved {
            size: size(px(1100.), px(720.)),
            origin: Some(point(px(-300.), px(48.))),
            display: Some("37D8832A-2D66-02CA-B9F7-8F30A301B230".into()),
            shown: WindowShown::Fullscreen,
        };
        let mut prefs = Prefs::default();
        kept.write_to(&mut prefs);
        let text = serde_json::to_string(&prefs).unwrap();
        let back: Prefs = serde_json::from_str(&text).unwrap();
        assert_eq!(Saved::from_prefs(&back), kept);
        // A file from before kennel kept the place loads as it did.
        let old: Prefs =
            serde_json::from_str(r#"{"window_width": 900, "window_height": 600}"#).unwrap();
        let old = Saved::from_prefs(&old);
        assert_eq!(old.size, size(px(900.), px(600.)));
        assert_eq!(
            (old.origin, old.display, old.shown),
            (None, None, WindowShown::Windowed)
        );
    }

    fn mini(x: f32, y: f32, display: &str) -> MiniSaved {
        MiniSaved {
            origin: Some(point(px(x), px(y))),
            display: Some(display.into()),
        }
    }

    fn mini_size() -> Size<Pixels> {
        size(px(300.), px(260.))
    }

    #[test]
    fn the_mini_window_opens_where_it_was_else_at_the_top_right_of_the_main_display() {
        let laptop = screen(1, "laptop", rect(0., 25., 1512., 920.));
        let side = screen(2, "side", rect(1512., 0., 2560., 1440.));
        let screens = [laptop, side];
        let main = Some(&screens[0]);
        let (display, bounds) = mini_pick(&mini(3700., 20., "side"), mini_size(), &screens, main);
        assert_eq!((display, bounds), (Some(2), rect(3700., 20., 300., 260.)));
        // Never saved: the main display's top right, 16 px in.
        let (display, bounds) = mini_pick(&MiniSaved::default(), mini_size(), &screens, main);
        assert_eq!((display, bounds), (Some(1), rect(1196., 41., 300., 260.)));
        // Its display unplugged, or its place off the one it was on.
        let (display, bounds) = mini_pick(&mini(3700., 20., "gone"), mini_size(), &screens, main);
        assert_eq!(
            (display, bounds.origin),
            (Some(1), point(px(1196.), px(41.)))
        );
        let (_, bounds) = mini_pick(&mini(1500., 400., "laptop"), mini_size(), &screens, main);
        assert_eq!(bounds.origin, point(px(1196.), px(41.)));
        // A display narrower than the window: its left edge.
        let tiny = [screen(1, "tiny", rect(0., 0., 200., 600.))];
        let (_, bounds) = mini_pick(&MiniSaved::default(), mini_size(), &tiny, Some(&tiny[0]));
        assert_eq!(bounds.origin, point(px(0.), px(16.)));
    }

    #[test]
    fn on_x11_with_several_monitors_the_mini_window_opens_at_the_top_left() {
        let screens = [screen(0, SPANS_MONITORS, rect(0., 0., 3840., 1080.))];
        let (display, bounds) = mini_pick(
            &MiniSaved::default(),
            mini_size(),
            &screens,
            Some(&screens[0]),
        );
        assert_eq!((display, bounds), (Some(0), rect(16., 16., 300., 260.)));
        // With no display known at all it still opens on screen.
        let (display, bounds) = mini_pick::<u32>(&MiniSaved::default(), mini_size(), &[], None);
        assert_eq!((display, bounds.origin), (None, point(px(16.), px(16.))));
    }

    #[test]
    fn the_mini_windows_place_round_trips_through_the_settings_file() {
        let kept = mini(-300., 48., "37D8832A-2D66-02CA-B9F7-8F30A301B230");
        let mut prefs = Prefs::default();
        kept.write_to(&mut prefs);
        let text = serde_json::to_string(&prefs).unwrap();
        let back: Prefs = serde_json::from_str(&text).unwrap();
        assert_eq!(MiniSaved::from_prefs(&back), kept);
        assert_eq!(
            MiniSaved::from_prefs(&Prefs::default()),
            MiniSaved::default()
        );
    }
}
