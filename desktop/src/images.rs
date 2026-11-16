// Images a tab mentions, decoded by kennel itself, kept in memory and freed
// again. GPUI's own img(path) loader keeps every image it ever loaded, so
// this decodes on a background thread into a RenderImage, at most so big,
// holds a few of them, and takes each one off the GPU when it goes.
//
// A pasted image ("[Image #2]" in a claude tab) is read out of the session's
// transcript a line at a time, keeping only the one asked for. The
// transcript is only ever read.
//
// Full size pictures decode one at a time, and only the newest one the quick
// look asks for: holding right through twenty photos decodes two, not twenty.

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Cursor};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use base64::Engine;
use gpui_kit::{App, AppContext, Global, RenderImage};
use image::{DynamicImage, Frame, ImageDecoder, ImageReader};
use kennel::launch::{self, Hold, Roots};
use serde_json::Value;

// The long side of a hover card's picture, in device pixels, and of the
// quick look's: enough for a 1440 px wide window at 2x, never 50 MB a photo.
const THUMB_SIDE: u32 = 480;
const FULL_SIDE: u32 = 2560;
// How many of each are kept. Full size ones go when the quick look closes.
const THUMBS: usize = 24;
const FULLS: usize = 3;
const FAILED: usize = 8;
// Bigger files are not read at all.
const MAX_FILE: u64 = 64 * 1024 * 1024;
// An SVG is text that can say "draw that a million times"; real ones this
// big are rare, and one hover must not take the memory every tab needs.
const MAX_SVG: u64 = 4 * 1024 * 1024;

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
        hold: Hold,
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
    // An SVG with text in it: kennel draws its shapes but not its words.
    pub no_text: bool,
}

pub type Loaded = Result<Picture, String>;

type Waiter = Box<dyn FnOnce(&mut App)>;

#[derive(Default)]
pub struct Images {
    // Least recently used first.
    done: Vec<(Source, Fit, Loaded)>,
    loading: Vec<(Source, Fit, Vec<Waiter>)>,
    // Pasted images that weren't in the transcript, held only while the
    // card or quick look saying so is up.
    failed: Vec<(Source, Fit, Loaded)>,
    // The full size picture asked for while another one decodes; it starts
    // when that one is done, unless something newer is asked for first.
    wanted: Option<(Source, Vec<Waiter>)>,
    full_running: bool,
    // Goes up each time the quick look closes, so a full size picture that
    // finishes after that is thrown away instead of kept.
    generation: u64,
}

impl Global for Images {}

// The image if it is decoded (or failed to), and marks it as just used.
pub fn get(source: &Source, fit: Fit, cx: &mut App) -> Option<Loaded> {
    let images = cx.default_global::<Images>();
    if let Some((_, _, failed)) = images
        .failed
        .iter()
        .find(|(s, f, _)| s == source && *f == fit)
    {
        return Some(failed.clone());
    }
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
// way; `then` runs once it is in. Never right away: the caller may be in
// the middle of updating the view `then` updates.
pub fn load(source: Source, fit: Fit, cx: &mut App, then: impl FnOnce(&mut App) + 'static) {
    if get(&source, fit, cx).is_some() {
        cx.defer(then);
        return;
    }
    let images = cx.default_global::<Images>();
    if let Some((_, _, waiters)) = images
        .loading
        .iter_mut()
        .find(|(s, f, _)| *s == source && *f == fit)
    {
        waiters.push(Box::new(then));
        if fit == Fit::Full {
            // Stepped back to the one decoding: nothing else is wanted.
            images.wanted = None;
        }
        return;
    }
    if fit == Fit::Thumb {
        start(source, fit, vec![Box::new(then)], cx);
        return;
    }
    match &mut images.wanted {
        Some((wanted, waiters)) if *wanted == source => waiters.push(Box::new(then)),
        _ => images.wanted = Some((source, vec![Box::new(then)])),
    }
    if !images.full_running {
        next_full(cx);
    }
}

// Starts the full size picture last asked for, if any.
fn next_full(cx: &mut App) {
    let images = cx.default_global::<Images>();
    if let Some((source, waiters)) = images.wanted.take() {
        images.full_running = true;
        start(source, Fit::Full, waiters, cx);
    }
}

fn start(source: Source, fit: Fit, waiters: Vec<Waiter>, cx: &mut App) {
    let images = cx.default_global::<Images>();
    let generation = images.generation;
    images.loading.push((source.clone(), fit, waiters));
    cx.spawn(async move |cx| {
        let from = source.clone();
        let loaded = cx
            .background_spawn(async move { read(&from).and_then(|bytes| decode(&bytes, fit)) })
            .await;
        cx.update(|cx| finish(source, fit, generation, loaded, cx));
    })
    .detach();
}

fn finish(source: Source, fit: Fit, generation: u64, loaded: Loaded, cx: &mut App) {
    let images = cx.default_global::<Images>();
    let waiters = match images
        .loading
        .iter()
        .position(|(s, f, _)| *s == source && *f == fit)
    {
        Some(at) => images.loading.remove(at).2,
        None => Vec::new(),
    };
    if fit == Fit::Full {
        images.full_running = false;
        if generation != images.generation {
            // The quick look closed while this decoded.
            free(vec![loaded], cx);
            next_full(cx);
            return;
        }
    }
    let pasted = matches!(source, Source::Pasted { .. });
    if loaded.is_ok() || !pasted {
        images.done.push((source, fit, loaded));
    } else {
        // Not kept: a pasted image claude hasn't saved yet may be there the
        // next time it is asked for. The waiters still hear why.
        images.failed.push((source, fit, loaded));
    }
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
    if images.failed.len() > FAILED {
        // Errors only, nothing on the GPU to free.
        let _ = images.failed.remove(0);
    }
    free(gone, cx);
    for waiter in waiters {
        waiter(cx);
    }
    if fit == Fit::Full {
        next_full(cx);
    }
}

// The full size images go, off the GPU too: the quick look closed. One
// still decoding is thrown away when it finishes.
pub fn release_full(cx: &mut App) {
    let images = cx.default_global::<Images>();
    images.generation += 1;
    images.wanted = None;
    images.loading.retain(|(_, f, _)| *f != Fit::Full);
    let (full, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut images.done)
        .into_iter()
        .partition(|(_, f, _)| *f == Fit::Full);
    images.done = kept;
    images.failed.clear();
    free(full.into_iter().map(|(_, _, l)| l).collect(), cx);
}

// The card or quick look that showed why a pasted image wasn't there went
// away; next time, look again.
pub fn forget_failures(cx: &mut App) {
    if let Some(images) = cx.try_global::<Images>()
        && !images.failed.is_empty()
    {
        cx.global_mut::<Images>().failed.clear();
    }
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
            let size = std::fs::metadata(path).map_err(unreadable)?.len();
            if size > MAX_FILE || (is_svg(path) && size > MAX_SVG) {
                return Err("Too big to preview".into());
            }
            std::fs::read(path).map_err(unreadable)
        }
        Source::Pasted {
            claude,
            session,
            hold,
            n,
        } => {
            let data = pasted_image(transcript(claude, session, hold)?, *n)
                .ok_or("Not in this session's transcript yet")?;
            base64::engine::general_purpose::STANDARD
                .decode(data.trim())
                .map_err(|_| "The image in the transcript is broken".into())
        }
    }
}

fn unreadable(err: std::io::Error) -> String {
    match err.kind() {
        std::io::ErrorKind::NotFound => "The file is gone".into(),
        std::io::ErrorKind::PermissionDenied => "You can't read this file".into(),
        _ => format!("Can't read it: {err}"),
    }
}

fn is_svg(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg") || e.eq_ignore_ascii_case("svgz"))
}

// The session's transcript, newest after any /clear unless `hold` keeps the
// tab on its own (launch::Hold), opened for reading.
fn transcript(claude: &Path, session: &str, hold: &Hold) -> Result<BufReader<File>, String> {
    let roots = Roots {
        claude: claude.to_path_buf(),
        codex: PathBuf::new(),
    };
    let latest = launch::claude_writes(&roots, session, hold);
    let path =
        launch::claude_transcript(&roots, &latest).ok_or("Claude hasn't saved this session yet")?;
    File::open(&path).map(BufReader::new).map_err(unreadable)
}

// The numbers of the images pasted into a session that its transcript has.
// Reads the whole transcript, so it runs in the background.
pub fn pasted_numbers(claude: &Path, session: &str, hold: &Hold) -> HashSet<u32> {
    let mut numbers = HashSet::new();
    if let Ok(reader) = transcript(claude, session, hold) {
        each_pasted(reader, |n, _| {
            numbers.insert(n);
        });
    }
    numbers
}

// The base64 text of image `n` pasted into a session. When a number comes
// back, the newest image has it.
fn pasted_image(reader: impl BufRead, n: u32) -> Option<String> {
    let mut found = None;
    each_pasted(reader, |at, data| {
        if at == n {
            found = Some(data.to_string());
        }
    });
    found
}

// Every image pasted into a claude session, by the number in "[Image #N]",
// as its base64 text, oldest first. A user message's markers pair with its
// image blocks in order; a message whose markers don't add up counts on from
// the last number. One line is in memory at a time.
fn each_pasted(mut reader: impl BufRead, mut found: impl FnMut(u32, &str)) {
    let mut next = 1;
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let Ok(text) = std::str::from_utf8(&line) else {
            continue;
        };
        // Most lines have no image; skip them without parsing.
        if !text.contains("\"image\"") || !text.contains("\"user\"") {
            continue;
        }
        let Ok(entry) = serde_json::from_str::<Value>(text) else {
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
                        data.push(d);
                    }
                }
                _ => {}
            }
        }
        if markers.len() == data.len() {
            next = next.max(markers.iter().max().map_or(next, |m| m + 1));
            for (n, d) in markers.into_iter().zip(data) {
                found(n, d);
            }
        } else {
            for d in data {
                found(next, d);
                next += 1;
            }
        }
    }
}

// Decodes and shrinks to fit `fit`: PNG, JPEG, GIF (its first frame), WebP
// and BMP through the image crate, turned the way the camera said, and SVG
// drawn at the size it will be shown.
pub fn decode(bytes: &[u8], fit: Fit) -> Loaded {
    let format = image::guess_format(bytes);
    if format.is_err() && looks_like_svg(bytes) {
        return svg(bytes, fit.side());
    }
    let broken = |err: image::ImageError| match err {
        image::ImageError::Limits(_) => "Too big to preview".to_string(),
        _ => "The image is broken".to_string(),
    };
    let mut decoder = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| "Not an image kennel can read".to_string())?
        .into_decoder()
        .map_err(|_| "Not an image kennel can read".to_string())?;
    let orientation = decoder.orientation().map_err(broken)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(broken)?;
    image.apply_orientation(orientation);
    let (width, height) = (image.width(), image.height());
    let (w, h) = shrink(width, height, fit.side());
    if (w, h) != (width, height) {
        image = image.thumbnail_exact(w, h);
    }
    let mut pixels = image.into_rgba8();
    // GPUI draws BGRA.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(Picture {
        image: Arc::new(RenderImage::new(vec![Frame::new(pixels)])),
        width,
        height,
        vector: false,
        no_text: false,
    })
}

fn looks_like_svg(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_lowercase();
    head.contains("<svg")
}

fn svg(bytes: &[u8], side: u32) -> Loaded {
    use resvg::{tiny_skia, usvg};
    // Built without fonts, so text is left out; the card says so.
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default())
        .map_err(|_| "Not an SVG kennel can draw".to_string())?;
    let no_text = bytes.windows(5).any(|w| w == b"<text");
    let size = tree.size();
    let (width, height) = (size.width().ceil() as u32, size.height().ceil() as u32);
    // Drawn at the long side asked for, larger or smaller than written.
    let scale = side as f32 / size.width().max(size.height()).max(1.);
    let (w, h) = (
        ((size.width() * scale).round() as u32).max(1),
        ((size.height() * scale).round() as u32).max(1),
    );
    let mut pixmap = tiny_skia::Pixmap::new(w, h).ok_or("The SVG has no size")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let mut data = pixmap.take();
    // Premultiplied RGBA to the straight BGRA GPUI draws.
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        let a = f32::from(pixel[3]) / 255.;
        if a > 0. {
            for c in &mut pixel[..3] {
                *c = (f32::from(*c) / a).round().min(255.) as u8;
            }
        }
    }
    let buffer = image::RgbaImage::from_raw(w, h, data).ok_or("The SVG has no size")?;
    Ok(Picture {
        image: Arc::new(RenderImage::new(vec![Frame::new(buffer)])),
        width,
        height,
        vector: true,
        no_text,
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
    fn big_svgs_are_not_read_and_text_is_noted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("huge.svg");
        std::fs::write(&path, vec![b' '; MAX_SVG as usize + 1]).unwrap();
        assert_eq!(
            read(&Source::file(&path)).unwrap_err(),
            "Too big to preview"
        );
        assert_eq!(
            read(&Source::file(&dir.path().join("gone.png"))).unwrap_err(),
            "The file is gone"
        );
        let labeled = br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><text>hi</text><rect width="20" height="10"/></svg>"#;
        assert!(decode(labeled, Fit::Thumb).unwrap().no_text);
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
        let image = |n| pasted_image(Cursor::new(transcript.as_bytes()), n);
        assert_eq!(image(1).as_deref(), Some("AAA"));
        assert_eq!(image(2).as_deref(), Some("BBB"));
        assert_eq!(image(3).as_deref(), Some("CCC"));
        assert_eq!(image(4).as_deref(), Some("DDD"));
        assert_eq!(image(5), None);
        assert_eq!(image(9), None);
    }

    #[test]
    fn a_number_used_again_means_the_newest_image() {
        let transcript = [
            user(serde_json::json!([image_block("OLD"), {"type": "text", "text": "[Image #1]"}])),
            user(serde_json::json!([image_block("NEW"), {"type": "text", "text": "[Image #1] again"}])),
        ]
        .join("\n");
        assert_eq!(
            pasted_image(Cursor::new(transcript.as_bytes()), 1).as_deref(),
            Some("NEW")
        );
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
            hold: Hold::default(),
            n: 1,
        };
        let picture = read(&source).and_then(|b| decode(&b, Fit::Full)).unwrap();
        assert_eq!((picture.width, picture.height), (8, 8));
        let missing = Source::Pasted {
            claude: claude.clone(),
            session: id.into(),
            hold: Hold::default(),
            n: 2,
        };
        assert_eq!(
            read(&missing).unwrap_err(),
            "Not in this session's transcript yet"
        );
        assert_eq!(
            pasted_numbers(&claude, id, &Hold::default()),
            HashSet::from([1])
        );
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            before
        );
    }
}
