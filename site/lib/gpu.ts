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

// How often this screen hands the page a frame, in ms: 17 at 60 a second,
// 33 on a 30 Hz screen, a laptop saving its battery or a phone in low power
// mode. A field is judged against this, not against 60 a second, so a screen
// that only ever gives 30 doesn't make it look slow. It is the shortest of
// ten gaps between frames, since a busy page can make a gap longer but never
// shorter than the screen's, and is never taken as faster than 60 a second
// (a fast screen's field isn't asked to keep up with it) or slower than 20.
let refresh = 0;
let measuring = false;

function measureRefresh() {
  if (refresh || measuring || typeof window === "undefined") return;
  measuring = true;
  let prev = 0;
  let n = 0;
  let best = Infinity;
  const step = (now: number) => {
    if (prev) {
      best = Math.min(best, now - prev);
      n++;
    }
    prev = now;
    if (n < 10) {
      requestAnimationFrame(step);
      return;
    }
    refresh = Math.min(1000 / 20, Math.max(1000 / 60, best));
    measuring = false;
  };
  requestAnimationFrame(step);
}

/** The screen's frame in ms, 60 a second until it is measured. */
export function refreshMs() {
  measureRefresh();
  return refresh || 1000 / 60;
}

/**
 * How many pixels a field may draw, cut back when it costs the page its
 * frames. A field notes how long each frame it draws in takes, from its
 * start to the next one; on a screen that gives 60 a second, that is 17 ms
 * when it keeps up, on one that gives 30, 33 (`refreshMs`). It judges from
 * its first frames, so a slow machine gets a lighter field within a fraction
 * of a second, not after several: the fastest of its first two or more (the
 * shader's warm-up or a hitch while the page loads doesn't count against
 * it), then the middle of every six or more, half a second apart. Nothing is
 * judged before the screen's own rate is known. A cut is by how far behind
 * the frames are, since drawing costs about as much as the pixels it fills,
 * down to `floor`; a field still behind there draws half as often
 * (`slower`). It never climbs back, so it doesn't seesaw.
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
  ) {
    this.pixels = pixels;
    measureRefresh();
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
    if (!refresh) {
      // Still measuring the screen: keep the latest few for the first judgement.
      if (this.gaps.length > 12) this.gaps.shift();
      measureRefresh();
      return false;
    }
    if (this.first ? this.gaps.length < 2 : this.gaps.length < 6 || now - this.since < 500) return false;
    const sorted = this.gaps.sort((a, b) => a - b);
    const typical = this.first ? sorted[0] : sorted[sorted.length >> 1];
    this.first = false;
    this.gaps = [];
    this.since = now;
    const frame = refresh;
    // One refresh late now and then (half again the frame) is not yet slow.
    if (typical <= frame * 1.5 || this.slower) return false;
    if (this.pixels <= this.floor) {
      this.slower = true;
      return true;
    }
    const want = this.pixels * Math.min(0.7, (frame / typical) ** 2);
    this.pixels = Math.max(this.floor, Math.round(want));
    // So far behind that even the floor won't do: half as often at once.
    if (want < this.floor / 2) this.slower = true;
    return true;
  }
}

/**
 * Keeps a field to `frameMs` on any screen. A frame is due at the first
 * screen refresh within half a refresh of its time, and the next is due a
 * frame after that time, not after the refresh it drew on, so at 60 a second
 * a 24 fps field draws every second and third refresh and averages 24, not
 * the 20 or 30 that waiting a whole number of refreshes would give. Between
 * frames the field sleeps on a timer (`sleep`), waking a refresh early to ask
 * for the refresh it draws on.
 */
export class Pacer {
  private next = 0;

  constructor(public frameMs: number) {}

  /** Start over: the next frame is due at once. */
  reset() {
    this.next = 0;
  }

  /** Whether the refresh at `now` should draw; moves on to the next frame when it does. */
  due(now: number, every = 1) {
    const ms = this.frameMs * every;
    if (this.next && now < this.next - refreshMs() / 2) return false;
    // Fallen a whole frame behind (a hitch): start the grid again from now.
    this.next = this.next && now - this.next < ms ? this.next + ms : now + ms;
    return true;
  }

  /** How long to sleep from `now` before asking for frames again. */
  sleep(now: number) {
    return Math.max(0, this.next - now - refreshMs());
  }
}

/**
 * A WebGL2 context for a field, or null where the browser would draw it in
 * software (no GPU, or one it won't use): there a single frame of these
 * shaders takes seconds and holds up the whole page, so the field is left
 * out and the page shows its plain background, which is what the field's
 * unlit pixels are anyway.
 */
export function fieldContext(canvas: HTMLCanvasElement, options: WebGLContextAttributes = {}) {
  return canvas.getContext("webgl2", {
    alpha: false,
    antialias: false,
    depth: false,
    stencil: false,
    failIfMajorPerformanceCaveat: true,
    ...options,
  });
}

/**
 * Compiles and links a program, where the browser can in the background
 * (KHR_parallel_shader_compile), without holding up the page while it does:
 * it checks back every 16 ms until the program is done, and only then asks
 * whether it worked, the call that would otherwise wait for it. Calls `done`
 * with the program, or null when it failed or the context was lost; returns
 * a cancel.
 */
export function linkProgram(
  gl: WebGL2RenderingContext,
  vertex: string,
  fragment: string,
  done: (program: WebGLProgram | null) => void,
) {
  const ext = gl.getExtension("KHR_parallel_shader_compile");
  const shader = (type: number, source: string) => {
    const s = gl.createShader(type)!;
    gl.shaderSource(s, source);
    gl.compileShader(s);
    return s;
  };
  const vs = shader(gl.VERTEX_SHADER, vertex);
  const fs = shader(gl.FRAGMENT_SHADER, fragment);
  const program = gl.createProgram()!;
  gl.attachShader(program, vs);
  gl.attachShader(program, fs);
  gl.linkProgram(program);
  let wait = 0;
  const finish = () => {
    wait = 0;
    if (gl.isContextLost()) return done(null);
    if (ext && !gl.getProgramParameter(program, ext.COMPLETION_STATUS_KHR)) {
      wait = window.setTimeout(finish, 16);
      return;
    }
    const ok = gl.getProgramParameter(program, gl.LINK_STATUS);
    if (!ok) {
      const log = [vs, fs].map((s) => gl.getShaderInfoLog(s)).find((l) => l) ?? gl.getProgramInfoLog(program);
      console.error("shader:", log);
    }
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    if (!ok) gl.deleteProgram(program);
    done(ok ? program : null);
  };
  if (ext) wait = window.setTimeout(finish, 0);
  else finish();
  return () => clearTimeout(wait);
}

/** Runs `fn` when the browser is next idle, or within `timeout` ms; returns a cancel. */
export function whenIdle(fn: () => void, timeout = 300) {
  if (typeof window.requestIdleCallback === "function") {
    const id = window.requestIdleCallback(fn, { timeout });
    return () => window.cancelIdleCallback(id);
  }
  const id = window.setTimeout(fn, 0);
  return () => clearTimeout(id);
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
