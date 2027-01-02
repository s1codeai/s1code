import type { PickIconName } from "./pickIcons";

export type Pose = { x?: number; y?: number; turn?: number; wide?: number; tall?: number; swing?: number; fade?: number };

export type MotionPart = { draw: string; about?: [number, number]; tilt?: number; clipped?: true; move?: (at: number) => Pose };

export type PickMotion = { cycle: number; rest: number; clip?: [number, number, number, number]; parts: MotionPart[] };

const ramp = (at: number, from: number, to: number) => {
  const part = Math.max(0, Math.min(1, (at - from) / (to - from)));
  return part * part * (3 - 2 * part);
};
const pulse = (at: number, from: number, top: number, to: number) => ramp(at, from, top) * (1 - ramp(at, top, to));
const lead = (at: number) => pulse(at, 0, 0.416, 1);
const follow = (at: number) => pulse(at, 0.075, 0.49, 1);

const flaskTilt = (at: number) => 24 * lead(at);

function flaskLevel(at: number): Pose {
  const angle = flaskTilt(at) * Math.PI / 180;
  const sin = Math.sin(angle);
  const cos = Math.cos(angle);
  const left = -3.696 / (cos - 0.592 * sin);
  const right = 3.696 / (cos + 0.592 * sin);
  return { x: -1.5 * lead(at) + 2.875 * sin + (left + right) / 2, y: 2.875 * (1 - cos), wide: (right - left) / 7.392 };
}

const leafTilt = -29;
const leafTurn = (at: number) => Math.PI * ramp(at, 0.14, 0.86);
const leafAcross = (at: number) => 6.25 * Math.cos(leafTurn(at));
const leafUp = (at: number) => 1.75 - 6.25 * Math.sin(leafTurn(at)) * Math.tan(leafTilt * Math.PI / 180);
const leafStands = (at: number) => 1 - ramp(Math.abs(leafAcross(at)), 2.6, 3.8);

const leaf = (at: number): Pose => ({
  swing: leafTurn(at) * 180 / Math.PI,
  fade: ramp(at, 0, 0.16) * (1 - ramp(at, 0.84, 1)) * (1 - leafStands(at)),
});

const leafTop = (at: number): Pose => ({ turn: 180 + Math.atan2(leafAcross(at), leafUp(at)) * 180 / Math.PI, fade: leafStands(at) });
const leafSide = (at: number): Pose => ({ x: leafAcross(at), y: -leafUp(at), fade: leafStands(at) * ramp(Math.abs(leafAcross(at)), 0.7, 1.5) });

const pin = (x: number, y: number): Pose => ({ x, y, fade: ramp(Math.abs(x + y), 0, 0.2) });

function pull(at: number, side: 1 | -1): Pose {
  const turn = 28 * lead(at);
  const angle = turn * Math.PI / 180;
  const reach = side * 1.42 * follow(at);
  return { x: reach * (Math.cos(angle) + Math.sin(angle)), y: reach * (Math.sin(angle) - Math.cos(angle)), turn };
}

function blade(at: number, side: 1 | -1): Pose {
  const turn = -28 * lead(at);
  const angle = turn * Math.PI / 180;
  const gap = side * 1.32 * (1 - follow(at));
  return { x: -Math.sin(angle) * gap, y: Math.cos(angle) * gap, turn, fade: follow(at) };
}

export const pickMotions: Record<PickIconName, PickMotion> = {
  layers: {
    cycle: 3000,
    rest: 860,
    parts: [
      { draw: '<path d="M8 1.875 14.125 5.125 8 8.375 1.875 5.125Z"/>', about: [1.875, 5.125], move: (at) => ({ y: -0.35 * lead(at), turn: -18 * lead(at) }) },
      { draw: '<path d="M1.875 8.125 8 11.375 14.125 8.125"/>', about: [1.875, 8.125], move: (at) => ({ y: -0.18 * follow(at), turn: -5 * follow(at) }) },
      { draw: '<path d="M1.875 11.125 8 14.375 14.125 11.125"/>', move: (at) => ({ y: 1.1 * follow(at) }) },
    ],
  },
  bolt: {
    cycle: 2900,
    rest: 840,
    parts: [
      { draw: '<path d="M9.125 1.625L3.625 9.375L7.375 9.375L6.875 14.375L12.375 6.625L8.625 6.625Z"/>', about: [8, 5], move: (at) => ({ x: -1.12 * lead(at), y: 2.28 * lead(at), turn: -4 * lead(at), wide: 1 - 0.13 * follow(at), tall: 1 + 0.185 * lead(at) }) },
    ],
  },
  gauge: {
    cycle: 3200,
    rest: 820,
    parts: [
      { draw: '<path d="M3.375 13.375A6.375 6.375 0 1 1 12.625 13.375"/><path d="M6.125 13.375H9.875"/>' },
      { draw: '<path d="M8 8.875 10.875 6"/>', about: [8, 8.875], move: (at) => ({ turn: -103 * lead(at) }) },
    ],
  },
  trend: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<path d="M1.875 11.875 6.125 7.625 8.875 10.375"/>' },
      { draw: '<path d="M8.875 10.375 14.125 5.125"/>', about: [8.875, 10.375], move: (at) => ({ wide: 1 - 0.28 * lead(at), tall: 1 + 0.64 * lead(at) }) },
      { draw: '<path d="M10.125 4.625H14.125V8.625"/>', about: [14.125, 4.625], move: (at) => ({ x: -1.47 * lead(at), y: -3.36 * lead(at), turn: -21 * lead(at) }) },
    ],
  },
  rocket: {
    cycle: 3000,
    rest: 800,
    parts: [
      {
        draw: '<path d="M8.125 1.625A8.5 8.5 0 0 1 11.125 7.875V11.375H5.125V7.875A8.5 8.5 0 0 1 8.125 1.625Z"/><path d="M5.125 7.875 2.625 10.375V13.375L5.125 11.375"/><path d="M11.125 7.875 13.625 10.375V13.375L11.125 11.375"/><circle cx="8.125" cy="7" r="1" fill="black" stroke="none"/>',
        about: [8, 11],
        move: (at) => {
          const height = pulse(at, 0.065, 0.46, 1);
          return { x: 0.55 * height, y: -3.65 * height, turn: 6 * height };
        },
      },
      {
        draw: '<path d="M8.125 13.375V14.375"/>',
        about: [8, 13.375],
        move: (at) => {
          const height = pulse(at, 0.065, 0.46, 1);
          return { x: 0.31 * height, y: -3.65 * height, turn: 6 * height, tall: 1 + 1.87 * pulse(at, 0, 0.32, 0.87) };
        },
      },
    ],
  },
  flag: {
    cycle: 3100,
    rest: 820,
    parts: [
      { draw: '<path d="M3.125 14.375V1.875"/>' },
      { draw: '<path d="M3.125 1.875H12.875L10.625 5.125 12.875 8.375H3.125"/>', about: [3.125, 1.875], move: (at) => ({ y: 0.48 * follow(at), wide: 1 - 0.48 * lead(at), tall: 1 + 0.23 * follow(at) }) },
    ],
  },
  target: {
    cycle: 3100,
    rest: 860,
    parts: [
      {
        draw: '<circle cx="8" cy="8" r="6.375"/>',
        move: (at) => {
          const shift = pulse(at, 0.15, 0.55, 1);
          return { x: 1.88 * shift, y: -1.55 * shift };
        },
      },
      { draw: '<circle cx="8" cy="8" r="3.25"/>', move: (at) => ({ x: 2.41 * follow(at), y: -2.04 * follow(at) }) },
      { draw: '<circle cx="8" cy="8" r="1" fill="black" stroke="none"/>', move: (at) => ({ x: 2.8 * lead(at), y: -2.38 * lead(at) }) },
    ],
  },
  box: {
    cycle: 3200,
    rest: 830,
    parts: [
      { draw: '<path d="M2.375 4.75V11.25L8.125 14.375 13.875 11.25V4.75"/><path d="M2.375 4.75 8.125 7.875 13.875 4.75"/><path d="M8.125 7.875V14.375"/>', move: (at) => ({ y: 1.15 * lead(at) }) },
      { draw: '<path d="M2.375 4.75 8.125 1.625 13.875 4.75 8.125 7.875Z"/>', about: [2.375, 4.75], move: (at) => ({ y: 1.15 * lead(at), turn: -31 * lead(at), tall: 1 - 0.25 * lead(at) }) },
      { draw: '<path d="M2.375 4.75 8.125 1.625 13.875 4.75"/>', move: (at) => ({ y: 1.15 * lead(at), fade: 0.72 * lead(at) }) },
    ],
  },
  bug: {
    cycle: 3100,
    rest: 850,
    parts: [
      { draw: '<path d="M4.875 6.125H11.125V10.125A3.125 3.125 0 0 1 4.875 10.125Z"/><path d="M5.875 6.125V4.5A2.125 2.125 0 0 1 10.125 4.5V6.125"/>', move: (at) => ({ y: -2.35 * follow(at) }) },
      { draw: '<path d="M4.875 8.625H1.875M11.125 8.625H14.125"/>', move: (at) => ({ y: -2.35 * follow(at), wide: 1 - 0.26 * lead(at) }) },
      { draw: '<path d="M4.875 6.5 2.625 4.25M11.125 6.5 13.375 4.25"/>', about: [8, 6.5], move: (at) => ({ y: -2.35 * follow(at), wide: 1 - 0.31 * lead(at), tall: 1 + 0.72 * lead(at) }) },
      { draw: '<path d="M5.375 11.5 3.125 13.75M10.625 11.5 12.875 13.75"/>', about: [8, 11.5], move: (at) => ({ y: -2.35 * follow(at), wide: 1 + 0.18 * follow(at), tall: 1 + 0.64 * follow(at) }) },
    ],
  },
  code: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<path d="M5.796 4.088L1.884 8L5.796 11.912"/>', move: (at) => ({ x: -2.94 * lead(at), wide: 1 - 0.12 * lead(at), tall: 1 + 0.47 * lead(at) }) },
      { draw: '<path d="M10.204 4.088L14.116 8L10.204 11.912"/>', move: (at) => ({ x: 2.94 * lead(at), wide: 1 - 0.12 * lead(at), tall: 1 + 0.47 * lead(at) }) },
    ],
  },
  terminal: {
    cycle: 3000,
    rest: 850,
    clip: [2.4, 3.4, 11.2, 9.2],
    parts: [
      { draw: '<rect x="1.625" y="2.625" width="12.75" height="10.75" rx="1.375"/>' },
      { draw: '<path d="M4.588 6.088L6.5 8L4.588 9.912"/><path d="M8.625 9.875L11.375 9.875"/>', clipped: true, move: (at) => ({ y: -7.2 * ramp(at, 0, 1), fade: 1 - ramp(at, 0.37, 0.71) }) },
      { draw: '<path d="M4.588 6.088L6.5 8L4.588 9.912"/><path d="M8.625 9.875L11.375 9.875"/>', clipped: true, move: (at) => ({ y: 7.2 * (1 - ramp(at, 0, 1)), fade: ramp(at, 0.25, 0.62) }) },
    ],
  },
  database: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<path d="M2.625 4A5.375 2.25 0 0 1 13.375 4A5.375 2.25 0 0 1 2.625 4Z"/>', move: (at) => ({ y: -3.4 * lead(at) }) },
      { draw: '<path d="M2.625 4V12A5.375 2.25 0 0 0 13.375 12V4"/>', about: [8, 14], move: (at) => ({ tall: 1 + 0.34 * lead(at) }) },
      { draw: '<path d="M2.625 8A5.375 2.25 0 0 0 13.375 8"/>', move: (at) => ({ y: -1.45 * follow(at) }) },
    ],
  },
  server: {
    cycle: 3100,
    rest: 820,
    parts: [
      { draw: '<rect x="1.875" y="2.375" width="12.25" height="4.25" rx="1.375"/><circle cx="4.75" cy="4.5" r="0.875" fill="black" stroke="none"/>', move: (at) => ({ x: -2.72 * lead(at), y: -1.68 * lead(at), turn: -4 * lead(at) }) },
      { draw: '<rect x="1.875" y="9.375" width="12.25" height="4.25" rx="1.375"/><circle cx="4.75" cy="11.5" r="0.875" fill="black" stroke="none"/>', move: (at) => ({ x: 1.14 * follow(at), y: 1.16 * follow(at), wide: 1 - 0.12 * follow(at) }) },
    ],
  },
  chip: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<rect x="3.625" y="3.625" width="8.75" height="8.75" rx="1.375"/><rect x="6.375" y="6.375" width="3.25" height="3.25"/><path d="M6.125 3.625V1.625M9.875 3.625V1.625M6.125 14.375V12.375M9.875 14.375V12.375M3.625 6.125H1.625M3.625 9.875H1.625M14.375 6.125H12.375M14.375 9.875H12.375"/>' },
      { draw: '<path d="M6.125 3.625V1.625M9.875 3.625V1.625"/>', move: (at) => pin(0, -2.98 * lead(at)) },
      { draw: '<path d="M6.125 14.375V12.375M9.875 14.375V12.375"/>', move: (at) => pin(0, 2.98 * lead(at)) },
      { draw: '<path d="M3.625 6.125H1.625M3.625 9.875H1.625"/>', move: (at) => pin(-2.98 * follow(at), 0) },
      { draw: '<path d="M14.375 6.125H12.375M14.375 9.875H12.375"/>', move: (at) => pin(2.98 * follow(at), 0) },
    ],
  },
  shield: {
    cycle: 3100,
    rest: 880,
    parts: [
      { draw: '<path d="M8 1.625L13.375 3.375V6A9.212 9.212 0 0 1 8 14.375A9.212 9.212 0 0 1 2.625 6V3.375Z"/>', about: [8, 14.375], move: (at) => ({ x: -0.82 * lead(at), y: 0.34 * follow(at), turn: 24 * lead(at) }) },
    ],
  },
  lock: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<rect x="2.875" y="6.875" width="10.25" height="7.25" rx="1.375"/><circle cx="8" cy="10.5" r="1" fill="black" stroke="none"/>', move: (at) => ({ y: 1.2 * lead(at) }) },
      { draw: '<path d="M5.125 6.875V4.625A2.875 2.875 0 0 1 10.875 4.625V6.875"/>', about: [5.125, 6.875], move: (at) => ({ y: 1.2 * lead(at), turn: -60 * lead(at) }) },
    ],
  },
  key: {
    cycle: 3000,
    rest: 810,
    parts: [
      { draw: '<circle cx="5.25" cy="10.75" r="3.125"/><path d="M7.5 8.5 13.875 2.125"/><path d="M11 5 13.375 7.375"/>', about: [12.5, 3.5], move: (at) => ({ turn: -22 * lead(at) }) },
    ],
  },
  globe: {
    cycle: 3200,
    rest: 850,
    parts: [
      { draw: '<circle cx="8" cy="8" r="6.375"/>' },
      { draw: '<path d="M1.625 8.125L14.375 8.125"/>', move: (at) => ({ turn: -47 * lead(at) }) },
      { draw: '<path d="M8 1.625A2.75 6.375 0 0 1 8 14.375A2.75 6.375 0 0 1 8 1.625Z"/>', move: (at) => ({ turn: -47 * lead(at), wide: 1 + 0.26 * follow(at) }) },
    ],
  },
  link: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<path d="M6.25 9.75 9.75 6.25"/><path d="M7.25 4.75 8.75 3.25A2.828 2.828 0 0 1 12.75 7.25L11.25 8.75"/>', move: (at) => pull(at, 1) },
      { draw: '<path d="M6.25 9.75 9.75 6.25"/><path d="M8.75 11.25 7.25 12.75A2.828 2.828 0 0 1 3.25 8.75L4.75 7.25"/>', move: (at) => pull(at, -1) },
    ],
  },
  plug: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<path d="M4.125 5.625H12.125V8.125A4 4 0 0 1 4.125 8.125Z"/><path d="M6.125 5.625V1.875M10.125 5.625V1.875"/><path d="M8.125 12.125V14.375"/>', move: (at) => ({ y: -3.19 * lead(at) }) },
      { draw: '<path d="M8.125 12.125V14.375"/>', move: (at) => ({ y: -1.03 * lead(at) }) },
    ],
  },
  phone: {
    cycle: 3100,
    rest: 820,
    clip: [5, 2.5, 6.25, 8.15],
    parts: [
      { draw: '<rect x="4.125" y="1.625" width="7.75" height="12.75" rx="1.375"/><path d="M7.125 11.875H8.875"/>', move: (at) => ({ y: -1.06 * follow(at) }) },
      { draw: '<path d="M6.375 9.5H9.875M6.375 12H8.625"/>', clipped: true, move: (at) => ({ y: -5.08 * lead(at) - 1.06 * follow(at), fade: ramp(lead(at), 0.18, 0.48) }) },
    ],
  },
  shapes: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<path d="M8 1.875 10.875 6.625H5.125Z"/>', about: [8, 5], move: (at) => ({ y: -3.1 * follow(at), turn: -20 * follow(at) }) },
      { draw: '<rect x="2.125" y="9.125" width="4.75" height="4.75" rx="0.5"/>', about: [4.5, 11.5], move: (at) => ({ x: -1.44 * lead(at), turn: -32 * lead(at) }) },
      { draw: '<circle cx="11.5" cy="11.5" r="2.5"/>', move: (at) => ({ x: 1.58 * lead(at), y: -0.6 * lead(at) }) },
    ],
  },
  palette: {
    cycle: 3100,
    rest: 810,
    parts: [
      { draw: '<path d="M8 14.375A6.375 6.375 0 1 1 14.375 8A2.125 2.125 0 0 1 12.25 10.125H10.625A1.5 1.5 0 0 0 9.125 11.625V13.25A1.125 1.125 0 0 1 8 14.375Z"/><circle cx="5" cy="8.625" r="1" fill="black" stroke="none"/><circle cx="6.375" cy="5.125" r="1" fill="black" stroke="none"/><circle cx="10.125" cy="5.375" r="1" fill="black" stroke="none"/>', about: [9.125, 11.625], move: (at) => ({ turn: 34 * lead(at) }) },
    ],
  },
  layout: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<rect x="1.875" y="2.375" width="12.25" height="11.25" rx="1.375"/>' },
      { draw: '<path d="M1.875 6.125H14.125"/>', move: (at) => ({ y: -1.12 * follow(at) }) },
      { draw: '<path d="M6.125 6.125V13.625"/>', about: [8, 13.625], move: (at) => ({ x: 4.68 * lead(at), tall: 1 + 0.1493 * follow(at) }) },
    ],
  },
  hammer: {
    cycle: 2900,
    rest: 810,
    parts: [
      { draw: '<path d="M8.625 2.779A0.6 0.6 0 0 1 9.473 2.779L13.221 6.527A0.6 0.6 0 0 1 13.221 7.375L12.125 8.471A0.6 0.6 0 0 1 11.277 8.471L7.529 4.723A0.6 0.6 0 0 1 7.529 3.875Z"/><path d="M9.403 6.597L2.625 13.375"/>', about: [3.3, 12.7], move: (at) => ({ turn: -26 * pulse(at, 0, 0.56, 1) }) },
    ],
  },
  flask: {
    cycle: 3200,
    rest: 860,
    parts: [
      {
        draw: '<path d="M6.375 1.875V6.125L2.75 12.25A1.375 1.375 0 0 0 3.95 14.375H12.05A1.375 1.375 0 0 0 13.25 12.25L9.625 6.125V1.875"/><path d="M5.125 1.875H10.875"/>',
        about: [8, 12.5],
        move: (at) => ({ x: -1.5 * lead(at), turn: flaskTilt(at) }),
      },
      { draw: '<path d="M4.375 9.625H11.625"/>', about: [8, 9.625], move: flaskLevel },
    ],
  },
  bulb: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<path d="M5.875 10.625A4.625 4.625 0 1 1 10.125 10.625V11.875H5.875Z"/>', about: [8, 12.75], move: (at) => ({ turn: 20 * lead(at) }) },
      { draw: '<path d="M6.625 14.375H9.375"/>' },
      { draw: '<path d="M6.25 6.625 8 8.375 9.75 6.625"/>', about: [8, 12.75], move: (at) => ({ turn: 20 * lead(at), fade: follow(at) }) },
    ],
  },
  book: {
    cycle: 3200,
    rest: 900,
    clip: [-2, -5, 20, 7],
    parts: [
      { draw: '<path d="M8.125 4.375A1.75 1.75 0 0 0 6.375 2.625H1.875V11.875H6.5A1.625 1.625 0 0 1 8.125 13.5A1.625 1.625 0 0 1 9.75 11.875H14.375V2.625H9.875A1.75 1.75 0 0 0 8.125 4.375Z"/><path d="M8.125 4.375V13.5"/>' },
      { draw: '<path d="M8.125 13.5A1.625 1.625 0 0 1 9.75 11.875H14.375V2.625H9.875A1.75 1.75 0 0 0 8.125 4.375"/>', about: [8.125, 4.375], tilt: leafTilt, move: leaf },
      { draw: '<path d="M8.125 4.375V9.55"/>', about: [8.125, 4.375], move: leafTop },
      { draw: '<path d="M8.125 4.375V11.875"/>', clipped: true, move: leafSide },
    ],
  },
  cap: {
    cycle: 3200,
    rest: 860,
    parts: [
      { draw: '<path d="M8 2.875 14.375 6.125 8 9.375 1.625 6.125Z"/><path d="M4.375 7.75V11.375A5.8 5.8 0 0 0 11.625 11.375V7.75"/>', move: (at) => ({ x: 0.65 * lead(at), y: -3.24 * lead(at), turn: 21 * follow(at) }) },
    ],
  },
  note: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<path d="M3.5 2.375H12.5A1.375 1.375 0 0 1 13.875 3.75V9.625L9.625 13.875H3.5A1.375 1.375 0 0 1 2.125 12.5V3.75A1.375 1.375 0 0 1 3.5 2.375Z"/><path d="M13.875 9.625H9.625V13.875"/>', about: [5.25, 2.375], move: (at) => ({ x: 0.55 * lead(at), y: -0.31 * lead(at), turn: 19 * lead(at), tall: 1 - 0.21 * follow(at) }) },
    ],
  },
  calendar: {
    cycle: 3100,
    rest: 810,
    clip: [2.375, 6.875, 11.25, 7.25],
    parts: [
      { draw: '<rect x="2.375" y="3.125" width="11.25" height="11" rx="1.375"/><path d="M2.375 6.875H13.625"/><path d="M5.375 1.625V4.375M10.625 1.625V4.375"/>' },
      { draw: '<path d="M8.525 9.025H15.25M8.525 9.025V15.25"/>', clipped: true, move: (at) => ({ x: 5.1 * (1 - lead(at)), y: 5.1 * (1 - lead(at)), fade: ramp(lead(at), 0.03, 0.31) }) },
      { draw: '<path d="M7.575 15.075 14.575 8.075"/>', clipped: true, move: (at) => ({ x: 2.55 * (1 - lead(at)), y: 2.55 * (1 - lead(at)), fade: ramp(lead(at), 0.03, 0.31) }) },
    ],
  },
  clock: {
    cycle: 3100,
    rest: 820,
    parts: [
      { draw: '<circle cx="8" cy="8" r="6.375"/>' },
      { draw: '<path d="M8.125 4.375V8.125"/>', about: [8.125, 8.125], move: (at) => ({ turn: 90 * lead(at) }) },
      { draw: '<path d="M8.125 8.125L10.375 9.625"/>', about: [8.125, 8.125], move: (at) => ({ turn: 7.5 * follow(at) }) },
    ],
  },
  mail: {
    cycle: 3100,
    rest: 820,
    parts: [
      { draw: '<rect x="1.875" y="3.125" width="12.25" height="9.75" rx="1.375"/>', move: (at) => ({ y: 2.61 * lead(at) }) },
      { draw: '<path d="M2.375 4.625 8 9 13.625 4.625"/>', about: [8, 4.625], move: (at) => ({ y: 1.29 * lead(at), tall: 1 - 1.75 * lead(at) }) },
      { draw: '<path d="M4.5 7.25H11.5M4.5 10H9"/>', move: (at) => ({ y: 2.36 * lead(at), fade: follow(at) }) },
    ],
  },
  megaphone: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<path d="M2.125 5.625V9.375H4.875L11.875 12.625V2.375L4.875 5.625Z"/><path d="M4.875 9.375V11.875A1.5 1.5 0 0 0 7.875 11.875V10.875"/>', about: [5, 10], move: (at) => ({ turn: -24 * lead(at) }) },
      { draw: '<path d="M14.125 6.375V8.625"/>', about: [14.125, 7.5], move: (at) => ({ x: 2.81 * follow(at), y: -1.4 * lead(at), turn: -13 * lead(at) }) },
    ],
  },
  people: {
    cycle: 3100,
    rest: 800,
    parts: [
      { draw: '<circle cx="6" cy="5" r="2.625"/><path d="M1.625 13.625A4.6 4.6 0 0 1 10.375 13.625"/>', move: (at) => ({ x: -1.53 * lead(at), y: 1.1 * lead(at) }) },
      { draw: '<path d="M10.75 2.625A2.625 2.625 0 0 1 10.75 7.375"/><path d="M12.375 10.125A4.6 4.6 0 0 1 14.375 13.625"/>', move: (at) => ({ x: 2.33 * follow(at), y: -2.33 * follow(at) }) },
    ],
  },
  briefcase: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<rect x="1.875" y="4.875" width="12.25" height="8.75" rx="1.375"/><path d="M1.875 8.875H14.125"/>', move: (at) => ({ y: -3.32 * follow(at) }) },
      { draw: '<path d="M5.625 4.875V3.25A0.875 0.875 0 0 1 6.5 2.375H9.5A0.875 0.875 0 0 1 10.375 3.25V4.875"/>', about: [8, 4.875], move: (at) => ({ y: -3.32 * follow(at), tall: 1 + 0.32 * lead(at) }) },
    ],
  },
  bank: {
    cycle: 3200,
    rest: 860,
    parts: [
      { draw: '<path d="M1.875 6.125 8.125 2.125 14.375 6.125Z"/>', move: (at) => ({ y: -3.48 * lead(at) }) },
      { draw: '<path d="M4.125 8.625V11.125M8.125 8.625V11.125M12.125 8.625V11.125"/>', about: [8, 11.125], move: (at) => ({ tall: 1 + 1.392 * lead(at) }) },
      { draw: '<path d="M1.875 13.625H14.375"/>' },
    ],
  },
  card: {
    cycle: 2900,
    rest: 820,
    parts: [
      { draw: '<rect x="1.875" y="3.125" width="12.25" height="9.75" rx="1.375"/><path d="M1.875 6.375H14.125"/><path d="M4.625 10.125H7.375"/>', move: (at) => ({ x: 3.45 * lead(at), y: -0.68 * lead(at), turn: -13 * lead(at), wide: 0.91 + 0.09 * (1 - lead(at)) }) },
    ],
  },
  bag: {
    cycle: 3200,
    rest: 880,
    parts: [
      { draw: '<path d="M3.125 5.125H12.875L13.625 14.125H2.375Z"/>', about: [8, 5.125], move: (at) => ({ y: -1.12 * lead(at), turn: -20 * follow(at) }) },
      { draw: '<path d="M5.625 7.625V4A2.375 2.375 0 0 1 10.375 4V7.625"/>', about: [8, 5.125], move: (at) => ({ y: -1.12 * lead(at), tall: 1 + 0.27 * lead(at) }) },
    ],
  },
  gift: {
    cycle: 3100,
    rest: 820,
    parts: [
      { draw: '<path d="M2.875 7.375H13.375V14.125H2.875Z"/><path d="M8.125 7.375V14.125"/>', move: (at) => ({ y: 0.72 * follow(at) }) },
      { draw: '<rect x="1.875" y="4.625" width="12.5" height="2.75"/><path d="M8.125 4.625A2.75 2.75 0 0 0 5.375 1.875A1.375 1.375 0 0 0 5.375 4.625M8.125 4.625A2.75 2.75 0 0 1 10.875 1.875A1.375 1.375 0 0 1 10.875 4.625"/><path d="M8.125 4.625V7.375"/>', about: [8, 6], move: (at) => ({ y: -3.08 * lead(at), turn: -12 * follow(at) }) },
    ],
  },
  camera: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<path d="M3.25 4.625H4.625L5.875 2.875H10.125L11.375 4.625H12.75A1.375 1.375 0 0 1 14.125 6V11.75A1.375 1.375 0 0 1 12.75 13.125H3.25A1.375 1.375 0 0 1 1.875 11.75V6A1.375 1.375 0 0 1 3.25 4.625Z"/><circle cx="8" cy="8.625" r="2.25"/>', about: [8, 8.625], move: (at) => ({ turn: -28 * lead(at) }) },
      { draw: '<path d="M6.6 8.625H9.4"/>', about: [8, 8.625], move: (at) => blade(at, 1) },
      { draw: '<path d="M6.6 8.625H9.4"/>', about: [8, 8.625], move: (at) => blade(at, -1) },
    ],
  },
  image: {
    cycle: 3200,
    rest: 830,
    clip: [1.95, 2.55, 12.1, 10.8],
    parts: [
      { draw: '<rect x="1.875" y="2.375" width="12.25" height="11.25" rx="1.375"/>' },
      { draw: '<circle cx="5.375" cy="5.875" r="1" fill="black" stroke="none"/>', clipped: true, move: (at) => ({ x: 4.2 * follow(at), y: -0.98 * lead(at) }) },
      { draw: '<path d="M2.375 12.25 6.125 8.875 8.25 10.75 10.875 7.875 14.125 11.125"/>', clipped: true, move: (at) => ({ x: -3.52 * lead(at), y: 0.71 * follow(at), wide: 1 + 0.15 * lead(at) }) },
    ],
  },
  film: {
    cycle: 3000,
    rest: 850,
    clip: [2.3, 3.5, 11.4, 9],
    parts: [
      { draw: '<rect x="1.875" y="2.875" width="12.25" height="10.25" rx="1.375"/>' },
      { draw: '<path d="M6.625 5.75V10.25L10.375 8Z"/>', clipped: true, move: (at) => ({ x: 7.5 * ramp(at, 0, 1), fade: 1 - ramp(at, 0.36, 0.74) }) },
      { draw: '<path d="M6.625 5.75V10.25L10.375 8Z"/>', clipped: true, move: (at) => ({ x: -7.5 * (1 - ramp(at, 0, 1)), fade: ramp(at, 0.26, 0.64) }) },
    ],
  },
  mic: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<rect x="5.875" y="1.625" width="4.5" height="7.5" rx="2.25"/>', about: [8.125, 7.75], move: (at) => ({ turn: 39 * lead(at) }) },
      { draw: '<path d="M3.5 7.375A4.625 4.625 0 0 0 12.75 7.375"/><path d="M8.125 12V14.375"/>' },
    ],
  },
  music: {
    cycle: 3100,
    rest: 820,
    parts: [
      { draw: '<circle cx="4.375" cy="12" r="2"/>', move: (at) => ({ y: -3.84 * pulse(at, 0, 0.33, 0.79) }) },
      { draw: '<circle cx="11.375" cy="10.5" r="2"/>', move: (at) => ({ y: -3.84 * pulse(at, 0.2, 0.62, 1) }) },
      { draw: '<path d="M6.375 12V3.625"/>', about: [6.375, 3.625], move: (at) => ({ tall: 1 - 3.84 * pulse(at, 0, 0.33, 0.79) / 8.375 }) },
      { draw: '<path d="M6.375 3.625L13.375 2.125"/>' },
      { draw: '<path d="M13.375 2.125V10.5"/>', about: [13.375, 2.125], move: (at) => ({ tall: 1 - 3.84 * pulse(at, 0.2, 0.62, 1) / 8.375 }) },
    ],
  },
  headphones: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<path d="M2.375 11.125V8A5.625 5.625 0 0 1 13.625 8V11.125"/>', about: [8, 11.125], move: (at) => ({ wide: 1 + 0.43 * lead(at), tall: 1 - 0.23 * lead(at) }) },
      { draw: '<rect x="2.375" y="9.125" width="2.5" height="4.25" rx="0.875"/>', about: [2.375, 11.125], move: (at) => ({ x: -2.419 * lead(at), turn: 19 * follow(at) }) },
      { draw: '<rect x="11.125" y="9.125" width="2.5" height="4.25" rx="0.875"/>', about: [13.625, 11.125], move: (at) => ({ x: 2.419 * lead(at), turn: -19 * follow(at) }) },
    ],
  },
  gamepad: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<path d="M5.125 4.125H10.875A3.5 3.5 0 0 1 14.375 7.625V9.875A2.125 2.125 0 0 1 10.6 11.2L10 10.375H6L5.4 11.2A2.125 2.125 0 0 1 1.625 9.875V7.625A3.5 3.5 0 0 1 5.125 4.125Z"/><circle cx="10.75" cy="7.125" r="1" fill="black" stroke="none"/>', move: (at) => ({ turn: -27 * lead(at) }) },
      { draw: '<path d="M5.625 5.75V8.5M4.25 7.125H7"/>', move: (at) => ({ y: 0.78 * follow(at), turn: -27 * lead(at), wide: 1 - 0.21 * follow(at), tall: 1 - 0.21 * follow(at) }) },
    ],
  },
  home: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<path d="M2.625 6.875 8 2.125 13.375 6.875V13.125A1 1 0 0 1 12.375 14.125H3.625A1 1 0 0 1 2.625 13.125Z"/><path d="M6.375 14.125V10.375M9.625 14.125V10.375"/>' },
      { draw: '<path d="M6.375 14.125V10.375H9.625V14.125"/>', move: (at) => ({ y: -3.52 * lead(at) }) },
    ],
  },
  place: {
    cycle: 3100,
    rest: 820,
    parts: [
      { draw: '<path d="M8 14.375 4.2 9.9A5 5 0 1 1 11.8 9.9Z"/>', about: [8, 6.625], move: (at) => ({ y: -3.85 * lead(at), wide: 1 + 0.06 * follow(at), tall: 1 - 0.12 * lead(at) }) },
      { draw: '<circle cx="8" cy="6.625" r="1.75"/>', move: (at) => ({ y: -3.85 * lead(at) }) },
    ],
  },
  compass: {
    cycle: 3200,
    rest: 840,
    parts: [
      { draw: '<circle cx="8" cy="8" r="6.375"/>' },
      { draw: '<path d="M10.875 5.125 9.25 9.25 5.125 10.875 6.75 6.75Z"/>', move: (at) => ({ turn: -85 * lead(at) }) },
    ],
  },
  send: {
    cycle: 3200,
    rest: 810,
    parts: [
      {
        draw: '<path d="M14.125 1.875 9.875 14.125 7 9 1.875 6.125Z"/><path d="M14.125 1.875 7 9"/>',
        about: [7, 9],
        move: (at) => {
          const arc = ramp(at, 0, 1) * Math.PI;
          return { x: -2.1 * Math.sin(arc), y: -2.6 * Math.sin(arc) * Math.cos(arc) - 0.8 * Math.sin(arc), turn: -21 * lead(at) };
        },
      },
    ],
  },
  mountain: {
    cycle: 3200,
    rest: 820,
    parts: [
      { draw: '<path d="M1.625 12.625 6.25 3.375 9.125 8.75"/>', about: [8, 12.625], move: (at) => ({ tall: 1 + 0.42 * lead(at) }) },
      { draw: '<path d="M9.125 8.75 10.5 6.5 14.375 12.625"/>', about: [9.125, 12.625], move: (at) => ({ tall: 1 + 0.42 * lead(at) }) },
      { draw: '<path d="M1.625 12.625H14.375"/>' },
    ],
  },
  sun: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<circle cx="8.125" cy="8.125" r="2.875"/>', move: (at) => ({ y: -1.82 * lead(at) }) },
      { draw: '<path d="M8.125 1.75V2.75M8.125 13.5V14.375M1.75 8.125H2.75M13.5 8.125H14.375M3.625 3.625 4.325 4.325M11.925 11.925 12.625 12.625M12.625 3.625 11.925 4.325M4.325 11.925 3.625 12.625"/>', about: [8.125, 8.125], move: (at) => ({ y: -1.82 * lead(at), turn: 32 * follow(at) }) },
    ],
  },
  moon: {
    cycle: 3200,
    rest: 840,
    parts: [
      { draw: '<path d="M13.875 9.625A6.125 6.125 0 1 1 6.375 2.125A4.875 4.875 0 0 0 13.875 9.625Z"/>', move: (at) => ({ x: 1.5 * lead(at), y: -2.45 * lead(at), turn: -31 * lead(at) }) },
    ],
  },
  flame: {
    cycle: 2900,
    rest: 800,
    parts: [
      { draw: '<path d="M8.125 1.625C8.375 4.375 12.625 5.875 12.625 9.75A4.625 4.625 0 0 1 3.375 9.75C3.375 8 4.25 6.75 5.25 5.875 5.5 6.875 6 7.375 6.75 7.625 6.375 5.25 6.625 3 8.125 1.625Z"/>', about: [8.125, 14.375], move: (at) => ({ turn: 17 * follow(at), wide: 1 - 0.16 * follow(at), tall: 1 + 0.2 * lead(at) }) },
    ],
  },
  drop: {
    cycle: 3000,
    rest: 840,
    parts: [
      { draw: '<path d="M8 1.625 11.6 6.275A4.75 4.75 0 1 1 4.4 6.275Z"/>', move: (at) => ({ y: 2.93 * lead(at), wide: 1 + 0.23 * follow(at), tall: 1 - 0.32 * follow(at) }) },
    ],
  },
  leaf: {
    cycle: 3200,
    rest: 820,
    parts: [
      { draw: '<path d="M13.375 2.625V6.875A6 6 0 0 1 7.375 12.875A4.25 4.25 0 0 1 3.125 8.625A6 6 0 0 1 9.125 2.625Z"/><path d="M2.125 13.875 9.125 6.875"/>', about: [2.125, 13.875], move: (at) => ({ turn: -12 * lead(at), wide: 1 - 0.29 * follow(at), tall: 1 + 0.04 * lead(at) }) },
    ],
  },
  heart: {
    cycle: 2900,
    rest: 800,
    parts: [
      {
        draw: '<path d="M8 13.375 2.9 8.275A3.323 3.323 0 0 1 7.6 3.575L8 3.975 8.4 3.575A3.323 3.323 0 0 1 13.1 8.275Z"/>',
        about: [8, 9],
        move: (at) => {
          const beat = pulse(at, 0, 0.34, 1);
          return { y: -1.27 * follow(at), wide: 1 + 0.145 * beat, tall: 1 + 0.12 * beat };
        },
      },
    ],
  },
  star: {
    cycle: 3000,
    rest: 820,
    parts: [
      { draw: '<path d="M8 1.875L9.796 5.903L14.182 6.366L10.905 9.319L11.821 13.634L8 11.43L4.179 13.634L5.095 9.319L1.818 6.366L6.204 5.903Z"/>', move: (at) => ({ turn: 35 * lead(at) }) },
    ],
  },
  trophy: {
    cycle: 3200,
    rest: 840,
    parts: [
      { draw: '<path d="M4.875 2.375H11.375V6.375A3.25 3.25 0 0 1 4.875 6.375Z"/><path d="M4.875 3.625H2.125V4.375A2.75 2.75 0 0 0 4.875 7.125M11.375 3.625H14.125V4.375A2.75 2.75 0 0 1 11.375 7.125"/><path d="M8.125 9.625V13.625M5.125 13.625H11.125"/>', about: [8.125, 10], move: (at) => ({ y: -3.5 * lead(at), turn: -9 * follow(at) }) },
    ],
  },
  cup: {
    cycle: 3200,
    rest: 850,
    parts: [
      { draw: '<path d="M2.375 5.625H11.125V11A2.375 2.375 0 0 1 8.75 13.375H4.75A2.375 2.375 0 0 1 2.375 11Z"/><path d="M11.125 7.125H12.125A1.875 1.875 0 0 1 12.125 10.875H11.125"/>', about: [11, 9], move: (at) => ({ x: 0.04 * lead(at), y: -2.46 * lead(at), turn: 19 * follow(at) }) },
      { draw: '<path d="M5.125 3.125V2.125M8.375 3.125V2.125"/>', about: [8, 3], move: (at) => ({ x: 1.3 * follow(at), y: -2.97 * lead(at), tall: 1 + 1.42 * follow(at), fade: 1 - 0.7 * follow(at) }) },
    ],
  },
  umbrella: {
    cycle: 3200,
    rest: 820,
    parts: [
      { draw: '<path d="M1.875 8.125A6.25 6.25 0 0 1 14.375 8.125Z"/>', about: [8.125, 8.125], move: (at) => ({ y: -2.61 * follow(at), wide: 1 - 0.26 * lead(at), tall: 1 + 0.12 * lead(at) }) },
      { draw: '<path d="M8.125 8.125V12.875A1.5 1.5 0 0 1 5.125 12.875"/>', move: (at) => ({ y: -2.61 * follow(at) }) },
    ],
  },
  anchor: {
    cycle: 3200,
    rest: 820,
    parts: [
      { draw: '<circle cx="8.125" cy="3.375" r="1.75"/><path d="M8.125 5.125V14.125"/><path d="M2.375 8.875A5.75 5.25 0 0 0 13.875 8.875"/><path d="M5.75 7.625H10.5"/>', about: [8.125, 3.375], move: (at) => ({ x: 0.22 * follow(at), y: 2.1 * lead(at), turn: -18 * follow(at) }) },
    ],
  },
  ghost: {
    cycle: 3200,
    rest: 830,
    parts: [
      { draw: '<path d="M3.125 14.125V6.5A4.875 4.875 0 0 1 12.875 6.5V14.125L11.25 12.75 9.625 14.125 8 12.75 6.375 14.125 4.75 12.75Z"/><circle cx="6.25" cy="6.875" r="1" fill="black" stroke="none"/><circle cx="9.75" cy="6.875" r="1" fill="black" stroke="none"/>', about: [8, 6.875], move: (at) => ({ x: -1.2 * follow(at), y: -3.35 * lead(at), wide: 1 - 0.18 * follow(at), tall: 1 - 0.12 * follow(at) }) },
    ],
  },
};

const STOPS = 60;
const stops = Array.from({ length: STOPS + 1 }, (_, index) => index / STOPS);
const still: Required<Pose> = { x: 0, y: 0, turn: 0, wide: 1, tall: 1, swing: 0, fade: 1 };

export type Track = { inputRange: number[]; outputRange: number[] };

export function trackOf(part: MotionPart, channel: keyof Pose, scale = 1): Track | undefined {
  const { move } = part;
  if (!move) return undefined;
  const values = stops.map((at) => (move(at)[channel] ?? still[channel]) * scale);
  return values.every((value) => value === still[channel] * scale) ? undefined : { inputRange: stops, outputRange: values };
}

const root = '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round">';

export const partSource = (part: MotionPart) => `data:image/svg+xml;utf8,${encodeURIComponent(`${root}${part.draw}</svg>`)}`;
