// What the page's shaders may spend. The fields are soft, so they are drawn
// at a fraction of the page's CSS pixels (the same on every screen, not
// times its pixel ratio) and scaled up. A phone or a small machine gets the
// same field at fewer pixels and frames, and a field that can't keep its
// frame rate gives up pixels until it can.

/** A phone, a tablet or a machine with few cores or little memory. */
export function lowPower() {
  if (typeof window === "undefined") return false;
  const nav = navigator as Navigator & { deviceMemory?: number };
  return (
    window.matchMedia("(pointer: coarse)").matches ||
    (nav.hardwareConcurrency ?? 8) <= 4 ||
    (nav.deviceMemory ?? 8) <= 4
  );
}

/**
 * How many pixels a field may draw, cut back when it costs the page its
 * frames. A field notes how long each frame it draws in takes, from its
 * start to the next one; held at 60 a second that is 17 ms. It judges from
 * its first frames, so a slow machine gets a lighter field within a fraction
 * of a second, not after several: the faster of the very first two (the
 * shader's warm-up or a hitch while the page loads doesn't count against
 * it), then the middle of every six or more, half a second apart. A cut is
 * by how far behind the frames are, since drawing costs about as much as
 * the pixels it fills, down to `floor`; a field still behind there draws
 * half as often (`slower`). It never climbs back, so it doesn't seesaw.
 */
export class Budget {
  pixels: number;
  /** At its floor and still behind: the field should draw half as often. */
  slower = false;
  private gaps: number[] = [];
  private since = 0;
  private first = true;

  constructor(
    pixels: number,
    private readonly floor: number,
    private readonly frameMs = 1000 / 60,
  ) {
    this.pixels = pixels;
  }

  /** Forget the frames so far: the field came back on screen. */
  restart() {
    this.gaps = [];
    this.since = 0;
  }

  /** Note how long one frame took; true when the budget just dropped. */
  note(now: number, took: number) {
    if (!this.since) this.since = now;
    this.gaps.push(took);
    if (this.first ? this.gaps.length < 2 : this.gaps.length < 6 || now - this.since < 500) return false;
    const sorted = this.gaps.sort((a, b) => a - b);
    const typical = this.first ? sorted[0] : sorted[sorted.length >> 1];
    this.first = false;
    this.gaps = [];
    this.since = now;
    // One refresh late now and then (half again the frame) is not yet slow.
    if (typical <= this.frameMs * 1.5 || this.slower) return false;
    if (this.pixels <= this.floor) {
      this.slower = true;
      return true;
    }
    const want = this.pixels * Math.min(0.7, (this.frameMs / typical) ** 2);
    this.pixels = Math.max(this.floor, Math.round(want));
    // So far behind that even the floor won't do: half as often at once.
    if (want < this.floor / 2) this.slower = true;
    return true;
  }
}

/** Runs `fn` once the page has painted its next frame; returns a cancel. */
export function afterPaint(fn: () => void) {
  let wait = 0;
  const raf = requestAnimationFrame(() => {
    wait = window.setTimeout(fn, 0);
  });
  return () => {
    cancelAnimationFrame(raf);
    clearTimeout(wait);
  };
}

/** The scale from CSS pixels to drawn ones for a `w` by `h` field. */
export function fieldScale(w: number, h: number, scale: number, pixels: number) {
  const px = w * h * scale * scale;
  return px > pixels ? scale * Math.sqrt(pixels / px) : scale;
}

// The silk's tint depends only on where a layer sits along the palette (k,
// 0 to 1), so it is worked out here once, 256 steps of it, and the shader
// reads it from a texture instead of doing the colour maths at every layer.
function oklchToLinear(L: number, C: number, h: number) {
  const a = C * Math.cos(h);
  const b = C * Math.sin(h);
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
  ];
}

export const PALETTE_SIZE = 256;

export function palette(p: {
  hue: number;
  hueSpread: number;
  chroma: number;
  lightness: number;
  lightSwing: number;
}) {
  const out = new Float32Array(PALETTE_SIZE * 4);
  const TAU = Math.PI * 2;
  const hue0 = p.hue * TAU;
  const hue1 = hue0 + p.hueSpread * TAU;
  for (let i = 0; i < PALETTE_SIZE; i++) {
    const k = i / (PALETTE_SIZE - 1);
    const rgb = oklchToLinear(p.lightness + p.lightSwing * k, p.chroma * (0.75 + 0.35 * k), hue0 + (hue1 - hue0) * k);
    for (let c = 0; c < 3; c++) out[i * 4 + c] = Math.min(1, Math.max(0, rgb[c]));
    out[i * 4 + 3] = 1;
  }
  return out;
}

/** A 256 by 1 float texture holding a palette, read with linear filtering. */
export function paletteTexture(gl: WebGL2RenderingContext, data: Float32Array) {
  const tex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA16F, PALETTE_SIZE, 1, 0, gl.RGBA, gl.FLOAT, data);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  return tex;
}

/** The GLSL that reads a palette texture at k. */
export const TINT_GLSL = `vec3 tintAt(sampler2D pal, float k) {
  return textureLod(pal, vec2((k * ${(PALETTE_SIZE - 1).toFixed(1)} + 0.5) / ${PALETTE_SIZE.toFixed(1)}, 0.5), 0.0).rgb;
}`;
