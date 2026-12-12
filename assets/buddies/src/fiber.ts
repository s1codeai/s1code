export type Socket = readonly [cx: number, cy: number, radius: number, lookX: number, lookY: number];
type Shape = { path: string; colors: string[]; dye: string; eyes: Socket[]; seed: number; name: string };
export const shapes = {
  cube: {
    name: "方块",
    seed: 9,
    colors: ["54258c", "8144c7", "ab70ed", "ce9bff", "f2ddff"],
    path: "M64 41 L164 33 Q195 31 198 64 L206 163 Q209 196 174 199 L76 206 Q42 209 40 175 L33 78 Q31 44 64 41Z",
    dye: "#a577e3",
    eyes: [[99, 111, 36, 0.53, 0.22]],
  },
  star: {
    name: "五角星",
    seed: 31,
    colors: ["b53604", "e85a08", "ff8b19", "ffb743", "fff0b9"],
    path: "M102 42 Q120 5 139 42 L154 72 Q157 78 166 79 L196 83 C224 86 227 102 209 121 L184 145 Q178 150 181 160 L187 191 C193 221 171 221 153 211 L126 197 Q120 193 113 197 L84 212 C61 225 48 212 53 191 L59 158 Q61 150 54 143 L30 120 C9 101 18 87 43 84 L76 79 Q84 78 88 70Z",
    dye: "#fd811b",
    eyes: [
      [101, 118, 24, 0.43, 0.17],
      [139, 124, 15, -0.16, 0.38],
    ],
  },
  tri: {
    name: "三角形",
    seed: 5,
    colors: ["005165", "008c92", "13cbc2", "5ae9d7", "cdffec"],
    path: "M103 47 C117 22 139 24 151 49 L211 169 Q230 209 189 208 L43 198 C15 196 12 176 29 152Z",
    dye: "#14cec9",
    eyes: [
      [101, 143, 16, 0.52, -0.24],
      [141, 138, 25, 0.02, 0.05],
    ],
  },
  ball: {
    name: "圆球",
    seed: 27,
    colors: ["97183e", "d62c46", "ff5864", "ff9090", "ffe0cb"],
    path: "M36 120 A84 84 0 1 0 204 120 A84 84 0 1 0 36 120Z",
    dye: "#fa686a",
    eyes: [
      [96, 101, 22, 0.25, 0.53],
      [140, 111, 30, -0.43, 0.25],
    ],
  },
  moon: {
    name: "弯月",
    seed: 84,
    colors: ["195497", "248ad1", "66c8fa", "a3e4ff", "eeffff"],
    path: "M117 33 C152 17 158 41 135 66 C100 112 127 153 177 146 C213 141 212 172 182 193 C126 235 43 191 44 125 Q46 57 117 33Z",
    dye: "#7ad1f7",
    eyes: [
      [90, 144, 24, 0.5, -0.27],
      [124, 167, 15.25, 0.28, -0.52],
    ],
  },
  hex: {
    name: "六边形",
    seed: 23,
    colors: ["c56b01", "e9a408", "ffcf19", "ffe775", "fffbd1"],
    path: "M86 41 L153 41 Q170 40 179 57 L209 109 Q216 121 208 134 L177 188 Q170 201 156 201 L82 201 Q67 201 60 188 L30 135 Q21 121 29 107 L61 54 Q69 41 86 41Z",
    dye: "#f9d630",
    eyes: [
      [99, 112, 26, 0.33, 0.33],
      [139, 125, 16.5, -0.38, 0.1],
    ],
  },
  s: {
    name: "S",
    seed: 37,
    colors: ["99165a", "cf2484", "f55cab", "ff9bd2", "ffe0ed"],
    path: "M168 74 C159 53 110 30 85 63 C61 94 94 111 126 119 C169 129 181 158 152 184 C127 205 82 193 72 172",
    dye: "#f45fb0",
    eyes: [
      [105, 61, 20, 0.56, 0.19],
      [138, 56, 14, 0.12, 0.32],
    ],
  },
  one: {
    name: "1",
    seed: 42,
    colors: ["08683d", "13ab62", "47dc86", "91f9ad", "e7ffd6"],
    path: "M65 64 L111 32 C132 17 151 28 151 52 L151 166 L170 166 C199 166 196 211 171 211 L76 211 C48 211 49 166 74 166 L99 166 L99 95 L88 102 C64 118 40 81 65 64Z",
    dye: "#5adf92",
    eyes: [[122, 92, 23.6, -0.58, 0.24]],
  },
} as const satisfies Record<string, Shape>;
export type Buddy = keyof typeof shapes;
export const names = Object.keys(shapes) as Buddy[];
export function rng(seed: number) {
  let s = seed | 0;
  return () => ((s = (Math.imul(1664525, s) + 1013904223) | 0) >>> 0) / 4294967296;
}
const { min, max, sin, cos, sqrt, hypot, floor } = Math;
const clamp = (n: number) => max(0, min(1, n));
function ramp(colors: readonly string[]) {
  const stops = colors.map((s) => [0, 2, 4].map((i) => parseInt(s.slice(i, i + 2), 16)));
  return Array.from({ length: 256 }, (_, i) => {
    const t = (i / 255) * 4,
      k = min(3, floor(t));
    return (
      "#" +
      stops[k]
        .map((v, j) =>
          Math.round(v + (stops[k + 1][j] - v) * (t - k))
            .toString(16)
            .padStart(2, "0"),
        )
        .join("")
    );
  });
}
function field(shape: Buddy) {
  const mask = document.createElement("canvas");
  mask.width = mask.height = 240;
  const ctx = mask.getContext("2d", { willReadFrequently: true })!;
  const path = new Path2D(shapes[shape].path);
  function sample(radius: number) {
    ctx.clearRect(0, 0, 240, 240);
    ctx.filter = radius ? "blur(" + radius + "px)" : "none";
    ctx.lineCap = ctx.lineJoin = "round";
    ctx.lineWidth = 46;
    if (shape === "s") ctx.stroke(path);
    else ctx.fill(path);
    const data = ctx.getImageData(0, 0, 240, 240).data;
    return (x: number, y: number) => data[(floor(x) + floor(y) * 240) * 4 + 3] / 255;
  }
  return { inside: sample(0), edge: sample(6), dome: sample(21) };
}
const fields = new Map<Buddy, ReturnType<typeof field>>();
function tones(shape: Buddy) {
  if (!fields.has(shape)) fields.set(shape, field(shape));
  return fields.get(shape)!;
}
const tiles = new Map<string, HTMLCanvasElement>();
export function paint(canvas: HTMLCanvasElement, key: Buddy, pile: number, side: number, original: boolean) {
  if (side !== 440 || original) return renderCoat(canvas, key, pile, side, original);
  const id = key + "/" + pile;
  let tile = tiles.get(id);
  if (!tile) {
    tile = document.createElement("canvas");
    renderCoat(tile, key, pile, side, original);
    if (tiles.size >= 24) tiles.delete(tiles.keys().next().value!);
    tiles.set(id, tile);
  }
  canvas.width = canvas.height = side;
  canvas.getContext("2d")!.drawImage(tile, 0, 0);
}
function renderCoat(canvas: HTMLCanvasElement, key: Buddy, pile: number, side: number, original: boolean) {
  const { seed, colors } = shapes[key];
  const random = rng(seed),
    shade = ramp(colors);
  const { inside, edge, dome } = tones(key);
  const g = canvas.getContext("2d")!;
  canvas.width = canvas.height = side;
  g.setTransform(side / 240, 0, 0, side / 240, 0, 0);
  g.lineCap = g.lineJoin = "round";
  const tone = (n: number) => shade[Math.round(255 * clamp(n))];
  const a = seed * 0.83;
  function coat(x: number, y: number) {
    const dx = (dome(x - 2, y) - dome(x + 2, y)) * 14;
    const dy = (dome(x, y - 2) - dome(x, y + 2)) * 14;
    const nx = (edge(x - 2, y) - edge(x + 2, y)) * 4;
    const ny = (edge(x, y - 2) - edge(x, y + 2)) * 4;
    const rim = clamp((0.98 - edge(x, y)) * 2.12);
    const cloud =
      0.24 * sin(0.09 * x + 0.022 * y + a) +
      0.16 * cos(0.126 * y - 0.06 * x) +
      0.1 * sin(0.27 * x + 0.177 * y);
    const lay = cloud + 0.15 * sin(y * 0.06) + 0.19 * sin(x * 0.056 + y * 0.026 + a);
    const baseX = sin(lay) + (x - 115) * 0.004;
    const baseY = cos(lay);
    const u = baseX * (1 - rim * 0.87) + nx * 1.3 + dx * 0.23;
    const v = baseY * (1 - rim * 0.87) + ny * 1.3 + dy * 0.23;
    const len = hypot(u, v) || 1;
    const light = (-0.58 * dx - 0.86 * dy + 0.66) / sqrt(1 + dx * dx + dy * dy);
    const radius = hypot((x - 103) * 0.009, (y - 88) * 0.0083);
    const crown = Math.exp(-((x - 89) ** 2 + (y - 67) ** 2) / 3100);
    const roll = 0.063 + 0.072 * crown - 0.115 * radius ** 1.51;
    const diffuse = 0.325 + 0.305 * light - 0.00096 * (y - 115) - 0.0004 * (x - 116) + cloud * 0.07 + roll;
    const surface = diffuse + rim * 0.078;
    const fill = original ? 0 : 0.27 * max(0, 0.48 - surface);
    return { u: u / len, v: v / len, rim, value: surface + fill };
  }
  const base = document.createElement("canvas");
  base.width = base.height = 240;
  const bc = base.getContext("2d")!;
  for (let y = 12; y < 227; y++)
    for (let x = 12; x < 227; x++) {
      if (!inside(x, y)) continue;
      bc.fillStyle = tone(coat(x, y).value - 0.11);
      bc.fillRect(x, y, 1, 1);
    }
  g.drawImage(base, 0, 0);
  if (!pile) return;
  function lock(x: number, y: number, layer: number) {
    const { u, v, rim, value } = coat(x, y);
    const length = (0.63 + random() * 0.72) * (1 - rim * 0.14) * pile;
    const angle =
      Math.atan2(v, u) + (random() - 0.5) * (0.56 + 0.26 * rim) + rim * 0.39 * sin(x * 0.1 + y * 0.09 + a);
    const bend = (random() - 0.5) * 0.6 + 0.144 * sin(x * 0.36 - y * 0.19);
    const lift = (random() - 0.51) * 0.214;
    const width = 1.02 + random() * 1.38;
    const count = layer === 0 ? 2 : layer === 1 ? 5 : 6;
    const spread = layer === 0 ? 1.3 : 0.87;
    for (let i = 0; i < count; i++) {
      const dir = angle + (random() - 0.5) * 0.38;
      const dx = cos(dir),
        dy = sin(dir);
      const dist = length * (0.56 + 0.44 * random()) * (layer === 0 ? 0.76 : layer === 1 ? 0.91 : 1.07);
      const offset = (random() - 0.5) * width * spread;
      const along = (random() - 0.5) * 1.9;
      const ox = x - dy * offset + along * dx;
      const oy = y + dx * offset + along * dy;
      const arc = dist * (bend + (random() - 0.5) * 0.2);
      const tx = ox + dist * dx,
        ty = oy + dist * dy;
      const cx = ox + 0.53 * dist * dx - dy * arc,
        cy = oy + 0.53 * dist * dy + dx * arc;
      const l = value + lift + (random() - 0.5) * 0.14;
      const broad = layer === 0 || (i === 0 && layer === 1);
      g.strokeStyle = tone(l + (broad ? -0.105 : layer === 2 ? 0.014 : 0.02));
      g.globalAlpha = broad ? 0.62 : layer === 2 ? 0.63 : 0.66;
      g.lineWidth = broad
        ? 1.11 + random() * 0.49
        : layer === 2
          ? 0.12 + random() * 0.165
          : 0.27 + random() * 0.38;
      g.beginPath();
      g.moveTo(ox, oy);
      g.quadraticCurveTo(cx, cy, tx, ty);
      g.stroke();
      if (!broad && i % 2 === 0) {
        g.strokeStyle = tone(l + 0.17);
        g.lineWidth = layer === 2 ? 0.135 : 0.22;
        g.globalAlpha = 0.56;
        g.beginPath();
        g.moveTo(0.25 * ox + 0.5 * cx + 0.25 * tx, 0.25 * oy + 0.5 * cy + 0.25 * ty);
        g.quadraticCurveTo((cx + tx) * 0.5, (cy + ty) * 0.5, tx + 0.39 * dx, ty + 0.39 * dy);
        g.stroke();
      }
    }
  }
  for (let layer = 0; layer < 3; layer++) {
    if (layer === 2) {
      const soft = document.createElement("canvas");
      soft.width = soft.height = side;
      const temp = soft.getContext("2d")!;
      temp.filter = "blur(" + side * 0.003 + "px)";
      temp.drawImage(canvas, 0, 0);
      g.clearRect(0, 0, 240, 240);
      g.globalAlpha = 1;
      g.drawImage(soft, 0, 0, 240, 240);
    }
    const density = [0.18, 0.2, 0.24][layer];
    for (let i = 0; i < 207 * 207 * density; i++) {
      const x = 16 + random() * 207,
        y = 16 + random() * 207;
      if (inside(x, y) > 0.55) lock(x, y, layer);
    }
  }
  g.globalAlpha = 1;
}
