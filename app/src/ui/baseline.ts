export type LaidLine = { bounds: { origin: { y: number }; size: { height: number } }; ascender: number; descender: number; capHeight: number };
export type TextBox = { font: number; line: number };

const BASELINE_BELOW_MIDDLE = 0.3525;

export function baselineDrop(line: LaidLine, box: TextBox): number {
  if (line.capHeight <= 0) return 0;
  const { origin, size } = line.bounds;
  const drawn = Math.round(origin.y + (size.height + line.ascender - line.descender) / 2);
  return drawn - box.line / 2 - box.font * BASELINE_BELOW_MIDDLE;
}

export function baselineLift(drop: number, pixelRatio: number): [number, number] | undefined {
  const lift = Math.round(drop * pixelRatio) / pixelRatio;
  return lift === 0 ? undefined : [0, -lift];
}
