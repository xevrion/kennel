"use client";

import { useTheme } from "next-themes";
import { useEffect, useRef } from "react";
import { afterPaint, Budget, fieldScale, lowPower, Pacer, palette, paletteTexture, TINT_GLSL } from "@/lib/gpu";

// The hero's background: a ribbon of light, generated from the seed
// "kennel" (an iterated fold with a Lorentzian glow at every layer). The
// seed's parameters are baked in below, so it is the same picture on every
// visit, in the seed's own colours. In the dark it is light on black; in
// the light it is ink on white paper. Either way its unlit pixels are
// exactly the page. Its fade into the page and its strength are drawn in
// the shader, so the browser never has to mask or blend a moving layer. It
// runs only while on screen and the tab is in front, and stands still for
// reduced motion.

// paramsFor("kennel") from the god-shaders kit, which picked it for 61%
// coverage, a 0.27 mean and 5% blown highlights.
const P = {
  hue: 0.6616,
  hueSpread: 0.4625,
  hueTravel: 1.4627,
  chroma: 0.1691,
  lightness: 0.5858,
  colourCycle: 0.1974,
  theta: 2.1461,
  shear: 0.956,
  shrink: 0.9503,
  layers: 77,
  warpFreqX: 0.312,
  warpFreqY: 2.0154,
  warpAmpX: 0.1224,
  warpAmpY: 0.0258,
  aspectX: 2.0215,
  aspectY: 0.1528,
  offsetX: 0.313,
  offsetY: 0.0184,
  tilt: -2.6783,
  zoom: 1.077,
  centreX: -0.2166,
  centreY: -0.6141,
  glowSize: 0.002303,
  falloff: 0.3735,
  vignette: 0.0334,
  flowSpeed: 0.6196,
  flowDirection: -1,
  breathRate: 0.3856,
  breathAmount: 0.0953,
  phase: 13.127,
  softness: 0.001984,
  lightSwing: 0.1352,
};

const f = (n: number) => n.toFixed(6);

const VERTEX = `#version 300 es
void main() {
  vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
  gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}`;

const FRAGMENT = `#version 300 es
precision highp float;
uniform vec2 uResolution;
uniform float uTime;
uniform float uGain;
uniform float uLight;
uniform float uAlpha;
uniform sampler2D uPal;
out vec4 fragColor;

${TINT_GLSL}

void main() {
  vec2 R = uResolution;
  vec2 pos = (gl_FragCoord.xy - 0.5 * R) / R.y;
  float t = uTime * ${f(P.flowSpeed * P.flowDirection)} + ${f(P.phase)};
  float breath = (-sin(uTime * ${f(P.breathRate * 1.5)}) + sin(uTime * ${f(P.breathRate)} + 1.0)) * 0.25 + 0.5;
  vec2 u = (pos - vec2(${f(P.centreX)}, ${f(P.centreY)})) * (${f(P.zoom)} - breath * ${f(P.breathAmount)});
  float ct = cos(${f(P.tilt)}), st = sin(${f(P.tilt)});
  u = mat2(ct, st, -st, ct) * u;
  mat2 fold = mat2(cos(${f(P.theta)}), sin(${f(P.theta)}), ${f(-P.shear)}, cos(${f(P.theta)}));
  vec3 color = vec3(0.0);
  for (float i = 1.0; i <= ${P.layers.toFixed(1)}; i += 1.0) {
    u.x += -sin(u.y * ${f(P.warpFreqX)} + t + i * 0.007) * ${f(P.warpAmpX)};
    u.y += -sin(u.x * ${f(P.warpFreqY)} - t + i * 0.02) * ${f(P.warpAmpY)};
    u = fold * u * ${f(P.shrink)};
    vec2 q = u - vec2(${f(P.offsetX)} + breath * 0.1, ${f(P.offsetY)});
    vec2 s = vec2(q.x * ${f(P.aspectX)}, q.y * ${f(P.aspectY)});
    float glow = ${f(P.glowSize)} / (dot(s, s) + ${f(P.softness)});
    glow *= 0.25 + breath * 0.4;
    float r = length(u);
    float k = sin(i * ${f(P.colourCycle)} + t * 1.2 + r * ${f(P.hueTravel)}) * 0.5 + 0.5;
    color += glow * tintAt(uPal, k) * exp2(-r * ${f(P.falloff)});
  }
  vec3 x = max(color * uGain, 0.0);
  vec3 c = (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);   // ACES fit
  c = pow(clamp(c, 0.0, 1.0), vec3(0.85, 0.92, 0.98));                  // coloured shadows
  c *= 1.0 - smoothstep(0.5, 1.6, length(pos)) * ${f(P.vignette)};
  // Half a step of noise, so the long dark falloff doesn't band; none on
  // black, so unlit pixels stay exactly the page.
  float frame = floor(uTime * 24.0);
  vec2 p = gl_FragCoord.xy + 5.588238 * mod(frame, 64.0);
  float n = fract(52.9829189 * fract(0.06711056 * p.x + 0.00583715 * p.y));
  c = max(c + (n - 0.5) / 255.0 * step(1.0 / 255.0, max(c.r, max(c.g, c.b))), 0.0);
  float strength = max(c.r, max(c.g, c.b));
  vec3 paper = vec3(1.0) * (1.0 - strength) + c * 0.96;
  // Its strength, and a fade into the page from halfway down: what the
  // section's opacity and mask used to do.
  float fade = uAlpha * clamp(2.0 * gl_FragCoord.y / R.y, 0.0, 1.0);
  fragColor = vec4(mix(vec3(uLight), mix(c, paper, uLight), fade), 1.0);
}`;

// The field is soft, so it is drawn at a fraction of its CSS pixels and the
// browser scales it up (lib/gpu.ts). Its flow is slow, so 30 frames a
// second read the same as 60.
const RES = 0.6;
const MAX_PIXELS = 520_000;
const LOW_PIXELS = 220_000;
const FLOOR_PIXELS = 90_000;
const FRAME_MS = 1000 / 30;
const TINT = palette(P);
// Where a still frame (reduced motion, or before the first tick) sits.
const STILL = 7;

function compile(gl: WebGL2RenderingContext, type: number, source: string) {
  const s = gl.createShader(type)!;
  gl.shaderSource(s, source);
  gl.compileShader(s);
  if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s) ?? "shader");
  return s;
}

// Sets the field going on `canvas`; returns what stops it.
function start(canvas: HTMLCanvasElement, gain: number, light: number, alpha: number): (() => void) | undefined {
  const gl = canvas.getContext("webgl2", { alpha: false, antialias: false, depth: false, stencil: false });
  if (!gl) return;

  let program: WebGLProgram | null = null;
  let pal: WebGLTexture | null = null;
  let loc: Record<"res" | "time" | "gain" | "light" | "alpha", WebGLUniformLocation | null>;
  const setup = () => {
    try {
      const vs = compile(gl, gl.VERTEX_SHADER, VERTEX);
      const fs = compile(gl, gl.FRAGMENT_SHADER, FRAGMENT);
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
      if (pal) gl.deleteTexture(pal);
      pal = paletteTexture(gl, TINT);
      gl.uniform1i(gl.getUniformLocation(program, "uPal"), 0);
      loc = {
        res: gl.getUniformLocation(program, "uResolution"),
        time: gl.getUniformLocation(program, "uTime"),
        gain: gl.getUniformLocation(program, "uGain"),
        light: gl.getUniformLocation(program, "uLight"),
        alpha: gl.getUniformLocation(program, "uAlpha"),
      };
    } catch (e) {
      console.error("hero shader:", e);
      program = null;
    }
  };
  setup();

  const reduce = window.matchMedia("(prefers-reduced-motion: reduce)");
  const budget = new Budget(lowPower() ? LOW_PIXELS : MAX_PIXELS, FLOOR_PIXELS);
  let width = 0;
  let height = 0;
  const size = () => {
    const r = canvas.getBoundingClientRect();
    const scale = fieldScale(r.width, r.height, RES, budget.pixels);
    width = Math.max(1, Math.round(r.width * scale));
    height = Math.max(1, Math.round(r.height * scale));
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
  };

  let time = STILL;
  const draw = () => {
    if (!program) return;
    gl.viewport(0, 0, width, height);
    gl.uniform2f(loc.res, width, height);
    gl.uniform1f(loc.time, time);
    gl.uniform1f(loc.gain, gain);
    gl.uniform1f(loc.light, light);
    gl.uniform1f(loc.alpha, alpha);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  };

  let raf = 0;
  let wait = 0;
  let probe = 0;
  let last = 0;
  let onScreen = false;
  const pacer = new Pacer(FRAME_MS);
  const tick = (now: number) => {
    raf = 0;
    if (pacer.due(now, budget.slower ? 2 : 1)) {
      // A long gap (a background tab) moves time on by a frame, not a jump.
      const gap = last ? now - last : 0;
      last = now;
      time += Math.min(gap / 1000, 0.1);
      draw();
      // How long the frame holding this draw takes says whether the field
      // costs the page its frames, which its own 30 a second wouldn't show.
      if (!probe) {
        probe = requestAnimationFrame((next) => {
          probe = 0;
          // A resize clears the canvas, so the smaller field is drawn at
          // once rather than showing a blank frame until the next tick.
          if (budget.note(next, next - now)) {
            size();
            draw();
          }
        });
      }
    }
    // Between frames it sleeps on a timer, not on every screen refresh.
    const ms = pacer.sleep(now);
    if (ms > 0) {
      wait = window.setTimeout(() => {
        wait = 0;
        raf = requestAnimationFrame(tick);
      }, ms);
    } else raf = requestAnimationFrame(tick);
  };
  const run = () => {
    const go = onScreen && !document.hidden && !reduce.matches && program;
    if (go && !raf && !wait) {
      last = 0;
      budget.restart();
      pacer.reset();
      raf = requestAnimationFrame(tick);
    } else if (!go) {
      cancelAnimationFrame(raf);
      cancelAnimationFrame(probe);
      clearTimeout(wait);
      raf = 0;
      wait = 0;
      probe = 0;
    }
  };

  size();
  draw();
  const resize = new ResizeObserver(() => {
    size();
    draw();
  });
  resize.observe(canvas);
  const seen = new IntersectionObserver(([e]) => {
    onScreen = e.isIntersecting;
    run();
  });
  seen.observe(canvas);
  const onMotion = () => {
    time = STILL;
    draw();
    run();
  };
  reduce.addEventListener("change", onMotion);
  document.addEventListener("visibilitychange", run);
  const lost = (e: Event) => {
    e.preventDefault();
    program = null;
    run();
  };
  const restored = () => {
    setup();
    size();
    draw();
    run();
  };
  canvas.addEventListener("webglcontextlost", lost);
  canvas.addEventListener("webglcontextrestored", restored);

  return () => {
    cancelAnimationFrame(raf);
    cancelAnimationFrame(probe);
    clearTimeout(wait);
    resize.disconnect();
    seen.disconnect();
    reduce.removeEventListener("change", onMotion);
    document.removeEventListener("visibilitychange", run);
    canvas.removeEventListener("webglcontextlost", lost);
    canvas.removeEventListener("webglcontextrestored", restored);
    // Only the program and the palette go: losing the context here would
    // hand a dead one to the next mount of the same canvas.
    if (program) gl.deleteProgram(program);
    if (pal) gl.deleteTexture(pal);
  };
}

export function Silk({ className = "", gain = 1, alpha = 1 }: { className?: string; gain?: number; alpha?: number }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const light = useTheme().resolvedTheme === "light" ? 1 : 0;

  useEffect(() => {
    const canvas = ref.current;
    if (!canvas) return;
    // A slow machine can take a while to make the page's first WebGL
    // context, so it is asked for after the first paint, not before it.
    let stop: (() => void) | undefined;
    const cancel = afterPaint(() => {
      stop = start(canvas, gain, light, alpha);
    });
    return () => {
      cancel();
      stop?.();
    };
  }, [gain, light, alpha]);

  return <canvas ref={ref} aria-hidden className={`pointer-events-none block size-full ${className}`} />;
}
