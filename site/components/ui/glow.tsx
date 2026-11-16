"use client";

import { useEffect, useRef } from "react";
import { useActiveSection } from "@/lib/active-section";
import { GLOWS } from "@/lib/glows";
import { Budget, fieldScale, lowPower, palette, paletteTexture, TINT_GLSL } from "@/lib/gpu";

// A section's own light: the hero's silk field, in the colours of the seed
// lib/glows.ts gives the section. Every <Glow> on the page shares one WebGL
// context: each frame it draws the ones on screen, one after another, and
// copies each into its own canvas, so ten of them cost one context and only
// what you can see is drawn. Most are still frames, drawn once; only the
// section being read moves. In the dark it is light on black; in the light
// it is ink on white; unlit pixels are exactly the page. Reduced motion
// holds a still frame. Each is drawn at a fraction of its CSS pixels, fewer
// on a phone, and fewer again if frames run slow (lib/gpu.ts).

const VERTEX = `#version 300 es
void main() {
  vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
  gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}`;

// The silk field with its 32 numbers as a uniform array, in GLOWS's order.
const FRAGMENT = `#version 300 es
precision highp float;
uniform vec2 uResolution;
uniform float uTime;
uniform float uLight;
uniform vec2 uFit;
uniform float uP[32];
uniform sampler2D uPal;
out vec4 fragColor;
#define HUE uP[0]
#define HUE_SPREAD uP[1]
#define HUE_TRAVEL uP[2]
#define CHROMA uP[3]
#define LIGHTNESS uP[4]
#define COLOUR_CYCLE uP[5]
#define THETA uP[6]
#define SHEAR uP[7]
#define SHRINK uP[8]
#define LAYERS uP[9]
#define WARP_FREQ_X uP[10]
#define WARP_FREQ_Y uP[11]
#define WARP_AMP_X uP[12]
#define WARP_AMP_Y uP[13]
#define ASPECT_X uP[14]
#define ASPECT_Y uP[15]
#define OFFSET_X uP[16]
#define OFFSET_Y uP[17]
#define TILT uP[18]
#define ZOOM uP[19]
#define CENTRE_X uP[20]
#define CENTRE_Y uP[21]
#define GLOW_SIZE uP[22]
#define FALLOFF uP[23]
#define VIGNETTE uP[24]
#define FLOW_SPEED uP[25]
#define FLOW_DIRECTION uP[26]
#define BREATH_RATE uP[27]
#define BREATH_AMOUNT uP[28]
#define PHASE uP[29]
#define SOFTNESS uP[30]
#define LIGHT_SWING uP[31]

${TINT_GLSL}

void main() {
  vec2 R = uResolution;
  vec2 pos = (gl_FragCoord.xy - 0.5 * R) / R.y * uFit;
  float t = uTime * FLOW_SPEED * FLOW_DIRECTION + PHASE;
  float breath = (-sin(uTime * BREATH_RATE * 1.5) + sin(uTime * BREATH_RATE + 1.0)) * 0.25 + 0.5;
  vec2 u = (pos - vec2(CENTRE_X, CENTRE_Y)) * (ZOOM - breath * BREATH_AMOUNT);
  float ct = cos(TILT), st = sin(TILT);
  u = mat2(ct, st, -st, ct) * u;
  mat2 fold = mat2(cos(THETA), sin(THETA), -SHEAR, cos(THETA));
  vec3 color = vec3(0.0);
  for (float i = 1.0; i <= 96.0; i += 1.0) {
    if (i > LAYERS) break;
    u.x += -sin(u.y * WARP_FREQ_X + t + i * 0.007) * WARP_AMP_X;
    u.y += -sin(u.x * WARP_FREQ_Y - t + i * 0.02) * WARP_AMP_Y;
    u = fold * u * SHRINK;
    vec2 q = u - vec2(OFFSET_X + breath * 0.1, OFFSET_Y);
    vec2 s = vec2(q.x * ASPECT_X, q.y * ASPECT_Y);
    float glow = GLOW_SIZE / (dot(s, s) + SOFTNESS);
    glow *= 0.25 + breath * 0.4;
    float r = length(u);
    float k = sin(i * COLOUR_CYCLE + t * 1.2 + r * HUE_TRAVEL) * 0.5 + 0.5;
    color += glow * tintAt(uPal, k) * exp2(-r * FALLOFF);
  }
  vec3 x = max(color, 0.0);
  vec3 c = (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);   // ACES fit
  c = pow(clamp(c, 0.0, 1.0), vec3(0.85, 0.92, 0.98));                  // coloured shadows
  c *= 1.0 - smoothstep(0.5, 1.6, length(pos)) * VIGNETTE;
  // Half a step of noise against banding; none on black, so unlit pixels
  // stay exactly the page.
  float frame = floor(uTime * 24.0);
  vec2 p = gl_FragCoord.xy + 5.588238 * mod(frame, 64.0);
  float n = fract(52.9829189 * fract(0.06711056 * p.x + 0.00583715 * p.y));
  c = max(c + (n - 0.5) / 255.0 * step(1.0 / 255.0, max(c.r, max(c.g, c.b))), 0.0);
  float strength = max(c.r, max(c.g, c.b));
  vec3 paper = vec3(1.0) * (1.0 - strength) + c * 0.96;
  fragColor = vec4(mix(c, paper, uLight), 1.0);
}`;

// Soft fields, so each is drawn at a fraction of its CSS pixels and scaled
// up.
const RES = 0.5;
const MAX_PIXELS = 300_000;
const LOW_PIXELS = 150_000;
const FLOOR_PIXELS = 60_000;
const STILL = 7;

type Field = {
  canvas: HTMLCanvasElement;
  ctx: CanvasRenderingContext2D;
  p: Float32Array;
  /** Its palette, read by the shader at every layer. */
  pal: WebGLTexture | null;
  palette: Float32Array;
  /** How wide a slice of the field to show across, or 0 for as it falls. */
  span: number;
  /** Drawn once (and again on a resize or a theme change), never animated. */
  still: boolean;
  on: boolean;
  /** Moving only once this much of it is on screen (0: once any is). */
  liveAt: number;
  live: boolean;
  dirty: boolean;
};

// The one renderer every glow shares, made with the first and dropped with
// the last.
const fields = new Set<Field>();
let gl: WebGL2RenderingContext | null = null;
let glCanvas: HTMLCanvasElement | null = null;
let program: WebGLProgram | null = null;
let loc: Record<"res" | "time" | "light" | "fit" | "p", WebGLUniformLocation | null> | null = null;
let raf = 0;
let wait = 0;
let probe = 0;
let last = 0;
// Ambient light needn't run at the screen's rate; less still on a phone.
let frameMs = 1000 / 24;
let budget: Budget | null = null;
let time = STILL;
let light = -1;
let reduce: MediaQueryList | null = null;

function compile(type: number, source: string) {
  const s = gl!.createShader(type)!;
  gl!.shaderSource(s, source);
  gl!.compileShader(s);
  if (!gl!.getShaderParameter(s, gl!.COMPILE_STATUS)) throw new Error(gl!.getShaderInfoLog(s) ?? "shader");
  return s;
}

function setup() {
  glCanvas = document.createElement("canvas");
  gl = glCanvas.getContext("webgl2", { alpha: false, antialias: false, depth: false, stencil: false, preserveDrawingBuffer: true });
  if (!gl) return;
  try {
    const vs = compile(gl.VERTEX_SHADER, VERTEX);
    const fs = compile(gl.FRAGMENT_SHADER, FRAGMENT);
    program = gl.createProgram()!;
    gl.attachShader(program, vs);
    gl.attachShader(program, fs);
    gl.linkProgram(program);
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program) ?? "link");
    gl.useProgram(program);
    gl.bindVertexArray(gl.createVertexArray());
    gl.activeTexture(gl.TEXTURE0);
    gl.uniform1i(gl.getUniformLocation(program, "uPal"), 0);
    for (const f of fields) f.pal = null;
    loc = {
      res: gl.getUniformLocation(program, "uResolution"),
      time: gl.getUniformLocation(program, "uTime"),
      light: gl.getUniformLocation(program, "uLight"),
      fit: gl.getUniformLocation(program, "uFit"),
      p: gl.getUniformLocation(program, "uP"),
    };
  } catch (e) {
    console.error("glow shader:", e);
    program = null;
  }
  glCanvas.addEventListener("webglcontextlost", (e) => {
    e.preventDefault();
    program = null;
  });
  glCanvas.addEventListener("webglcontextrestored", () => {
    teardown();
    setup();
    for (const f of fields) f.dirty = true;
    schedule();
  });
  const low = lowPower();
  frameMs = 1000 / (low ? 20 : 24);
  budget ??= new Budget(low ? LOW_PIXELS : MAX_PIXELS, FLOOR_PIXELS);
  reduce = window.matchMedia("(prefers-reduced-motion: reduce)");
  reduce.addEventListener("change", onMotion);
  document.addEventListener("visibilitychange", schedule);
}

function teardown() {
  cancelAnimationFrame(raf);
  cancelAnimationFrame(probe);
  clearTimeout(wait);
  raf = 0;
  wait = 0;
  probe = 0;
  if (gl && program) gl.deleteProgram(program);
  reduce?.removeEventListener("change", onMotion);
  document.removeEventListener("visibilitychange", schedule);
  gl = null;
  glCanvas = null;
  program = null;
}

function onMotion() {
  time = STILL;
  for (const f of fields) f.dirty = true;
  schedule();
}

function draw(f: Field) {
  if (!gl || !glCanvas || !program || !loc) return;
  const r = f.canvas.getBoundingClientRect();
  const scale = fieldScale(r.width, r.height, RES, budget?.pixels ?? MAX_PIXELS);
  const w = Math.max(1, Math.round(r.width * scale));
  const h = Math.max(1, Math.round(r.height * scale));
  if (f.canvas.width !== w || f.canvas.height !== h) {
    f.canvas.width = w;
    f.canvas.height = h;
  }
  // The shared canvas only ever grows, so switching between glows of
  // different sizes doesn't reallocate it.
  if (glCanvas.width < w || glCanvas.height < h) {
    glCanvas.width = Math.max(glCanvas.width, w);
    glCanvas.height = Math.max(glCanvas.height, h);
  }
  gl.viewport(0, 0, w, h);
  gl.uniform2f(loc.res, w, h);
  gl.uniform1f(loc.time, time);
  gl.uniform1f(loc.light, light);
  // A long thin glow (a seam) shows `span` of the field across its width,
  // stretched, instead of a small piece in its middle.
  gl.uniform2f(loc.fit, f.span ? f.span / (w / h) : 1, 1);
  gl.uniform1fv(loc.p, f.p);
  if (!f.pal) f.pal = paletteTexture(gl, f.palette);
  else gl.bindTexture(gl.TEXTURE_2D, f.pal);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  // WebGL's rows start at the bottom: the drawn corner is the bottom left.
  f.ctx.drawImage(glCanvas, 0, glCanvas.height - h, w, h, 0, 0, w, h);
  f.dirty = false;
}

function moves(f: Field) {
  return f.on && f.live && !f.still && !reduce?.matches;
}

function tick(now: number) {
  raf = 0;
  const moving = !reduce?.matches;
  const nowLight = document.documentElement.classList.contains("dark") ? 0 : 1;
  if (nowLight !== light) {
    light = nowLight;
    for (const f of fields) f.dirty = true;
  }
  // A long gap (a background tab) moves time on by a frame, not a jump.
  const gap = last ? now - last : 0;
  if (moving) time += Math.min(gap / 1000, 0.1);
  last = now;
  const any = [...fields].some(moves);
  for (const f of fields) if (f.on && (moves(f) || f.dirty)) draw(f);
  // How long the frame holding these draws takes says whether the glows
  // cost the page its frames.
  if (any) {
    probe = requestAnimationFrame((next) => {
      probe = 0;
      if (budget?.note(next, next - now)) for (const f of fields) f.dirty = true;
    });
  }
  // Between frames it sleeps on a timer, not on every screen refresh.
  if (any) {
    wait = window.setTimeout(() => {
      wait = 0;
      schedule();
    }, frameMs * (budget?.slower ? 2 : 1) - 12);
  } else {
    last = 0;
    schedule();
  }
}

function schedule() {
  // The shared context is made when a glow first comes on screen, not when
  // the page loads: making one can hold up a slow machine's first paint.
  if (!glCanvas && [...fields].some((f) => f.on)) setup();
  const moving = [...fields].some(moves);
  const any = moving || [...fields].some((f) => f.on && f.dirty);
  if (any && !document.hidden && program) {
    if (!raf && !wait) {
      if (!last) budget?.restart();
      raf = requestAnimationFrame(tick);
    }
  } else {
    cancelAnimationFrame(raf);
    cancelAnimationFrame(probe);
    clearTimeout(wait);
    raf = 0;
    wait = 0;
    probe = 0;
    last = 0;
  }
}

export function Glow({
  seed,
  span = 0,
  still: alwaysStill = false,
  liveIn,
  liveAt = 0,
  className = "",
}: {
  seed: string;
  span?: number;
  /** Drawn once, never animated. */
  still?: boolean;
  /** Animated only while this section is the one being read; a still frame otherwise. */
  liveIn?: string;
  /** Moving only once this share of it is on screen; a still frame before. */
  liveAt?: number;
  className?: string;
}) {
  const ref = useRef<HTMLCanvasElement>(null);
  const fieldRef = useRef<Field | null>(null);
  const active = useActiveSection();
  const still = alwaysStill || (liveIn !== undefined && active !== liveIn);

  // Waking or settling only changes how it's drawn, not what it is.
  useEffect(() => {
    const f = fieldRef.current;
    if (!f || f.still === still) return;
    f.still = still;
    schedule();
  }, [still]);

  useEffect(() => {
    const canvas = ref.current;
    const params = GLOWS[seed];
    const ctx = canvas?.getContext("2d");
    if (!canvas || !params || !ctx) return;
    const field: Field = {
      canvas,
      ctx,
      p: new Float32Array(params),
      pal: null,
      palette: palette({ hue: params[0], hueSpread: params[1], chroma: params[3], lightness: params[4], lightSwing: params[31] }),
      span,
      still,
      on: false,
      liveAt,
      live: liveAt === 0,
      dirty: true,
    };
    fieldRef.current = field;
    fields.add(field);
    const seen = new IntersectionObserver(
      ([e]) => {
        field.on = e.isIntersecting;
        field.live = !liveAt || e.intersectionRatio >= liveAt;
        schedule();
      },
      { threshold: liveAt ? [0, liveAt] : 0 },
    );
    seen.observe(canvas);
    const resize = new ResizeObserver(() => {
      field.dirty = true;
      schedule();
    });
    resize.observe(canvas);
    return () => {
      seen.disconnect();
      resize.disconnect();
      fields.delete(field);
      if (field.pal) gl?.deleteTexture(field.pal);
      fieldRef.current = null;
      if (!fields.size) teardown();
      else schedule();
    };
    // `still` is followed by the effect above without remaking the field.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [seed, span, liveAt]);

  return <canvas ref={ref} aria-hidden className={`pointer-events-none block size-full ${className}`} />;
}
