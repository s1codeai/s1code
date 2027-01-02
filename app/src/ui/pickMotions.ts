import type { PickIconName } from "./pickIcons";

export type Pose = { x?: number; y?: number; turn?: number; wide?: number; tall?: number; fade?: number };

export type MotionPart = { draw: string; about?: [number, number]; clipped?: true; move?: (at: number) => Pose };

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

const prompt = '<path d="M4.588 6.088L6.5 8L4.588 9.912"/><path d="M8.625 9.875L11.375 9.875"/>';

export const pickMotions: Partial<Record<PickIconName, PickMotion>> = {
  layers: {
    cycle: 3000,
    rest: 860,
    parts: [
      { draw: '<path d="M8 1.875 14.125 5.125 8 8.375 1.875 5.125Z"/>', about: [1.875, 5.125], move: (at) => ({ y: -0.35 * lead(at), turn: -18 * lead(at) }) },
      { draw: '<path d="M1.875 8.125 8 11.375 14.125 8.125"/>', about: [1.875, 8.125], move: (at) => ({ y: -0.18 * follow(at), turn: -5 * follow(at) }) },
      { draw: '<path d="M1.875 11.125 8 14.375 14.125 11.125"/>', move: (at) => ({ y: 1.1 * follow(at) }) },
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
  terminal: {
    cycle: 3000,
    rest: 850,
    clip: [2.4, 3.4, 11.2, 9.2],
    parts: [
      { draw: '<rect x="1.625" y="2.625" width="12.75" height="10.75" rx="1.375"/>' },
      { draw: prompt, clipped: true, move: (at) => ({ y: -7.2 * ramp(at, 0, 1), fade: 1 - ramp(at, 0.37, 0.71) }) },
      { draw: prompt, clipped: true, move: (at) => ({ y: 7.2 * (1 - ramp(at, 0, 1)), fade: ramp(at, 0.25, 0.62) }) },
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
  book: {
    cycle: 3200,
    rest: 900,
    parts: [
      { draw: '<path d="M8.125 4.375A1.75 1.75 0 0 0 6.375 2.625H1.875V11.875H6.5A1.625 1.625 0 0 1 8.125 13.5A1.625 1.625 0 0 1 9.75 11.875H14.375V2.625H9.875A1.75 1.75 0 0 0 8.125 4.375Z"/><path d="M8.125 4.375V13.5"/>' },
      {
        draw: '<path d="M8.125 13.5A1.625 1.625 0 0 1 9.75 11.875H14.375V2.625H9.875A1.75 1.75 0 0 0 8.125 4.375"/>',
        about: [8.125, 13.5],
        move: (at) => ({ wide: Math.cos(Math.PI * at), tall: 1 + 0.09 * Math.sin(Math.PI * at), fade: ramp(at, 0, 0.16) * (1 - ramp(at, 0.82, 1)) }),
      },
    ],
  },
};

const STOPS = 60;
const stops = Array.from({ length: STOPS + 1 }, (_, index) => index / STOPS);
const still: Required<Pose> = { x: 0, y: 0, turn: 0, wide: 1, tall: 1, fade: 1 };

export type Track = { inputRange: number[]; outputRange: number[] };

export function trackOf(part: MotionPart, channel: keyof Pose, scale = 1): Track | undefined {
  const { move } = part;
  if (!move) return undefined;
  const values = stops.map((at) => (move(at)[channel] ?? still[channel]) * scale);
  return values.every((value) => value === still[channel] * scale) ? undefined : { inputRange: stops, outputRange: values };
}

const root = '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round">';

export const partSource = (part: MotionPart) => `data:image/svg+xml;utf8,${encodeURIComponent(`${root}${part.draw}</svg>`)}`;
