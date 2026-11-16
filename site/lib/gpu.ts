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
 * How many pixels a field may draw, cut back when frames run slow: once the
 * field has settled, if the middle of a second's frame gaps runs past half
 * again the frame it asked for, the budget drops to 60%, down to `floor`.
 * It never climbs back, so it doesn't seesaw.
 */
export class Budget {
  pixels: number;
  private gaps: number[] = [];
  private since = 0;
  private settled = 0;

  constructor(
    pixels: number,
    private readonly floor: number,
    private readonly frameMs: number,
  ) {
    this.pixels = pixels;
  }

  /** Forget the gaps so far: the field just started, or came back on screen. */
  restart() {
    this.gaps = [];
    this.since = 0;
    this.settled = 0;
  }

  /** Note one frame's gap; true when the budget just dropped. */
  note(now: number, gap: number) {
    // The first second after a start is shader warm-up and the page's own
    // loading, not the field's cost.
    if (!this.settled) this.settled = now + 1000;
    if (now < this.settled) return false;
    if (!this.since) this.since = now;
    this.gaps.push(gap);
    if (now - this.since < 1000 || this.gaps.length < 8) return false;
    const sorted = this.gaps.sort((a, b) => a - b);
    const mid = sorted[sorted.length >> 1];
    this.gaps = [];
    this.since = now;
    if (mid <= this.frameMs * 1.5 || this.pixels <= this.floor) return false;
    this.pixels = Math.max(this.floor, Math.round(this.pixels * 0.6));
    return true;
  }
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
