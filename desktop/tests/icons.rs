// The app icon's files: what install.sh, the packages and the welcome
// screen expect to find in desktop/assets.

use std::fs;
use std::path::{Path, PathBuf};

// Every size scripts/icons.sh renders and the packages install.
const SIZES: [u32; 9] = [16, 24, 32, 48, 64, 128, 256, 512, 1024];
// The sizes with their own compact drawing.
const SMALL: [u32; 4] = [16, 24, 32, 48];

fn assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("assets")
}

fn read(name: &str) -> String {
    fs::read_to_string(assets().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

// The opening <svg ...> tag.
fn svg_tag(svg: &str) -> &str {
    let start = svg.find("<svg").expect("an <svg> tag");
    let end = start + svg[start..].find('>').expect("the tag's end");
    &svg[start..=end]
}

// A PNG's width and height, from its IHDR chunk.
fn png_size(bytes: &[u8]) -> (u32, u32) {
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "not a PNG");
    assert_eq!(&bytes[12..16], b"IHDR");
    let word = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    (word(16), word(20))
}

#[test]
fn every_png_size_is_there_at_its_size() {
    for size in SIZES {
        let name = format!("kennel-{size}.png");
        let bytes = fs::read(assets().join("icons-png").join(&name))
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(png_size(&bytes), (size, size), "{name}");
    }
}

// The macOS icon's sizes, from kennel-mac.svg, that macos/build.sh packs.
#[test]
fn every_mac_size_is_there_at_its_size() {
    for size in [16, 32, 64, 128, 256, 512, 1024] {
        let name = format!("kennel-{size}.png");
        let bytes = fs::read(assets().join("icons-mac").join(&name))
            .unwrap_or_else(|e| panic!("icons-mac/{name}: {e}"));
        assert_eq!(png_size(&bytes), (size, size), "icons-mac/{name}");
    }
}

#[test]
fn no_png_is_left_over_from_a_size_we_no_longer_make() {
    for entry in fs::read_dir(assets().join("icons-png")).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        let size = name
            .strip_prefix("kennel-")
            .and_then(|rest| rest.strip_suffix(".png"))
            .and_then(|size| size.parse::<u32>().ok());
        assert!(
            size.is_some_and(|size| SIZES.contains(&size)),
            "{name} is not one of {SIZES:?}"
        );
    }
}

// The welcome screen sizes the mark by adding width and height to its svg
// tag; a second width attribute would make the file fail to parse.
#[test]
fn the_master_has_no_size_of_its_own() {
    let svg = read("kennel.svg");
    let tag = svg_tag(&svg);
    assert!(tag.contains(r#"viewBox="0 0 512 512""#), "{tag}");
    assert!(!tag.contains(" width="), "{tag}");
    assert!(!tag.contains(" height="), "{tag}");
}

#[test]
fn each_compact_drawing_is_on_its_own_grid() {
    for size in SMALL {
        let svg = read(&format!("kennel-{size}.svg"));
        let tag = svg_tag(&svg);
        assert!(
            tag.contains(&format!(r#"viewBox="0 0 {size} {size}""#)),
            "kennel-{size}.svg: {tag}"
        );
    }
}

// One color only, so a tray or panel can recolor it to fit its theme.
#[test]
fn the_symbolic_icon_is_one_recolorable_color() {
    let svg = read("kennel-symbolic.svg");
    assert!(svg.contains(r#"fill="currentColor""#));
    assert!(svg.contains("ColorScheme-Text"));
    let colors = svg.matches('#').count();
    assert_eq!(colors, 1, "only the stylesheet's default color");
    assert!(!svg.contains("Gradient"));
}
