export const MATERIALS = ["steel", "ember", "stars", "aurora", "abyss", "blocks", "matrix"] as const;

export type MaterialName = (typeof MATERIALS)[number];

export const materialShader = `
struct Uniforms {
  material: f32,
  previous: f32,
  blend: f32,
  energy: f32,
  phase: f32,
  rate: f32,
  zoom: f32,
  fill: f32,
  ghost: f32,
  solid: f32,
  thick: f32,
  track: vec4f,
}

var<private> T: f32;
var<private> E: f32;

fn hash2(cell: vec2f, salt: u32) -> vec2f {
  var q = bitcast<vec2u>(vec2i(floor(cell))) + vec2u(salt * 747796405u, salt * 891136453u);
  q = q * 1664525u + vec2u(1013904223u);
  q.x = q.x + q.y * 1664525u;
  q.y = q.y + q.x * 1664525u;
  q = q ^ (q >> vec2u(16u));
  q.x = q.x + q.y * 1664525u;
  q.y = q.y + q.x * 1664525u;
  q = q ^ (q >> vec2u(16u));
  return vec2f(q >> vec2u(8u)) / 16777215.0;
}

fn hash1(cell: vec2f, salt: u32) -> f32 {
  return hash2(cell, salt).x;
}

fn noise(p: vec2f) -> f32 {
  let i = floor(p);
  var f = fract(p);
  f = f * f * (3.0 - 2.0 * f);
  let top = mix(hash1(i, 0u), hash1(i + vec2f(1.0, 0.0), 0u), f.x);
  let bottom = mix(hash1(i + vec2f(0.0, 1.0), 0u), hash1(i + vec2f(1.0, 1.0), 0u), f.x);
  return mix(top, bottom, f.y);
}

fn fbm(start: vec2f) -> f32 {
  var p = start;
  var amplitude = 0.5;
  var sum = 0.0;
  for (var i = 0; i < 4; i = i + 1) {
    sum = sum + amplitude * noise(p);
    p = p * 2.03 + vec2f(17.7);
    amplitude = amplitude * 0.5;
  }
  return sum;
}

fn ramp(a: vec3f, b: vec3f, c: vec3f, d: vec3f, at: f32) -> vec3f {
  let t = clamp(at, 0.0, 1.0) * 3.0;
  if (t < 1.0) { return mix(a, b, t); }
  if (t < 2.0) { return mix(b, c, t - 1.0); }
  return mix(c, d, t - 2.0);
}

fn cycle(a: vec3f, b: vec3f, c: vec3f, d: vec3f, at: f32) -> vec3f {
  let t = fract(at) * 4.0;
  if (t < 1.0) { return mix(a, b, smoothstep(0.0, 1.0, t)); }
  if (t < 2.0) { return mix(b, c, smoothstep(0.0, 1.0, t - 1.0)); }
  if (t < 3.0) { return mix(c, d, smoothstep(0.0, 1.0, t - 2.0)); }
  return mix(d, a, smoothstep(0.0, 1.0, t - 3.0));
}

fn dots(p: vec2f, cell: f32, density: f32, small: f32, large: f32) -> f32 {
  let g = p / cell;
  let i = floor(g);
  let f = fract(g);
  var sum = 0.0;
  for (var y = -1; y <= 1; y = y + 1) {
    for (var x = -1; x <= 1; x = x + 1) {
      let o = vec2f(f32(x), f32(y));
      let r = hash2(i + o, 1u);
      let k = hash2(i + o, 2u);
      if (k.x < density) {
        let d = length(o + r - f) * cell;
        let radius = mix(small, large, k.y);
        sum = sum + (1.0 - smoothstep(radius - 0.25, radius + 0.55, d)) * (0.62 + 0.38 * sin(T * 1.7 + r.x * 41.0));
      }
    }
  }
  return sum;
}

fn steel(uv: vec2f, p: vec2f) -> vec3f {
  let grain = noise(vec2f(p.x * 0.05 - T * 0.12, p.y * 1.7)) * 0.5 + noise(vec2f(p.x * 0.02, p.y * 4.0)) * 0.5;
  let band = (fract(uv.x * 0.7 - T * 0.06 + uv.y * 0.10) - 0.5) * 5.0;
  let base = mix(vec3f(0.33, 0.36, 0.41), vec3f(0.60, 0.64, 0.70), uv.x * 0.7 + grain * 0.35);
  return base + vec3f(0.80, 0.88, 1.0) * exp(-band * band) * (0.10 + 0.34 * E) + vec3f((grain - 0.5) * 0.08);
}

fn ember(uv: vec2f, p: vec2f) -> vec3f {
  let q = p / vec2f(40.0, 27.0);
  let warp = fbm(q * 0.8 + vec2f(-T * 0.10, T * 0.05));
  let silk = smoothstep(0.18, 0.78, fbm(q * vec2f(0.7, 1.15) + vec2f(warp * 2.4) + vec2f(-T * 0.16, 0.0)));
  let ridge = pow(max(1.0 - abs(2.0 * silk - 1.0), 0.0), 4.0);
  var c = ramp(vec3f(0.27, 0.10, 0.08), vec3f(0.58, 0.24, 0.16), vec3f(0.83, 0.43, 0.30), vec3f(0.94, 0.63, 0.44),
    silk * 0.72 + uv.x * 0.22 + E * 0.16 - 0.04);
  c = mix(c, vec3f(1.0, 0.74, 0.50), ridge * (0.08 + 0.46 * E));
  let sparks = dots(vec2f(p.x + sin(p.y * 0.2 + T) * 2.0, p.y + T * 9.0), 13.0, 0.06 + 0.46 * E, 0.3, 1.05);
  return c + vec3f(1.0, 0.88, 0.66) * sparks * (0.45 + 0.65 * E);
}

fn stars(uv: vec2f, p: vec2f) -> vec3f {
  let n = fbm(p / vec2f(46.0, 34.0) + vec2f(-T * 0.10, T * 0.03));
  let m = fbm(p / vec2f(90.0, 40.0) - vec2f(T * 0.06, 3.0));
  var c = ramp(vec3f(0.17, 0.22, 0.56), vec3f(0.50, 0.46, 0.82), vec3f(0.71, 0.56, 0.90), vec3f(0.43, 0.34, 0.67),
    uv.x * 0.92 + (n - 0.5) * 0.55);
  c = c * (0.72 + 0.62 * n) + vec3f(0.36, 0.16, 0.40) * pow(max(m, 0.0), 2.2) * (0.4 + 1.1 * E);
  let field = dots(p + vec2f(T * 3.0, 0.0), 15.0, 0.22 + 0.45 * E, 0.35, 0.95)
    + 0.7 * dots(p + vec2f(T * 8.0, 40.0), 24.0, 0.18 + 0.5 * E, 0.7, 1.5);
  let row = floor(p.y / 5.0);
  let lane = (p.x + T * 70.0) / 190.0 + row * 0.37;
  let along = fract(lane);
  let across = abs(fract(p.y / 5.0) - 0.5) * 5.0;
  let streak = step(0.80, hash1(vec2f(floor(lane), row), 3u)) * smoothstep(0.0, 0.02, along)
    * (1.0 - smoothstep(0.02, 0.16, along)) * (1.0 - smoothstep(0.2, 1.1, across));
  return c + vec3f(1.0, 0.97, 1.0) * min(field, 1.2) * 0.95 + vec3f(0.95, 0.86, 1.0) * streak * smoothstep(0.72, 1.0, E) * 0.9;
}

fn aurora(uv: vec2f, p: vec2f) -> vec3f {
  let t = T * 0.28;
  let x = p.x / 24.0;
  var c = mix(vec3f(0.04, 0.07, 0.26), vec3f(0.10, 0.06, 0.30), uv.x);
  for (var i = 0; i < 3; i = i + 1) {
    let k = f32(i);
    let crest = 0.66 - 0.17 * k + 0.17 * sin(x * (0.52 + 0.2 * k) + t * (1.0 + 0.4 * k) + k * 2.1)
      + 0.26 * (fbm(vec2f(x * 0.55 - t * 0.7, k * 9.0)) - 0.5);
    let d = uv.y - crest;
    var curtain = exp(d * (6.0 - 2.6 * E));
    if (d > 0.0) { curtain = exp(-d * d * (46.0 - 10.0 * E)); }
    let ray = 0.50 + 0.62 * noise(vec2f(p.x * 0.17 + k * 13.0 + t * 2.0, t * 1.3));
    let hue = cycle(vec3f(0.14, 0.40, 1.0), vec3f(0.08, 0.74, 0.66), vec3f(0.48, 0.42, 1.0), vec3f(0.98, 0.42, 0.60),
      uv.x * 0.62 + k * 0.16 + 0.06 * sin(t + k) - 0.05);
    c = c + hue * curtain * ray * (0.42 + 0.46 * E);
  }
  c = vec3f(1.0) - exp(-c * 1.28);
  c = mix(vec3f(dot(c, vec3f(0.3, 0.5, 0.2))), c, 1.22);
  return c + vec3f(0.55) * dots(p + vec2f(T, 0.0), 19.0, 0.10 + 0.24 * E, 0.3, 0.75);
}

fn caustics(p: vec2f) -> f32 {
  let warped = p + 20.0 * vec2f(fbm(p / 34.0 + vec2f(T * 0.03)), fbm(p / 34.0 + vec2f(9.0 - T * 0.03)));
  let q = warped / 74.0 * 6.2831 - 6.2831 * floor(warped / 74.0) - vec2f(250.0);
  var i = q;
  var sum = 1.0;
  let t = T * 0.42 + 23.0;
  for (var n = 0; n < 4; n = n + 1) {
    let k = t * (1.0 - 3.5 / f32(n + 1));
    i = q + vec2f(cos(k - i.x) + sin(k + i.y), sin(k - i.y) + cos(k + i.x));
    sum = sum + 1.0 / length(vec2f(q.x / (sin(i.x + k) / 0.005), q.y / (cos(i.y + k) / 0.005)));
  }
  return pow(abs(1.17 - pow(sum / 4.0, 1.4)), 8.0);
}

fn abyss(uv: vec2f, p: vec2f) -> vec3f {
  let swell = fbm(p / 58.0 + vec2f(-T * 0.06, T * 0.02));
  var c = ramp(vec3f(0.03, 0.07, 0.30), vec3f(0.13, 0.22, 0.72), vec3f(0.28, 0.40, 0.98), vec3f(0.44, 0.58, 1.0),
    uv.x * 0.62 + 0.20 * (1.0 - uv.y) + (swell - 0.4) * 0.8);
  c = c + vec3f(0.60, 0.82, 1.0) * min(caustics(p), 1.2) * (0.14 + 0.66 * E) * smoothstep(0.22, 0.66, swell + 0.10 * E);
  var g = vec2f(p.x + sin(p.y * 0.15 + T * 0.8) * 1.6, p.y + T * 11.0);
  g.y = g.y + hash1(vec2f(floor(g.x / 24.0), 3.0), 4u) * 40.0;
  g = g / vec2f(24.0, 31.0);
  let r = hash2(g, 5u);
  if (hash1(g, 6u) < 0.14 + 0.5 * E) {
    let radius = mix(1.0, 3.2, r.x * r.x);
    let d = length((fract(g) - vec2f(0.2) - 0.6 * r) * vec2f(24.0, 31.0));
    let rim = 1.0 - smoothstep(0.1, 0.9, abs(d - radius));
    let body = 1.0 - smoothstep(0.0, radius, d);
    c = c + vec3f(0.85, 0.94, 1.0) * (rim * 0.55 + body * 0.12);
  }
  return c;
}

fn tile(pick: f32) -> vec3f {
  if (pick < 0.34) { return vec3f(0.91, 0.53, 0.46); }
  if (pick < 0.67) { return vec3f(0.27, 0.53, 0.70); }
  return vec3f(0.94, 0.73, 0.36);
}

fn blocks(uv: vec2f, p: vec2f) -> vec3f {
  let i = floor(p / 8.0);
  let f = fract(p / 8.0);
  let brick = vec2f(floor((i.x + i.y - 2.0 * floor(i.y / 2.0)) / 2.0), i.y);
  let turn = hash1(brick, 7u) * 9.0 + T * (0.22 + 0.30 * E);
  let step_ = u32(floor(turn)) + 16u;
  var c = mix(tile(hash1(brick, step_)), tile(hash1(brick, step_ + 1u)), smoothstep(0.0, 0.22, fract(turn)));
  let wave = fbm(vec2f(i.x * 0.13 - T * 0.30, i.y * 0.4));
  c = c * (0.52 + 0.26 * E + 0.72 * wave) + vec3f(1.0, 0.95, 0.86) * smoothstep(0.62 - 0.08 * E, 0.80, wave) * (0.10 + 0.30 * E);
  let edge = min(min(f.x, f.y), min(1.0 - f.x, 1.0 - f.y));
  return c * (0.86 + 0.14 * smoothstep(0.0, 0.10, edge));
}

fn matrix_(uv: vec2f, p: vec2f) -> vec3f {
  let i = floor(p / 4.0);
  let f = fract(p / 4.0) - vec2f(0.5);
  let drift = fbm(vec2f(i.x * 0.11 - T * 0.34, i.y * 0.34 + T * 0.05));
  let grain = noise(vec2f(i.x * 0.9 + T * 0.6, i.y * 0.9 - T * 0.4));
  let lit = smoothstep(0.60 - 0.26 * E, 0.86 - 0.22 * E, drift + 0.22 * (grain - 0.5) + 0.14 * uv.x);
  let flicker = step(0.965 - 0.05 * E, hash1(i, 64u + u32(floor(T * 5.0))));
  let level = 0.10 + 0.90 * lit + 0.5 * flicker * (0.3 + 0.7 * lit);
  let square = 1.0 - smoothstep(0.30, 0.40, max(abs(f.x), abs(f.y)));
  return vec3f(0.075, 0.075, 0.082) + vec3f(0.94, 0.95, 0.97) * level * square * 0.92;
}

fn paint(kind: f32, uv: vec2f, p: vec2f) -> vec3f {
  switch (i32(kind + 0.5)) {
    case 1: { return ember(uv, p); }
    case 2: { return stars(uv, p); }
    case 3: { return aurora(uv, p); }
    case 4: { return abyss(uv, p); }
    case 5: { return blocks(uv, p); }
    case 6: { return matrix_(uv, p); }
    default: { return steel(uv, p); }
  }
}

fn capsule(at: vec2f, width: f32, height: f32, radius: f32) -> f32 {
  let middle = vec2f(width * 0.5, nsh.size.y * 0.5);
  let q = abs(at - middle) - vec2f(width, height) * 0.5 + vec2f(radius);
  let d = length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - radius;
  return 1.0 - smoothstep(-0.5, 0.5, d * nsh.scale);
}

fn shade(uv: vec2f) -> vec4f {
  T = uniforms.phase + nsh.time * uniforms.rate;
  E = clamp(uniforms.energy, 0.0, 1.0);
  let at = uv * nsh.size;
  let p = at / max(uniforms.zoom, 0.1);
  let height = mix(nsh.size.y, uniforms.thick, step(0.5, uniforms.thick));
  let radius = height * 0.5;
  var alpha = uniforms.solid;
  var outline = 1.0;
  if (uniforms.fill >= 0.0) {
    let width = clamp(uniforms.fill, 0.0, nsh.size.x);
    let shown = capsule(at, max(width, height), height, radius) * smoothstep(0.0, height, width);
    alpha = max(uniforms.ghost, shown * uniforms.solid);
    outline = capsule(at, nsh.size.x, height, radius);
  }
  if (outline < 0.003) { return vec4f(0.0); }
  var c = paint(uniforms.material, uv, p);
  if (uniforms.blend < 1.0) { c = mix(paint(uniforms.previous, uv, p), c, smoothstep(0.0, 1.0, uniforms.blend)); }
  c = mix(vec3f(dot(c, vec3f(0.3, 0.55, 0.15))), c, mix(0.66, 1.06, E)) * mix(0.68, 1.05, E);
  c = clamp(c, vec3f(0.0), vec3f(1.0));
  let under = uniforms.track.a * (1.0 - alpha);
  let total = max(alpha + under, 0.001);
  return vec4f((c * alpha + uniforms.track.rgb * under) / total, clamp(total * outline, 0.0, 1.0));
}
`;
