// Images a tab mentions, decoded by kennel itself, kept in memory and freed
// again. GPUI's own img(path) loader keeps every image it ever loaded, so
// this decodes on a background thread into a RenderImage, at most so big,
// holds a few of them, and takes each one off the GPU when it goes.
//
// A pasted image ("[Image #2]" in a claude tab) is read out of the session's
// transcript, base64 and all, in memory. The transcript is only ever read.

use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use base64::Engine;
use gpui_kit::{App, AppContext, Global, RenderImage};
use image::{DynamicImage, Frame, ImageDecoder, ImageReader};
use kennel::launch::{self, Roots};
use serde_json::Value;

// The long side of a hover card's picture, in device pixels, and of the
// quick look's: enough for a 1440 px wide window at 2x, never 50 MB a photo.
const THUMB_SIDE: u32 = 480;
const FULL_SIDE: u32 = 2560;
// How many of each are kept. Full size ones go when the quick look closes.
const THUMBS: usize = 24;
const FULLS: usize = 3;
// Bigger files are not read at all.
const MAX_FILE: u64 = 64 * 1024 * 1024;
// Transcripts with pasted images in them run large; past this, give up.
const MAX_TRANSCRIPT: u64 = 512 * 1024 * 1024;

// Where an image comes from. A file's modified time is part of it, so an
// image the agent wrote again is decoded again.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    File {
        path: PathBuf,
        modified: Option<SystemTime>,
    },
    Pasted {
        claude: PathBuf,
        session: String,
        n: u32,
    },
}

impl Source {
    pub fn file(path: &Path) -> Source {
        Source::File {
            path: path.to_path_buf(),
            modified: std::fs::metadata(path).and_then(|m| m.modified()).ok(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fit {
    Thumb,
    Full,
}

impl Fit {
    fn side(self) -> u32 {
        match self {
            Fit::Thumb => THUMB_SIDE,
            Fit::Full => FULL_SIDE,
        }
    }
}

// A decoded image and the size it really is. A vector one (SVG) can be
// shown larger than that without going soft.
#[derive(Clone, Debug)]
pub struct Picture {
    pub image: Arc<RenderImage>,
    pub width: u32,
    pub height: u32,
    pub vector: bool,
}

pub type Loaded = Result<Picture, String>;

type Waiter = Box<dyn FnOnce(&mut App)>;

#[derive(Default)]
pub struct Images {
    // Least recently used first.
    done: Vec<(Source, Fit, Loaded)>,
    loading: Vec<(Source, Fit, Vec<Waiter>)>,
}

impl Global for Images {}

// The image if it is decoded (or failed to), and marks it as just used.
pub fn get(source: &Source, fit: Fit, cx: &mut App) -> Option<Loaded> {
    let images = cx.default_global::<Images>();
    let at = images
        .done
        .iter()
        .position(|(s, f, _)| s == source && *f == fit)?;
    let entry = images.done.remove(at);
    let loaded = entry.2.clone();
    images.done.push(entry);
    Some(loaded)
}

// Decodes the image in the background unless it is already there or on its
// way; `then` runs once it is in.
pub fn load(source: Source, fit: Fit, cx: &mut App, then: impl FnOnce(&mut App) + 'static) {
    if get(&source, fit, cx).is_some() {
        then(cx);
        return;
    }
    let images = cx.default_global::<Images>();
    if let Some((_, _, waiters)) = images
        .loading
        .iter_mut()
        .find(|(s, f, _)| *s == source && *f == fit)
    {
        waiters.push(Box::new(then));
        return;
    }
    images
        .loading
        .push((source.clone(), fit, vec![Box::new(then)]));
    cx.spawn(async move |cx| {
        let from = source.clone();
        let loaded = cx
            .background_spawn(async move { read(&from).and_then(|bytes| decode(&bytes, fit)) })
            .await;
        cx.update(|cx| finish(source, fit, loaded, cx));
    })
    .detach();
}

fn finish(source: Source, fit: Fit, loaded: Loaded, cx: &mut App) {
    let images = cx.default_global::<Images>();
    let waiters = match images
        .loading
        .iter()
        .position(|(s, f, _)| *s == source && *f == fit)
    {
        Some(at) => images.loading.remove(at).2,
        None => Vec::new(),
    };
    images.done.push((source, fit, loaded));
    let limit = |f: Fit| if f == Fit::Thumb { THUMBS } else { FULLS };
    let mut gone = Vec::new();
    for f in [Fit::Thumb, Fit::Full] {
        let held = images.done.iter().filter(|(_, x, _)| *x == f).count();
        for _ in limit(f)..held {
            if let Some(at) = images.done.iter().position(|(_, x, _)| *x == f) {
                gone.push(images.done.remove(at).2);
            }
        }
    }
    free(gone, cx);
    for waiter in waiters {
        waiter(cx);
    }
}

// The full size images go, off the GPU too: the quick look closed.
pub fn release_full(cx: &mut App) {
    let images = cx.default_global::<Images>();
    let (full, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut images.done)
        .into_iter()
        .partition(|(_, f, _)| *f == Fit::Full);
    images.done = kept;
    free(full.into_iter().map(|(_, _, l)| l).collect(), cx);
}

fn free(gone: Vec<Loaded>, cx: &mut App) {
    for picture in gone.into_iter().flatten() {
        cx.drop_image(picture.image, None);
    }
}

// The encoded bytes of an image, from its file or the transcript.
fn read(source: &Source) -> Result<Vec<u8>, String> {
    match source {
        Source::File { path, .. } => {
            let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
            if size > MAX_FILE {
                return Err("too big to preview".into());
            }
            std::fs::read(path).map_err(|e| e.to_string())
        }
        Source::Pasted { claude, session, n } => pasted_bytes(claude, session, *n),
    }
}

fn pasted_bytes(claude: &Path, session: &str, n: u32) -> Result<Vec<u8>, String> {
    let roots = Roots {
        claude: claude.to_path_buf(),
        codex: PathBuf::new(),
    };
    let latest = launch::claude_latest(&roots, session);
    let path =
        launch::claude_transcript(&roots, &latest).ok_or("claude hasn't saved this session yet")?;
    let size = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
    if size > MAX_TRANSCRIPT {
        return Err("the transcript is too big to look through".into());
    }
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let data = pasted_images(&text)
        .remove(&n)
        .ok_or("claude saves a pasted image once you send the message")?;
    base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .map_err(|e| format!("the image in the transcript is broken: {e}"))
}

// The images pasted into a claude session, by the number in "[Image #N]",
// as their base64 text. A user message's markers pair with its image
// blocks in order; a message whose markers don't add up counts on from the
// last number. When a number comes back, the newest image has it.
pub fn pasted_images(transcript: &str) -> HashMap<u32, String> {
    let mut images = HashMap::new();
    let mut next = 1;
    for line in transcript.lines() {
        // Most lines have no image; skip them without parsing.
        if !line.contains("\"image\"") || !line.contains("\"user\"") {
            continue;
        }
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if entry["type"] != "user" {
            continue;
        }
        let Some(blocks) = entry["message"]["content"].as_array() else {
            continue;
        };
        let mut markers = Vec::new();
        let mut data = Vec::new();
        for block in blocks {
            match block["type"].as_str() {
                Some("text") => {
                    let text: Vec<char> = block["text"].as_str().unwrap_or("").chars().collect();
                    for found in kennel::file_links::find(&text) {
                        if let kennel::file_links::Spot::Pasted(n) = found.spot {
                            markers.push(n);
                        }
                    }
                }
                Some("image") if block["source"]["type"] == "base64" => {
                    if let Some(d) = block["source"]["data"].as_str() {
                        data.push(d.to_string());
                    }
                }
                _ => {}
            }
        }
        if markers.len() == data.len() {
            next = next.max(markers.iter().max().map_or(next, |m| m + 1));
            images.extend(markers.into_iter().zip(data));
        } else {
            for d in data {
                images.insert(next, d);
                next += 1;
            }
        }
    }
    images
}

// Decodes and shrinks to fit `fit`: PNG, JPEG, GIF (its first frame), WebP
// and BMP through the image crate, turned the way the camera said, and SVG
// drawn at the size it will be shown.
pub fn decode(bytes: &[u8], fit: Fit) -> Loaded {
    let format = image::guess_format(bytes);
    if format.is_err() && looks_like_svg(bytes) {
        return svg(bytes, fit.side());
    }
    let mut decoder = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .into_decoder()
        .map_err(|_| "not an image kennel can read".to_string())?;
    let orientation = decoder.orientation().map_err(|e| e.to_string())?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    image.apply_orientation(orientation);
    let (width, height) = (image.width(), image.height());
    let (w, h) = shrink(width, height, fit.side());
    if (w, h) != (width, height) {
        image = image.thumbnail_exact(w, h);
    }
    let mut pixels = image.into_rgba8();
    // GPUI draws BGRA.
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Ok(Picture {
        image: Arc::new(RenderImage::new(vec![Frame::new(pixels)])),
        width,
        height,
        vector: false,
    })
}

fn looks_like_svg(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_lowercase();
    head.contains("<svg")
}

fn svg(bytes: &[u8], side: u32) -> Loaded {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default())
        .map_err(|e| format!("not an svg kennel can draw: {e}"))?;
    let size = tree.size();
    let (width, height) = (size.width().ceil() as u32, size.height().ceil() as u32);
    // Drawn at the long side asked for, larger or smaller than written.
    let scale = side as f32 / size.width().max(size.height()).max(1.);
    let (w, h) = (
        ((size.width() * scale).round() as u32).max(1),
        ((size.height() * scale).round() as u32).max(1),
    );
    let mut pixmap = tiny_skia::Pixmap::new(w, h).ok_or("the svg has no size")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let mut data = pixmap.take();
    // Premultiplied RGBA to the straight BGRA GPUI draws.
    for pixel in data.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        let a = f32::from(pixel[3]) / 255.;
        if a > 0. {
            for c in &mut pixel[..3] {
                *c = (f32::from(*c) / a).round().min(255.) as u8;
            }
        }
    }
    let buffer = image::RgbaImage::from_raw(w, h, data).ok_or("the svg has no size")?;
    Ok(Picture {
        image: Arc::new(RenderImage::new(vec![Frame::new(buffer)])),
        width,
        height,
        vector: true,
    })
}

// The size that fits in `side` by `side` keeping the shape; never larger.
fn shrink(width: u32, height: u32, side: u32) -> (u32, u32) {
    let long = width.max(height);
    if long <= side {
        return (width, height);
    }
    let scale = f64::from(side) / f64::from(long);
    let w = (f64::from(width) * scale).round().max(1.) as u32;
    let h = (f64::from(height) * scale).round().max(1.) as u32;
    (w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbaImage::from_pixel(width, height, image::Rgba([255, 0, 0, 255]))
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        bytes
    }

    #[test]
    fn big_images_shrink_and_keep_their_real_size() {
        let picture = decode(&png(1200, 600), Fit::Thumb).unwrap();
        assert_eq!((picture.width, picture.height), (1200, 600));
        let drawn = picture.image.size(0);
        assert_eq!((drawn.width.0, drawn.height.0), (480, 240));
        // Red, in GPUI's BGRA.
        assert_eq!(&picture.image.as_bytes(0).unwrap()[..4], &[0, 0, 255, 255]);

        let small = decode(&png(40, 30), Fit::Full).unwrap();
        assert_eq!(small.image.size(0).width.0, 40);
    }

    #[test]
    fn svgs_are_drawn_at_the_size_asked_for() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="blue"/></svg>"#;
        let picture = decode(svg, Fit::Thumb).unwrap();
        assert_eq!((picture.width, picture.height), (20, 10));
        let drawn = picture.image.size(0);
        assert_eq!((drawn.width.0, drawn.height.0), (480, 240));
        assert_eq!(&picture.image.as_bytes(0).unwrap()[..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn junk_is_an_error_not_a_panic() {
        assert!(decode(b"not an image at all", Fit::Thumb).is_err());
        assert!(decode(&png(10, 10)[..40], Fit::Thumb).is_err());
    }

    #[test]
    fn shrinking_keeps_the_shape() {
        assert_eq!(shrink(4000, 3000, 2560), (2560, 1920));
        assert_eq!(shrink(100, 5000, 480), (10, 480));
        assert_eq!(shrink(300, 200, 480), (300, 200));
        assert_eq!(shrink(10000, 1, 480), (480, 1));
    }

    fn user(content: Value) -> String {
        serde_json::json!({"type": "user", "message": {"role": "user", "content": content}})
            .to_string()
    }

    fn image_block(data: &str) -> Value {
        serde_json::json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": data}})
    }

    #[test]
    fn pasted_images_pair_with_their_markers() {
        let transcript = [
            user(serde_json::json!([
                image_block("AAA"),
                image_block("BBB"),
                {"type": "text", "text": "compare [Image #1] with [Image #2]"}
            ])),
            serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "[Image #9]"}]}}).to_string(),
            // A tool's image is not a pasted one.
            user(serde_json::json!([
                {"type": "tool_result", "content": [image_block("TOOL")]}
            ])),
            user(serde_json::json!([image_block("CCC"), {"type": "text", "text": "and [Image #3]"}])),
            // No markers: counts on from the last.
            user(serde_json::json!([image_block("DDD")])),
        ]
        .join("\n");
        let images = pasted_images(&transcript);
        assert_eq!(images.len(), 4);
        assert_eq!(images[&1], "AAA");
        assert_eq!(images[&2], "BBB");
        assert_eq!(images[&3], "CCC");
        assert_eq!(images[&4], "DDD");
    }

    #[test]
    fn a_number_used_again_means_the_newest_image() {
        let transcript = [
            user(serde_json::json!([image_block("OLD"), {"type": "text", "text": "[Image #1]"}])),
            user(serde_json::json!([image_block("NEW"), {"type": "text", "text": "[Image #1] again"}])),
        ]
        .join("\n");
        assert_eq!(pasted_images(&transcript)[&1], "NEW");
    }

    #[test]
    fn pasted_images_come_out_of_the_transcript_read_only() {
        let home = tempfile::tempdir().unwrap();
        let claude = home.path().join(".claude");
        let id = "0b5ad4b1-3b8c-4c39-9a51-2f0d1c3e4f50";
        let project = claude.join("projects/-w-app");
        std::fs::create_dir_all(&project).unwrap();
        let data = base64::engine::general_purpose::STANDARD.encode(png(8, 8));
        let line =
            user(serde_json::json!([image_block(&data), {"type": "text", "text": "[Image #1]"}]));
        let path = project.join(format!("{id}.jsonl"));
        std::fs::write(&path, format!("{line}\n")).unwrap();
        let before = std::fs::metadata(&path).unwrap().modified().unwrap();

        let source = Source::Pasted {
            claude: claude.clone(),
            session: id.into(),
            n: 1,
        };
        let picture = read(&source).and_then(|b| decode(&b, Fit::Full)).unwrap();
        assert_eq!((picture.width, picture.height), (8, 8));
        let missing = Source::Pasted {
            claude,
            session: id.into(),
            n: 2,
        };
        assert!(read(&missing).unwrap_err().contains("once you send"));
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            before
        );
    }
}
