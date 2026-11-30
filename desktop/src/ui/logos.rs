// The logos of the agents kennel knows, beside the tabs that run them. Where
// each file comes from, and its license, is in assets/logos/THIRD_PARTY.md.

use std::cell::RefCell;
use std::sync::{Arc, OnceLock};

use gpui_kit::{Hsla, Image, ImageFormat, RenderImage, SvgRenderer};
use kennel::agents::{self, Agent};
use kennel::provider::Provider;

use super::color::{ensure, hex};
use super::theme::Tokens;

pub struct Logo {
    // The shape in one color, drawn like kennel's own marks.
    pub mono: &'static str,
    // The logo in its own colors, if it has any, with currentColor where it
    // takes the mark's color.
    pub color: Option<Colored>,
}

pub struct Colored {
    pub svg: &'static str,
    // The colors that meet the background, as the file writes them. Each
    // is moved in lightness, hue and chroma kept, until it stands off every
    // surface by 3:1, the bar for a shape that has to be seen. Colors inside
    // a tile, and a fill inside an outline drawn in currentColor, are left
    // as they are.
    pub inks: &'static [&'static str],
}

macro_rules! mono {
    ($name:literal) => {
        Logo {
            mono: concat!("kennel/logos/", $name, ".svg"),
            color: None,
        }
    };
}

macro_rules! colored {
    ($name:literal, $inks:expr) => {
        Logo {
            mono: concat!("kennel/logos/", $name, ".svg"),
            color: Some(Colored {
                svg: include_str!(concat!("../../assets/logos/", $name, "-color.svg")),
                inks: &$inks,
            }),
        }
    };
}

static CLAUDE: Logo = colored!("claude", ["#D97757"]);
static CODEX: Logo = colored!("codex", ["#B1A7FF", "#7A9DFF", "#3941FF"]);
static OPENCODE: Logo = mono!("opencode");
static GEMINI: Logo = colored!("gemini", ["#08B962", "#3186FF", "#F94543", "#FABC12"]);
static AIDER: Logo = colored!("aider", ["#14B014"]);
static CURSOR: Logo = mono!("cursor");
static COPILOT: Logo = mono!("copilot");
static GROK: Logo = mono!("grok");
static ANTIGRAVITY: Logo = colored!("antigravity", ["#00B95C", "#FBBC04", "#FC413D", "#3186FF"]);
static AMP: Logo = colored!("amp", ["#F34E3F"]);
static FACTORY: Logo = mono!("factory");
static KIMI: Logo = colored!("kimi", ["#1783FF"]);
static KILO: Logo = mono!("kilo");
static CRUSH: Logo = colored!("crush", ["#E03EE2"]);
static QWEN: Logo = colored!("qwen", ["#082dff"]);
static PI: Logo = mono!("pi");
static OMP: Logo = colored!("omp", ["#f97316"]);
static DEVIN: Logo = colored!("devin", ["#0294DE", "#21C19A", "#3969CA"]);
static HERMES: Logo = mono!("hermes");
static GOOSE: Logo = mono!("goose");
static CLINE: Logo = mono!("cline");
static OPENHANDS: Logo = colored!("openhands", []);
static KIRO: Logo = colored!("kiro", ["#9046FF"]);
static CODEWHALE: Logo = mono!("codewhale");
static OPENCLAUDE: Logo = colored!(
    "openclaude",
    ["#ffb15f", "#ff963c", "#ff7a1a", "#e6640a", "#be5008"]
);
static QODER: Logo = colored!("qoder", ["#2ADB5C"]);
static MISTRAL: Logo = colored!(
    "mistral",
    ["#FFD700", "#FFAF00", "#FF8205", "#FA500F", "#E10500"]
);
static COMMAND_CODE: Logo = mono!("commandcode");
static ATLASSIAN: Logo = colored!("atlassian", ["#0052CC"]);

// Shells keep kennel's own mark: there is no one logo for them.
pub fn of_provider(provider: Provider) -> Option<&'static Logo> {
    match provider {
        Provider::Claude => Some(&CLAUDE),
        Provider::Codex => Some(&CODEX),
        Provider::Shell => None,
    }
}

// By a preset's name, or a built-in's command. auggie, maki and fx have no
// logo kennel could carry, so they keep the mark their preset gives them.
fn by_name(name: &str) -> Option<&'static Logo> {
    Some(match name {
        "claude" => &CLAUDE,
        "codex" => &CODEX,
        "opencode" => &OPENCODE,
        "gemini" => &GEMINI,
        "aider" => &AIDER,
        "cursor" => &CURSOR,
        "copilot" => &COPILOT,
        "grok" => &GROK,
        "agy" => &ANTIGRAVITY,
        "amp" => &AMP,
        "droid" => &FACTORY,
        "kimi" => &KIMI,
        "kilo" => &KILO,
        "crush" => &CRUSH,
        "qwen" => &QWEN,
        "pi" => &PI,
        "omp" => &OMP,
        "devin" => &DEVIN,
        "hermes" => &HERMES,
        "goose" => &GOOSE,
        "cline" => &CLINE,
        "openhands" => &OPENHANDS,
        "kiro" => &KIRO,
        "codewhale" => &CODEWHALE,
        "openclaude" => &OPENCLAUDE,
        "qoder" => &QODER,
        "vibe" => &MISTRAL,
        "command-code" => &COMMAND_CODE,
        "rovodev" => &ATLASSIAN,
        _ => return None,
    })
}

// The presets' names, programs and marks, read once: an agent is drawn on
// every frame its row shows.
struct Known {
    name: String,
    program: String,
    mark: Option<String>,
}

fn known() -> &'static [Known] {
    static KNOWN: OnceLock<Vec<Known>> = OnceLock::new();
    KNOWN.get_or_init(|| {
        let presets = agents::presets().into_iter().map(|p| Known {
            program: program(&p.command).unwrap_or_default(),
            name: p.name,
            mark: p.mark,
        });
        let builtins = [Provider::Claude, Provider::Codex].map(|p| Known {
            name: p.label().to_string(),
            program: p.label().to_string(),
            mark: None,
        });
        presets.chain(builtins).collect()
    })
}

// The program a command line runs, by its file's name: `/opt/bin/claude`
// and `C:\bin\claude.exe` both run claude.
fn program(command: &str) -> Option<String> {
    let first = agents::words(command)?.into_iter().next()?;
    let file = first.rsplit(['/', '\\']).next().unwrap_or(&first);
    let file = file.to_ascii_lowercase();
    Some(
        file.strip_suffix(".exe")
            .map_or(file.clone(), str::to_string),
    )
}

// An agent draws the logo of the program it runs, unless you gave it a mark
// of your own. A program whose name is not the agent's own (cursor's
// `agent`, rovodev's `acli`) could be anything, so it counts only for an
// agent of the same name. The name alone counts for nothing: a "gemini"
// that runs claude is claude.
pub fn of_agent(agent: &Agent) -> Option<&'static Logo> {
    let ran = program(&agent.command)?;
    known()
        .iter()
        .filter(|k| k.program == ran)
        .filter(|k| k.program.starts_with(&k.name) || k.name == agent.name)
        .find(|k| agent.mark.is_none() || agent.mark == k.mark)
        .and_then(|k| by_name(&k.name))
}

// What a logo is drawn over: the sidebar, the pane, cards and popovers, and
// the fills of a row on them (open, hovered, picked, waiting on you, the
// lifted row in a list) and of a mark's tile in settings.
fn surfaces(t: &Tokens) -> [Hsla; 13] {
    let (chrome, pane, raised, overlay) = (t.bg_chrome, t.bg_pane, t.raised, t.overlay);
    [
        chrome,
        pane,
        raised,
        overlay,
        chrome.blend(t.selected),
        chrome.blend(t.selected_hover),
        chrome.blend(t.picked),
        chrome.blend(t.hover),
        chrome.blend(t.warn_wash),
        raised.blend(t.selected),
        overlay.blend(t.selected),
        pane.blend(t.selected),
        overlay.blend(t.fill_rest),
    ]
}

// An ink as the theme draws it: the brand's own color wherever that already
// shows, a shade lighter or darker where it wouldn't.
pub fn ink(written: &str, t: &Tokens) -> Hsla {
    let rgb = u32::from_str_radix(written.trim_start_matches('#'), 16).unwrap_or(0);
    ensure(hex(rgb), &surfaces(t), 3., t.dark)
}

// A logo in its colors as an image: which file, how many device pixels
// across, and the tint its currentColor takes. The theme is the cache's.
type Key = (usize, u32, u32);

// The images made for the theme on screen, and the ones asked for and not
// made yet. A new theme starts it afresh, so walking the gallery keeps one
// theme's worth; and it never holds more than MOST. Kept on the thread that
// draws the windows, which asks for them and keeps them.
struct Cache {
    theme: &'static str,
    made: Vec<(Key, Arc<RenderImage>)>,
    asked: Vec<Key>,
    waiting: Vec<(Key, String)>,
}

const MOST: usize = 160;

thread_local! {
    static CACHE: RefCell<Cache> = const {
        RefCell::new(Cache {
            theme: "",
            made: Vec::new(),
            asked: Vec::new(),
            waiting: Vec::new(),
        })
    };
}

fn with_cache<R>(f: impl FnOnce(&mut Cache) -> R) -> R {
    CACHE.with_borrow_mut(f)
}

// The logo in its colors, `size` points wide on a screen at `scale`, with
// currentColor as `tint` and its inks as the theme draws them, tagged with
// the device pixels it covers as app_mark::mark explains. Made on another
// thread the first time it is asked for (take_asked, make): until then this
// is None and the logo is drawn in one color, for a frame. Made by the
// caller rather than handed to img as an svg, which would decode it on its
// own and leave a sidebar at rest blank, since nothing draws a frame then.
pub fn image(
    colored: &Colored,
    size: f32,
    scale: f32,
    tint: Hsla,
    t: &Tokens,
) -> Option<Arc<RenderImage>> {
    let raster = (size * scale).round().max(1.) as u32;
    let key = (colored.svg.as_ptr() as usize, raster, rgb(tint));
    with_cache(|cache| {
        if cache.theme != t.id {
            *cache = Cache {
                theme: t.id,
                made: Vec::new(),
                asked: Vec::new(),
                waiting: Vec::new(),
            };
        }
        if let Some((_, image)) = cache.made.iter().find(|(k, _)| *k == key) {
            return Some(image.clone());
        }
        if !cache.asked.contains(&key) {
            cache.asked.push(key);
            let svg = colored_svg(colored, raster, tint, t);
            cache.waiting.push((key, svg));
        }
        None
    })
}

fn colored_svg(colored: &Colored, raster: u32, tint: Hsla, t: &Tokens) -> String {
    let mut svg = colored
        .svg
        .replace("currentColor", &format!("#{:06x}", rgb(tint)));
    for written in colored.inks {
        let drawn = format!("#{:06x}", rgb(ink(written, t)));
        svg = svg.replace(&format!("\"{written}\""), &format!("\"{drawn}\""));
    }
    svg.replacen(
        "<svg ",
        &format!("<svg width=\"{raster}\" height=\"{raster}\" "),
        1,
    )
}

// The images asked for since the last call, to be made off the frame.
pub struct Asked {
    theme: &'static str,
    jobs: Vec<(Key, String)>,
}

pub fn take_asked() -> Option<Asked> {
    with_cache(|cache| {
        if cache.waiting.is_empty() {
            return None;
        }
        Some(Asked {
            theme: cache.theme,
            jobs: std::mem::take(&mut cache.waiting),
        })
    })
}

// The images made, to be kept by the thread that asked.
pub struct Made {
    theme: &'static str,
    images: Vec<(Key, Arc<RenderImage>)>,
}

// Makes them, on a background thread.
pub fn make(asked: Asked) -> Made {
    let images = asked
        .jobs
        .into_iter()
        .filter_map(|(key, svg)| Some((key, rasterize(svg)?)))
        .collect();
    Made {
        theme: asked.theme,
        images,
    }
}

// Keeps those still for the theme on screen; the window draws again then.
pub fn keep(made: Made) {
    with_cache(|cache| {
        if cache.theme != made.theme {
            return;
        }
        if cache.made.len() + made.images.len() > MOST {
            cache.made.clear();
            cache.asked.clear();
        }
        cache.made.extend(made.images);
    });
}

fn rasterize(svg: String) -> Option<Arc<RenderImage>> {
    Image::from_bytes(ImageFormat::Svg, svg.into_bytes())
        .to_image_data(SvgRenderer::new(Arc::new(())))
        .ok()
}

fn rgb(c: Hsla) -> u32 {
    let c = c.to_rgb();
    let [r, g, b] = [c.r, c.g, c.b].map(|v| (v.clamp(0., 1.) * 255.).round() as u32);
    (r << 16) | (g << 8) | b
}

#[cfg(test)]
mod tests {
    use super::super::palettes::PALETTES;
    use super::super::theme::derived;
    use super::*;
    use crate::assets::Assets;
    use gpui_kit::AssetSource;

    // An image made at once, as the window's next frame would have it.
    fn made(colored: &Colored, size: f32, tint: Hsla, t: &Tokens) -> Arc<RenderImage> {
        for _ in 0..3 {
            if let Some(image) = image(colored, size, 2., tint, t) {
                return image;
            }
            if let Some(asked) = take_asked() {
                keep(make(asked));
            }
        }
        panic!("never made");
    }

    fn all() -> Vec<&'static Logo> {
        let mut names: Vec<_> = known().iter().map(|k| k.name.as_str()).collect();
        names.sort();
        names.dedup();
        names.into_iter().filter_map(by_name).collect()
    }

    // Every preset has a logo except the three with none to carry, so a new
    // preset is a reminder to look for its logo.
    #[test]
    fn every_preset_but_three_has_a_logo() {
        let without: Vec<_> = agents::presets()
            .into_iter()
            .filter(|p| of_agent(p).is_none())
            .map(|p| p.name)
            .collect();
        assert_eq!(without, ["auggie", "maki", "fx"]);
    }

    #[test]
    fn every_logo_loads() {
        for logo in all() {
            let mono = Assets.load(logo.mono).unwrap();
            assert!(
                mono.is_some_and(|b| b.starts_with(b"<svg")),
                "{}",
                logo.mono
            );
            if let Some(colored) = &logo.color {
                assert!(colored.svg.starts_with("<svg "), "{}", logo.mono);
            }
        }
    }

    #[test]
    fn a_mark_of_your_own_wins_over_the_logo() {
        let preset = |name: &str| {
            agents::presets()
                .into_iter()
                .find(|p| p.name == name)
                .unwrap()
        };
        assert!(of_agent(&preset("gemini")).is_some());
        let starred = Agent {
            mark: Some("cpu".into()),
            ..preset("gemini")
        };
        assert!(of_agent(&starred).is_none());
        // An agent of your own that runs a known program draws its logo.
        let mine = Agent {
            name: "work".into(),
            command: "claude --model opus".into(),
            ..Agent::default()
        };
        assert!(std::ptr::eq(of_agent(&mine).unwrap(), &CLAUDE));
        let other = Agent {
            name: "work".into(),
            command: "my-agent".into(),
            ..Agent::default()
        };
        assert!(of_agent(&other).is_none());
    }

    fn agent(name: &str, command: &str) -> Agent {
        Agent {
            name: name.into(),
            command: command.into(),
            ..Agent::default()
        }
    }

    // What runs decides, never the name.
    #[test]
    fn the_program_decides_the_logo() {
        let logo = |name, command| of_agent(&agent(name, command)).map(|l| l.mono);
        assert_eq!(logo("gemini", "claude"), Some(CLAUDE.mono));
        assert_eq!(logo("pi", "python3 agent.py"), None);
        assert_eq!(
            logo("work", "/opt/homebrew/bin/codex --model o3"),
            Some(CODEX.mono)
        );
        assert_eq!(logo("work", r"C:\\tools\\Claude.EXE"), Some(CLAUDE.mono));
        assert_eq!(
            logo("work", "'/my tools/gemini' --resume"),
            Some(GEMINI.mono)
        );
        assert_eq!(logo("work", ""), None);
        // cursor's `agent`, and rovodev's `acli`, only under their own names.
        assert_eq!(logo("cursor", "agent"), Some(CURSOR.mono));
        assert_eq!(logo("my-bot", "agent"), None);
        assert_eq!(logo("rovodev", "acli rovodev run"), Some(ATLASSIAN.mono));
        assert_eq!(logo("jira", "acli jira"), None);
        // A program named after the preset counts under any name.
        assert_eq!(logo("work-kiro", "kiro-cli"), Some(KIRO.mono));
        assert_eq!(logo("g", "goose session --name x"), Some(GOOSE.mono));
    }

    // A theme starts the images afresh, and no theme keeps more than MOST.
    #[test]
    fn the_images_kept_stay_few() {
        let claude = CLAUDE.color.as_ref().unwrap();
        for p in PALETTES.iter().take(4) {
            made(claude, 14., hex(0x808080), derived(p.id));
        }
        assert!(with_cache(|c| c.made.len()) <= MOST);
        for n in 0..(MOST as u32 + 20) {
            made(claude, 8. + n as f32 / 4., hex(0x808080), derived("nord"));
        }
        let kept = with_cache(|c| c.made.len());
        assert!(kept <= MOST, "{kept}");
    }

    #[test]
    fn the_tint_takes_the_place_of_current_color() {
        let t = derived("kennel");
        let kimi = KIMI.color.as_ref().unwrap();
        let a = made(kimi, 16., hex(0x112233), t);
        let b = made(kimi, 16., hex(0x112233), t);
        assert!(Arc::ptr_eq(&a, &b));
        // The K is drawn in the tint, the dot in Kimi's blue: both show.
        let bytes = a.as_bytes(0).unwrap();
        let tinted = |p: &[u8]| p[3] == 255 && p[0] == 0x33 && p[1] == 0x22 && p[2] == 0x11;
        assert!(bytes.chunks_exact(4).any(tinted));
        assert!(bytes.chunks_exact(4).any(|p| p[3] == 255 && p[0] > 0xc0));
    }

    // Each ink is written in its file exactly as listed, so the theme's
    // shade takes its place; and after that it stands off every surface of
    // every theme by 3:1, close to the brand's own color.
    #[test]
    fn every_logo_shows_in_every_theme() {
        use super::super::color::{contrast, hue_dist};
        for logo in all() {
            let Some(colored) = &logo.color else { continue };
            for written in colored.inks {
                let quoted = format!("\"{written}\"");
                assert!(colored.svg.contains(&quoted), "{} {written}", logo.mono);
            }
            for p in PALETTES {
                let t = derived(p.id);
                for written in colored.inks {
                    let rgb = u32::from_str_radix(&written[1..], 16).unwrap();
                    let drawn = ink(written, t);
                    for s in surfaces(t) {
                        let ratio = contrast(drawn, s);
                        assert!(
                            ratio >= 3. - 1e-3,
                            "{} {written} in {}: {ratio:.2}",
                            logo.mono,
                            p.id
                        );
                    }
                    assert!(
                        hue_dist(drawn, hex(rgb)) < 30.,
                        "{} {written} in {}",
                        logo.mono,
                        p.id
                    );
                }
            }
        }
    }

    // Claude's orange, as the brand draws it, in kennel's own dark theme.
    #[test]
    fn a_brand_color_that_shows_is_left_alone() {
        assert_eq!(rgb(ink("#D97757", derived("kennel"))), 0xD97757);
    }

    // Each logo in its colors rasterizes, and draws something.
    #[test]
    fn every_colored_logo_draws() {
        let t = derived("kennel");
        for logo in all() {
            let Some(colored) = &logo.color else { continue };
            let drawn = made(colored, 14., t.text_secondary, t);
            let bytes = drawn.as_bytes(0).unwrap();
            assert!(bytes.chunks_exact(4).any(|p| p[3] > 0), "{}", logo.mono);
        }
    }

    // The site draws claude's and codex's logos in its drawings of the app,
    // which wear kennel light and kennel (site/app/globals.css): in the
    // colors those themes give them here, and the one-color marks in
    // text_secondary.
    #[test]
    fn the_site_draws_the_logos_as_the_app_does() {
        let css = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../site/app/globals.css");
        let Ok(css) = std::fs::read_to_string(css) else {
            return;
        };
        let drawings = &css[css.find("--app-side").unwrap()..];
        let (light, dark) = drawings.split_at(drawings.find(".dark {").unwrap());
        let claude = CLAUDE.color.as_ref().unwrap();
        let codex = CODEX.color.as_ref().unwrap();
        for (block, id) in [(light, "kennel-light"), (dark, "kennel")] {
            let t = derived(id);
            let mut wanted = vec![("--app-secondary", rgb(t.text_secondary))];
            wanted.push(("--app-claude", rgb(ink(claude.inks[0], t))));
            for (n, written) in codex.inks.iter().enumerate() {
                let name = ["--app-codex-1", "--app-codex-2", "--app-codex-3"][n];
                wanted.push((name, rgb(ink(written, t))));
            }
            for (name, rgb) in wanted {
                let line = format!("{name}: #{rgb:06x};");
                assert!(
                    block.contains(&line),
                    "{id}: site/app/globals.css should have {line}"
                );
            }
        }
    }
}
