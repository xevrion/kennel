"use client";

import { useEffect, useRef } from "react";
import { useActiveSection } from "@/lib/active-section";
import { GLOWS } from "@/lib/glows";

// A section's own light: the hero's silk field, in the colours of the seed
// lib/glows.ts gives the section. Every <Glow> on the page shares one WebGL
// context: each frame it draws the ones on screen, one after another, and
// copies each into its own canvas, so ten of them cost one context and only
// what you can see is drawn. Most are still frames, drawn once; only the
// section being read moves. In the dark it is light on black; in the light
// it is ink on white; unlit pixels are exactly the page. Reduced motion
// holds a still frame.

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
out vec4 fragColor;
const float TAU = 6.28318530718;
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

vec3 oklchToLinear(float L, float C, float h) {
  float a = C * cos(h), b = C * sin(h);
  vec3 lms = vec3(L + 0.3963377774 * a + 0.2158037573 * b,
                  L - 0.1055613458 * a - 0.0638541728 * b,
                  L - 0.0894841775 * a - 1.2914855480 * b);
  lms = lms * lms * lms;
  return mat3(4.0767416621, -1.2684380046, -0.0041960863,
              -3.3077115913, 2.6097574011, -0.7034186147,
              0.2309699292, -0.3413193965, 1.7076147010) * lms;
}

void main() {
  vec2 R = uResolution;
  vec2 pos = (gl_FragCoord.xy - 0.5 * R) / R.y * uFit;
  float t = uTime * FLOW_SPEED * FLOW_DIRECTION + PHASE;
  float breath = (-sin(uTime * BREATH_RATE * 1.5) + sin(uTime * BREATH_RATE + 1.0)) * 0.25 + 0.5;
  vec2 u = (pos - vec2(CENTRE_X, CENTRE_Y)) * (ZOOM - breath * BREATH_AMOUNT);
  float ct = cos(TILT), st = sin(TILT);
  u = mat2(ct, st, -st, ct) * u;
  mat2 fold = mat2(cos(THETA), sin(THETA), -SHEAR, cos(THETA));
  float hue0 = HUE * TAU, hue1 = hue0 + HUE_SPREAD * TAU;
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
    vec3 tint = clamp(oklchToLinear(LIGHTNESS + LIGHT_SWING * k, CHROMA * (0.75 + 0.35 * k), mix(hue0, hue1, k)), 0.0, 1.0);
    color += glow * tint * exp2(-r * FALLOFF);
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

// Soft fields, so each is drawn at a fraction of its pixels and scaled up.
const RES = 0.4;
const MAX_PIXELS = 600_000;
// Ambient light needn't run at the screen's rate.
const FRAME_MS = 1000 / 24;
const STILL = 7;

type Field = {
  canvas: HTMLCanvasElement;
  ctx: CanvasRenderingContext2D;
  p: Float32Array;
  /** How wide a slice of the field to show across, or 0 for as it falls. */
  span: number;
  /** Drawn once (and again on a resize or a theme change), never animated. */
  still: boolean;
  on: boolean;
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
let last = 0;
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
  reduce = window.matchMedia("(prefers-reduced-motion: reduce)");
  reduce.addEventListener("change", onMotion);
  document.addEventListener("visibilitychange", schedule);
}

function teardown() {
  cancelAnimationFrame(raf);
  raf = 0;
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
  let scale = Math.min(window.devicePixelRatio || 1, 2) * RES;
  const px = r.width * r.height * scale * scale;
  if (px > MAX_PIXELS) scale *= Math.sqrt(MAX_PIXELS / px);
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
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  // WebGL's rows start at the bottom: the drawn corner is the bottom left.
  f.ctx.drawImage(glCanvas, 0, glCanvas.height - h, w, h, 0, 0, w, h);
  f.dirty = false;
}

function tick(now: number) {
  raf = 0;
  const moving = !reduce?.matches;
  const nowLight = document.documentElement.classList.contains("dark") ? 0 : 1;
  if (nowLight !== light) {
    light = nowLight;
    for (const f of fields) f.dirty = true;
  }
  if (moving && now - last < FRAME_MS - 1) {
    schedule();
    return;
  }
  // A long gap (a background tab) moves time on by a frame, not a jump.
  if (moving) time += last ? Math.min((now - last) / 1000, 0.1) : 0;
  last = now;
  for (const f of fields) if (f.on && ((moving && !f.still) || f.dirty)) draw(f);
  schedule();
}

function schedule() {
  const any = [...fields].some((f) => f.on && (f.dirty || (!reduce?.matches && !f.still)));
  if (any && !document.hidden && program && !raf) {
    raf = requestAnimationFrame(tick);
  } else if ((!any || document.hidden) && raf) {
    cancelAnimationFrame(raf);
    raf = 0;
    last = 0;
  }
}

export function Glow({
  seed,
  span = 0,
  still: alwaysStill = false,
  liveIn,
  className = "",
}: {
  seed: string;
  span?: number;
  /** Drawn once, never animated. */
  still?: boolean;
  /** Animated only while this section is the one being read; a still frame otherwise. */
  liveIn?: string;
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
    if (!fields.size) setup();
    const field: Field = { canvas, ctx, p: new Float32Array(params), span, still, on: false, dirty: true };
    fieldRef.current = field;
    fields.add(field);
    const seen = new IntersectionObserver(([e]) => {
      field.on = e.isIntersecting;
      schedule();
    });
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
      fieldRef.current = null;
      if (!fields.size) teardown();
      else schedule();
    };
    // `still` is followed by the effect above without remaking the field.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [seed, span]);

  return <canvas ref={ref} aria-hidden className={`pointer-events-none block size-full ${className}`} />;
}
