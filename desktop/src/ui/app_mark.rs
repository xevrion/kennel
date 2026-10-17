// kennel's own app icon, drawn inside the app (the welcome screen's mark).

use std::sync::{Arc, Mutex};

use gpui_kit::{Image, ImageFormat};

const ICON: &str = include_str!("../../assets/kennel.svg");

// The icon as an image `size` points wide on a screen at `scale`. GPUI
// rasterizes an SVG image at twice the size on its svg tag and draws it with
// linear sampling. Tagging it with exactly the device pixels the mark covers
// makes that a 2:1 downscale, which linear sampling turns into an even
// average of each 2x2 block, at 1x, 1.25x or 2x alike. A bigger ratio, like
// the old 4:1, skips pixels and the dot turns into a bar. One image per size
// is kept for the app's life.
pub(super) fn mark(size: f32, scale: f32) -> Arc<Image> {
    static IMAGES: Mutex<Vec<(u32, Arc<Image>)>> = Mutex::new(Vec::new());
    let raster = device_pixels(size, scale);
    let mut images = IMAGES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, image)) = images.iter().find(|(r, _)| *r == raster) {
        return image.clone();
    }
    let svg = sized(ICON, raster);
    let image = Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()));
    images.push((raster, image.clone()));
    image
}

fn device_pixels(size: f32, scale: f32) -> u32 {
    (size * scale).round().max(1.) as u32
}

// The svg with a width and height on its tag, which the file leaves out.
fn sized(svg: &str, pixels: u32) -> String {
    svg.replacen(
        "<svg ",
        &format!("<svg width=\"{pixels}\" height=\"{pixels}\" "),
        1,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_covers_whole_device_pixels() {
        assert_eq!(device_pixels(40., 1.), 40);
        assert_eq!(device_pixels(40., 2.), 80);
        assert_eq!(device_pixels(40., 1.25), 50);
        assert_eq!(device_pixels(40., 1.33), 53);
        assert_eq!(device_pixels(0., 1.), 1);
    }

    #[test]
    fn the_icon_gets_one_size_on_its_own_tag() {
        let svg = sized(ICON, 80);
        let tag = &svg[svg.find("<svg").unwrap()..];
        let tag = &tag[..=tag.find('>').unwrap()];
        assert_eq!(tag.matches(" width=").count(), 1, "{tag}");
        assert_eq!(tag.matches(" height=").count(), 1, "{tag}");
        assert!(tag.contains(r#"width="80" height="80""#), "{tag}");
        // The comments below the tag mention width too; they stay as they are.
        assert_eq!(svg.len(), ICON.len() + r#"width="80" height="80" "#.len());
    }

    // Each size is rasterized once; asking again hands back the same image.
    #[test]
    fn a_size_is_kept_once_made() {
        let a = mark(40., 1.5);
        let b = mark(40., 1.5);
        assert!(Arc::ptr_eq(&a, &b));
        assert!(!Arc::ptr_eq(&a, &mark(40., 3.)));
    }
}
