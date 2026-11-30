// The logos of the agents kennel knows, beside the tabs that run them. Where
// each file comes from, and its license, is in assets/logos/THIRD_PARTY.md.

use std::sync::{Arc, Mutex, OnceLock};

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
static ANTIGRAVITY: Logo = colored!(
    "antigravity",
    [
        "#00B95C", "#3186FF", "#749BFF", "#FBBC04", "#FC413D", "#FFE432", "#FFEE48"
    ]
);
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
            program: program(&p.command).to_string(),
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

fn program(command: &str) -> &str {
    command.split_whitespace().next().unwrap_or("")
}

// An agent that is a preset, by its name or the program it runs, draws that
// preset's logo, unless you gave it a mark of your own.
pub fn of_agent(agent: &Agent) -> Option<&'static Logo> {
    let ran = program(&agent.command);
    known()
        .iter()
        .filter(|k| k.name == agent.name || k.program == ran)
        .find(|k| agent.mark.is_none() || agent.mark == k.mark)
        .and_then(|k| by_name(&k.name))
}

// The surfaces a logo is drawn on: the sidebar, the pane, cards and
// popovers.
fn surfaces(t: &Tokens) -> [Hsla; 4] {
    [t.bg_chrome, t.bg_pane, t.raised, t.overlay]
}

// An ink as the theme draws it: the brand's own color wherever that already
// shows, a shade lighter or darker where it wouldn't.
pub fn ink(written: &str, t: &Tokens) -> Hsla {
    let rgb = u32::from_str_radix(written.trim_start_matches('#'), 16).unwrap_or(0);
    ensure(hex(rgb), &surfaces(t), 3., t.dark)
}

// The logo in its colors as an image `size` points wide on a screen at
// `scale`, with currentColor as `tint` and its inks as the theme draws them.
// Tagged with the device pixels it covers, as app_mark::mark explains, and
// kept once made. It is rasterized here, at once, rather than handed to img
// as an svg to decode: that decodes on another thread, and a sidebar at
// rest draws no frame to show it once it is done, so the logos stayed blank.
pub fn image(
    colored: &Colored,
    size: f32,
    scale: f32,
    tint: Hsla,
    t: &Tokens,
) -> Option<Arc<RenderImage>> {
    type Key = (usize, u32, u32, &'static str);
    static IMAGES: Mutex<Vec<(Key, Arc<RenderImage>)>> = Mutex::new(Vec::new());
    let raster = (size * scale).round().max(1.) as u32;
    let key = (colored.svg.as_ptr() as usize, raster, rgb(tint), t.id);
    let mut images = IMAGES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, image)) = images.iter().find(|(k, _)| *k == key) {
        return Some(image.clone());
    }
    let mut svg = colored
        .svg
        .replace("currentColor", &format!("#{:06x}", rgb(tint)));
    for written in colored.inks {
        let drawn = format!("#{:06x}", rgb(ink(written, t)));
        svg = svg.replace(&format!("\"{written}\""), &format!("\"{drawn}\""));
    }
    let svg = svg.replacen(
        "<svg ",
        &format!("<svg width=\"{raster}\" height=\"{raster}\" "),
        1,
    );
    let image = Image::from_bytes(ImageFormat::Svg, svg.into_bytes())
        .to_image_data(SvgRenderer::new(Arc::new(())))
        .ok()?;
    images.push((key, image.clone()));
    Some(image)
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

    #[test]
    fn the_tint_takes_the_place_of_current_color() {
        let t = derived("kennel");
        let kimi = KIMI.color.as_ref().unwrap();
        let a = image(kimi, 16., 2., hex(0x112233), t).unwrap();
        let b = image(kimi, 16., 2., hex(0x112233), t).unwrap();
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
            let drawn = image(colored, 14., 2., t.text_secondary, t);
            let drawn = drawn.unwrap_or_else(|| panic!("{}", logo.mono));
            let bytes = drawn.as_bytes(0).unwrap();
            assert!(bytes.chunks_exact(4).any(|p| p[3] > 0), "{}", logo.mono);
        }
    }
}
