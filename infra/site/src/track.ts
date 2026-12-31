export type Part = "s" | "one";
export const PARTS: readonly Part[] = ["s", "one"];

type Segment = { length: number; at: (distance: number) => [number, number] };

export type Lane = { forward: string; backward: string; length: number; at: Segment["at"] };

export type Car = {
  lane: number;
  size: number;
  at: number;
  color: string;
  ink: string;
  logo?: string;
  text: string;
};

export type Pose = {
  dash: string;
  shift: number;
  back: boolean;
  forwardOffset: number;
  backwardOffset: number;
  head: [number, number] | null;
};

const LANES = 4;
const GAP = 2.2;
const CAP = 33;
const JUMP = 46;
export const WIDTH = (66 - GAP * (LANES - 1)) / LANES;
const HALF = WIDTH / 2;

export const round = (value: number) => Math.round(value * 100) / 100;

const line = (x0: number, y0: number, x1: number, y1: number): Segment => {
  const length = Math.hypot(x1 - x0, y1 - y0);
  return {
    length,
    at: (d) => [x0 + ((x1 - x0) * d) / length, y0 + ((y1 - y0) * d) / length],
  };
};

const arc = (cx: number, cy: number, r: number, from: number, to: number): Segment => {
  const length = Math.abs(to - from) * r;
  return {
    length,
    at: (d) => {
      const angle = from + ((to - from) * d) / length;
      return [cx + r * Math.cos(angle), cy + r * Math.sin(angle)];
    },
  };
};

const joined = (forward: string, backward: string, segments: Segment[]): Lane => ({
  forward,
  backward,
  length: segments.reduce((sum, segment) => sum + segment.length, 0),
  at: (distance) => {
    let rest = distance;
    for (const segment of segments) {
      if (rest <= segment.length) return segment.at(Math.max(0, rest));
      rest -= segment.length;
    }
    const last = segments[segments.length - 1]!;
    return last.at(last.length);
  },
});

const laneAt = (index: number): Record<Part, Lane> => {
  const o = -33 + HALF + index * (WIDTH + GAP);
  const reach = Math.sqrt((CAP - HALF) ** 2 - Math.min(CAP - HALF, Math.abs(o)) ** 2);
  const [low, high, corner] = [round(62 + o), round(62 - o), round(36 - o)];
  const [bottom, middle, top] = [round(380 + o), round(256 - o), round(132 + o)];
  const [start, end] = [round(132 - reach), round(238 + reach)];
  const [flag, stem, foot] = [round(332 - reach), round(380 - o), round(380 + reach)];
  return {
    s: joined(
      `M${start} ${bottom}H224A${low} ${low} 0 0 0 224 ${middle}H194A${high} ${high} 0 0 1 194 ${top}H${end}`,
      `M${end} ${top}H194A${high} ${high} 0 0 0 194 ${middle}H224A${low} ${low} 0 0 1 224 ${bottom}H${start}`,
      [
        line(start, bottom, 224, bottom),
        arc(224, 318, low, Math.PI / 2, -Math.PI / 2),
        line(224, middle, 194, middle),
        arc(194, 194, high, Math.PI / 2, (Math.PI * 3) / 2),
        line(194, top, end, top),
      ],
    ),
    one: joined(
      `M${flag} ${top}H344A${corner} ${corner} 0 0 1 ${stem} 168V${foot}`,
      `M${stem} ${foot}V168A${corner} ${corner} 0 0 0 344 ${top}H${flag}`,
      [
        line(flag, top, 344, top),
        arc(344, 168, corner, -Math.PI / 2, 0),
        line(stem, 168, stem, foot),
      ],
    ),
  };
};

export const TRACK = Array.from({ length: LANES }, (_, index) => laneAt(index));

export const finish = (lane: number) => {
  const { s, one } = TRACK[lane]!;
  return s.length + JUMP + one.length;
};

export const lap = (car: Car) => finish(car.lane) + car.size + 30;

export const pose = (car: Car, part: Part, wasBack = false): Pose | null => {
  const lane = TRACK[car.lane]!;
  const path = lane[part];
  const total = lap(car);
  const tail = (((car.at % total) + total) % total) - car.size;
  const from = tail - (part === "one" ? lane.s.length + JUMP : 0);
  const to = from + car.size;
  const [x0, x1] = [Math.max(0, from), Math.min(path.length, to)];
  if (x1 - x0 < 0.5) return null;
  const centre = (x0 + x1) / 2;
  const [before, after] = [path.at(centre - 3), path.at(centre + 3)];
  const across = after[0] - before[0];
  const headAt = to - HALF * 0.1;
  return {
    dash: `${round(x1 - x0)} 9999`,
    shift: -round(x0),
    back: across < -1.2 || (wasBack && across < 1.2 && after[1] < before[1]),
    forwardOffset: round(from + HALF * 0.75),
    backwardOffset: round(path.length - to + (car.logo ? WIDTH * 1.02 : HALF * 0.75)),
    head:
      car.logo && headAt > 0 && headAt < path.length + HALF * 0.4
        ? path.at(Math.min(path.length, headAt))
        : null,
  };
};
