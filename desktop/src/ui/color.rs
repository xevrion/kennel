// The color math every theme is derived with (theme::derive). It follows the
// reference script the design was checked with line for line, so the tokens
// match the values the spec lists; change the two together.
//
// Mixing happens in OKLab, where halfway between two colors looks halfway.
// Contrast is WCAG 2's ratio of relative luminance.

use gpui_kit::{Hsla, Rgba, rgb};

pub fn hex(rgb_hex: u32) -> Hsla {
    rgb(rgb_hex).into()
}

pub fn white() -> Hsla {
    hex(0xffffff)
}

pub fn black() -> Hsla {
    hex(0x000000)
}

fn lin(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn delin(v: f32) -> f32 {
    let v = v.clamp(0., 1.);
    if v <= 0.0031308 {
        12.92 * v
    } else {
        1.055 * v.powf(1. / 2.4) - 0.055
    }
}

// Lightness, then the green-red and blue-yellow axes.
pub fn oklab(c: Hsla) -> [f32; 3] {
    let Rgba { r, g, b, .. } = c.to_rgb();
    let (r, g, b) = (lin(r), lin(g), lin(b));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

// Lightness as it looks, from 0 to 1: OKLab's with the toe okhsl puts on
// it, since plain OKLab calls the darkest greys further apart than they
// look on a screen.
pub fn lightness(c: Hsla) -> f32 {
    const K1: f32 = 0.206;
    const K2: f32 = 0.03;
    const K3: f32 = (1. + K1) / (1. + K2);
    let x = oklab(c)[0];
    let y = K3 * x - K1;
    0.5 * (y + (y * y + 4. * K2 * K3 * x).sqrt())
}

// Opaque; out of gamut channels are clipped.
pub fn from_oklab([lightness, a, b]: [f32; 3]) -> Hsla {
    let l = lightness + 0.396_337_78 * a + 0.215_803_76 * b;
    let m = lightness - 0.105_561_346 * a - 0.063_854_17 * b;
    let s = lightness - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l, m, s) = (l * l * l, m * m * m, s * s * s);
    Rgba {
        r: delin(4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s),
        g: delin(-1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s),
        b: delin(-0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s),
        a: 1.,
    }
    .into()
}

// t = 0 gives a, 1 gives b. Opaque.
pub fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (x, y) = (oklab(a), oklab(b));
    from_oklab([0, 1, 2].map(|i| x[i] + (y[i] - x[i]) * t))
}

// A see-through color painted on an opaque surface, as one opaque color.
pub fn over(c: Hsla, surface: Hsla) -> Hsla {
    let (c, s) = (c.to_rgb(), surface.to_rgb());
    let blend = |top: f32, under: f32| top * c.a + under * (1. - c.a);
    Rgba {
        r: blend(c.r, s.r),
        g: blend(c.g, s.g),
        b: blend(c.b, s.b),
        a: 1.,
    }
    .into()
}

// `top` painted over `under`, both of which may be see-through, as one
// color: what the two layers would show together over any plane.
pub fn layered(top: Hsla, under: Hsla) -> Hsla {
    let (c, u) = (top.to_rgb(), under.to_rgb());
    let a = c.a + u.a * (1. - c.a);
    if a <= 0. {
        return under;
    }
    let mix = |x: f32, y: f32| (x * c.a + y * u.a * (1. - c.a)) / a;
    Rgba {
        r: mix(c.r, u.r),
        g: mix(c.g, u.g),
        b: mix(c.b, u.b),
        a,
    }
    .into()
}

fn luminance(c: Hsla) -> f32 {
    let Rgba { r, g, b, .. } = c.to_rgb();
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

// 1 for the same color up to 21 for black on white, either way round.
pub fn contrast(a: Hsla, b: Hsla) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

// Moves the color's lightness away from the backgrounds (lighter in a dark
// theme, darker in a light one) in small steps until it reaches `min` on
// every one of them. Hue and chroma stay, so it still reads as itself.
pub fn ensure(c: Hsla, against: &[Hsla], min: f32, dark: bool) -> Hsla {
    let [mut lightness, a, b] = oklab(c);
    let step = if dark { 0.01 } else { -0.01 };
    let mut out = c;
    for _ in 0..80 {
        if against.iter().all(|&bg| contrast(out, bg) >= min) {
            return out;
        }
        lightness += step;
        if !(0. ..=1.).contains(&lightness) {
            break;
        }
        out = from_oklab([lightness, a, b]);
    }
    out
}

// In degrees, 0 to 360.
pub fn hue(c: Hsla) -> f32 {
    let [_, a, b] = oklab(c);
    b.atan2(a).to_degrees().rem_euclid(360.)
}

pub fn chroma(c: Hsla) -> f32 {
    let [_, a, b] = oklab(c);
    a.hypot(b)
}

// How far apart two hues sit on the circle, 0 to 180 degrees.
pub fn hue_dist(a: Hsla, b: Hsla) -> f32 {
    let d = (hue(a) - hue(b)).abs() % 360.;
    d.min(360. - d)
}

// The option that reads best on `fill`; the first one wins a tie.
pub fn best_on(fill: Hsla, options: &[Hsla]) -> Hsla {
    let mut best = options[0];
    for &option in &options[1..] {
        if contrast(option, fill) > contrast(best, fill) {
            best = option;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32, within: f32) -> bool {
        (a - b).abs() <= within
    }

    #[test]
    fn known_contrast_pairs() {
        assert!(close(contrast(black(), white()), 21., 1e-3));
        assert!(close(contrast(white(), black()), 21., 1e-3));
        assert!(close(contrast(hex(0x777777), hex(0x777777)), 1., 1e-6));
        // #767676 is the lightest gray that passes 4.5:1 on white.
        assert!(contrast(hex(0x767676), white()) >= 4.5);
        assert!(contrast(hex(0x777777), white()) < 4.5);
    }

    #[test]
    fn mix_endpoints_and_round_trip() {
        let (a, b) = (hex(0x1e1e2e), hex(0xcba6f7));
        let same = |x: Hsla, y: Hsla| {
            let (x, y) = (x.to_rgb(), y.to_rgb());
            [x.r - y.r, x.g - y.g, x.b - y.b]
                .iter()
                .all(|d| d.abs() < 1. / 255.)
        };
        assert!(same(mix(a, b, 0.), a));
        assert!(same(mix(a, b, 1.), b));
        assert!(same(from_oklab(oklab(b)), b));
        // Halfway in OKLab is about halfway in lightness.
        let mid = oklab(mix(black(), white(), 0.5))[0];
        assert!(close(mid, 0.5, 0.01), "{mid}");
    }

    #[test]
    fn ensure_reaches_its_minimum() {
        let bg = hex(0x1e1e2e);
        let dim = hex(0x45475a);
        assert!(contrast(dim, bg) < 4.5);
        let fixed = ensure(dim, &[bg], 4.5, true);
        assert!(contrast(fixed, bg) >= 4.5);
        // Light themes go darker instead.
        let bg = hex(0xfafafa);
        let fixed = ensure(hex(0xf2ae49), &[bg], 3., false);
        assert!(contrast(fixed, bg) >= 3.);
        assert!(oklab(fixed)[0] < oklab(hex(0xf2ae49))[0]);
        // A color that already passes is left alone.
        assert_eq!(ensure(white(), &[bg, black()], 1., true), white());
    }

    #[test]
    fn hue_distance_wraps_around() {
        let red = hex(0xff0000);
        assert!(close(hue_dist(red, red), 0., 1e-3));
        let d = hue_dist(hex(0xff0040), hex(0xff4000));
        assert!(d < 60., "{d}");
        assert!(chroma(hex(0x808080)) < 1e-3);
    }

    #[test]
    fn best_on_picks_the_most_readable() {
        assert_eq!(best_on(hex(0x101010), &[black(), white()]), white());
        assert_eq!(best_on(hex(0xf0f0f0), &[black(), white()]), black());
        assert_eq!(over(white().alpha(0.5), black()).to_rgb().a, 1.);
    }
}
