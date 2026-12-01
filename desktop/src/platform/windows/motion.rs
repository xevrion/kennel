//! Settings › Accessibility › Visual effects › "Animation effects", which
//! SystemParametersInfo reads as SPI_GETCLIENTAREAANIMATION.

use futures_lite::stream::Boxed;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
};
use windows_sys::core::BOOL;

pub async fn reduced() -> Option<bool> {
    let mut animate: BOOL = 1;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL to the pointer it
    // is given, and reads nothing else.
    let ok = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animate).cast(), 0)
    };
    (ok != 0).then_some(animate == 0)
}

// Windows tells a change only to top-level windows (WM_SETTINGCHANGE), and
// GPUI keeps its own window's messages, so kennel reads the setting again
// whenever its window comes to the front (platform::reread_motion).
pub async fn changes() -> Option<Boxed<()>> {
    None
}
